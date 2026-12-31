#![windows_subsystem = "windows"]

mod app;
mod battery_ioctl;
mod emi;
mod estimator;
mod flyout;
mod flyout_view;
mod nvml;
mod sampler;
mod source;
mod theme;
mod tray;
mod ui;
mod winio;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use naui_winui3::bootstrap::{PackageDependency, Version};
use naui_winui3::Microsoft::UI::Dispatching::{DispatcherQueue, DispatcherQueueHandler};
use naui_winui3::Microsoft::UI::Windowing::AppWindowClosingEventArgs;
use naui_winui3::Microsoft::UI::Xaml::Markup::XamlReader;
use naui_winui3::Microsoft::UI::Xaml::{
    Application, ApplicationInitializationCallback, ApplicationTheme, RoutedEventHandler,
    Visibility, Window,
};
use naui_winui3::{init_apartment, ApartmentType, IWindowNative};
use sampler::{EcoPolicy, PowerMode, PowerSampler, PowerSnapshot, SamplerActivity};
use source::ChargerKind;
use theme::{load_pref, ThemeId};
use windows::Foundation::{TimeSpan, TypedEventHandler};
use windows::Graphics::RectInt32;
use windows::Win32::Foundation::{LPARAM, POINT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, GetSystemMetrics, MF_CHECKED,
    MF_SEPARATOR, MF_STRING, PostMessageW, SetForegroundWindow, SM_CXSCREEN, SM_CYSCREEN,
    TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu,
};
use windows::core::{PCWSTR, w};
use windows_core::{HSTRING, Interface, Result};
use winio::debug_log;

fn attach_windows_app_sdk() -> Result<PackageDependency> {
    for version in [Version::V1_8, Version::V2, Version::V1_7, Version::Cbs2] {
        if let Ok(dependency) = PackageDependency::initialize(version) {
            return Ok(dependency);
        }
    }
    PackageDependency::initialize(Version::V1_6)
}

pub(crate) fn format_tray(s: &PowerSnapshot) -> String {
    if !s.battery_available && !s.chip_available {
        return "Power Lens · 正在读取传感器".to_string();
    }
    let pkg = s.platform.label();
    let src = if s.charger.is_pd() {
        "PD"
    } else if s.charger == ChargerKind::Barrel {
        "原装"
    } else {
        "外接"
    };
    match s.mode {
        PowerMode::Discharging => format!(
            "放电 {:.1} W（整机） · {} {:.1} W · 电量 {:.0}%",
            s.discharge_w, pkg, s.package_w, s.battery_percent
        ),
        PowerMode::Charging => format!(
            "{}充电 +{:.1} W · {} {:.1} W · 电量 {:.0}%",
            if s.charger.is_pd() { "PD " } else { "" },
            s.charge_w,
            pkg,
            s.package_w,
            s.battery_percent
        ),
        PowerMode::Hybrid => format!(
            "{src}供电 · 电池补电 {:.1} W · 电量 {:.0}%",
            s.discharge_w, s.battery_percent
        ),
        _ => format!(
            "已接通({src}) · 负载 ≈{:.1} W · {} {:.1} W · 电量 {:.0}%",
            s.estimate.system_load_w, pkg, s.package_w, s.battery_percent
        ),
    }
}

fn compute_window_rect() -> RectInt32 {
    unsafe {
        let scale = windows::Win32::UI::HiDpi::GetDpiForSystem() as f64 / 96.0;
        let screen_w = GetSystemMetrics(SM_CXSCREEN).max(800);
        let screen_h = GetSystemMetrics(SM_CYSCREEN).max(600);
        let taskbar = (52.0 * scale) as i32;
        let work_h = (screen_h - taskbar).max(520);
        let width = ((1160.0 * scale) as i32).min(screen_w - (24.0 * scale) as i32);
        let height = ((675.0 * scale) as i32).min(work_h - (16.0 * scale) as i32);
        RectInt32 {
            X: (screen_w - width) / 2,
            Y: (work_h - height) / 2,
            Width: width,
            Height: height,
        }
    }
}

pub(crate) fn run_window(
    instance: Arc<tray::SingleInstance>,
    sampler: Arc<PowerSampler>,
) -> Result<()> {
    debug_log("run_window enter");
    let app = Application::Current()?;
    app.SetRequestedTheme(ApplicationTheme::Dark)?;

    let root_value = match XamlReader::Load(&HSTRING::from(ui::SHELL_XAML)) {
        Ok(v) => v,
        Err(e) => {
            debug_log(&format!("SHELL_XAML load failed: {e:?}"));
            return Err(e);
        }
    };
    debug_log("shell loaded");
    let root = root_value.cast::<naui_winui3::Microsoft::UI::Xaml::FrameworkElement>()?;

    let flyout_slot: Arc<Mutex<Option<Arc<flyout::TrayFlyout>>>> = Arc::new(Mutex::new(None));
    let hwnd_slot: Arc<Mutex<isize>> = Arc::new(Mutex::new(0));
    let sync_caption_theme = |raw_hwnd: isize, is_light: bool| {
        if raw_hwnd != 0 {
            let h = windows::Win32::Foundation::HWND(raw_hwnd as *mut core::ffi::c_void);
            let dark: i32 = if is_light { 0 } else { 1 };
            unsafe {
                let _ = DwmSetWindowAttribute(
                    h,
                    DWMWA_USE_IMMERSIVE_DARK_MODE,
                    &dark as *const _ as *const core::ffi::c_void,
                    std::mem::size_of_val(&dark) as u32,
                );
            }
        }
    };
    let on_theme_change: Arc<dyn Fn(ThemeId) + Send + Sync> = {
        let slot = Arc::clone(&flyout_slot);
        let hslot = Arc::clone(&hwnd_slot);
        Arc::new(move |theme_id| {
            let raw = *hslot.lock().unwrap();
            sync_caption_theme(raw, theme_id.palette().is_light);
            let fly = slot.lock().unwrap().clone();
            if let Some(f) = fly {
                f.apply_theme(theme_id);
            }
        })
    };

    let handles = match ui::UiHandles::from_root(root.clone(), Arc::clone(&sampler), on_theme_change) {
        Ok(h) => Arc::new(h),
        Err(e) => {
            debug_log(&format!("FindName failed: {e:?}"));
            return Err(e);
        }
    };

    let window = Window::new()?;
    if let Err(e) = window.SetContent(&root) {
        debug_log(&format!("SetContent failed: {e:?}"));
        return Err(e);
    }
    debug_log("content set");
    let app_window = window.AppWindow()?;
    let _ = app_window.SetTitle(&HSTRING::from("Power Lens · 实时功率去向"));

    let icon_path = std::env::current_exe()
        .map(|p| p.with_file_name("Assets").join("AppIcon.ico"))
        .unwrap_or_default();
    if icon_path.exists() {
        let _ = app_window.SetIcon(&HSTRING::from(icon_path.to_string_lossy().as_ref()));
    }

    let rect = compute_window_rect();
    app_window.MoveAndResize(rect)?;
    window.SetExtendsContentIntoTitleBar(true)?;
    window.SetTitleBar(&handles.drag_region)?;

    let hwnd = unsafe { window.cast::<IWindowNative>()?.WindowHandle()? };
    let hraw = hwnd.0 as isize;
    *hwnd_slot.lock().unwrap() = hraw;
    let initial_theme = ThemeId::from_key(&load_pref("palette"));
    sync_caption_theme(hraw, initial_theme.palette().is_light);
    let queue = DispatcherQueue::GetForCurrentThread()?;
    let quitting = Arc::new(AtomicBool::new(false));

    // Shared 1 s UI refresh timer — STOPPED completely when both main window & tray flyout are hidden!
    let timer = queue.CreateTimer()?;
    timer.SetInterval(TimeSpan { Duration: 1_000 * 10_000 })?;

    let sync_power_state: Arc<dyn Fn() + Send + Sync> = {
        let timer = timer.clone();
        let sampler = Arc::clone(&sampler);
        let handles = Arc::clone(&handles);
        let slot = Arc::clone(&flyout_slot);
        Arc::new(move || {
            let main_vis = tray::is_visible(windows::Win32::Foundation::HWND(hraw as *mut core::ffi::c_void));
            let fly_vis = slot.lock().unwrap().as_ref().map(|f| f.is_visible()).unwrap_or(false);
            if main_vis {
                sampler.set_activity(SamplerActivity::Active);
                if !timer.IsRunning().unwrap_or(false) {
                    let _ = timer.Start();
                }
                let snap = sampler.snapshot();
                let live = snap.samples > 0 && snap.timestamp.elapsed() < Duration::from_secs(6);
                handles.update(&snap, live);
            } else if fly_vis {
                handles.stop_motion();
                sampler.set_activity(SamplerActivity::Flyout);
                if !timer.IsRunning().unwrap_or(false) {
                    let _ = timer.Start();
                }
            } else {
                // Ultra-low-power background mode: 0 UI ticks/sec, 0 animation frames!
                handles.stop_motion();
                if timer.IsRunning().unwrap_or(false) {
                    let _ = timer.Stop();
                }
                sampler.set_activity(SamplerActivity::Background);
            }
        })
    };

    // Pin button in main window title bar (only affects the main window)
    {
        let pin = handles.pin_button.clone();
        let clicked = pin.clone();
        pin.Click(&RoutedEventHandler::new(move |_, _| {
            let checked = clicked.IsChecked().ok().and_then(|v| v.Value().ok()).unwrap_or(false);
            let h = windows::Win32::Foundation::HWND(hraw as *mut core::ffi::c_void);
            let _ = tray::set_topmost(h, checked);
            Ok(())
        }))?;
    }

    // Intercept window close button: hide to tray if close_to_tray is enabled.
    {
        let close_to_tray = Arc::clone(&handles.close_to_tray);
        let quitting_flag = Arc::clone(&quitting);
        let aw = app_window.clone();
        let sync = Arc::clone(&sync_power_state);
        app_window.Closing(&TypedEventHandler::new(
            move |_sender, args: windows_core::Ref<'_, AppWindowClosingEventArgs>| {
                if !quitting_flag.load(Ordering::Relaxed) && close_to_tray.load(Ordering::Relaxed) {
                    if let Some(a) = args.as_ref() {
                        let _ = a.SetCancel(true);
                    }
                    let _ = aw.Hide();
                    sync();
                } else {
                    tray::remove_tray_icon();
                }
                Ok(())
            },
        ))?;
    }

    // Create Windows 11-style Tray Flyout Info Window (initially hidden, zero CPU when hidden).
    let flyout_actions = Arc::new(flyout::FlyoutActions {
        on_open_main: {
            let sync = Arc::clone(&sync_power_state);
            Box::new(move || {
                let h = windows::Win32::Foundation::HWND(hraw as *mut core::ffi::c_void);
                tray::show_and_restore(h);
                sync();
            })
        },
        on_toggle_pin: {
            let slot = Arc::clone(&flyout_slot);
            Box::new(move || {
                let fly = slot.lock().unwrap().clone();
                let next = fly.as_ref().map(|f| !f.is_pinned()).unwrap_or(false);
                if let Some(f) = fly {
                    f.set_pinned(next);
                }
                next
            })
        },
        on_open_settings: {
            let page = handles.settings.clone();
            let sync = Arc::clone(&sync_power_state);
            Box::new(move || {
                let h = windows::Win32::Foundation::HWND(hraw as *mut core::ffi::c_void);
                tray::show_and_restore(h);
                let _ = page.SetVisibility(Visibility::Visible);
                sync();
            })
        },
        on_exit: {
            let qflag = Arc::clone(&quitting);
            let win_exit = window.clone();
            Box::new(move || {
                qflag.store(true, Ordering::SeqCst);
                tray::remove_tray_icon();
                let _ = win_exit.Close();
            })
        },
        on_visibility_changed: {
            let sync = Arc::clone(&sync_power_state);
            Box::new(move |_vis| {
                sync();
            })
        },
    });

    match flyout::TrayFlyout::create(queue.clone(), initial_theme, Arc::clone(&flyout_actions)) {
        Ok(f) => {
            *flyout_slot.lock().unwrap() = Some(f);
            debug_log("tray flyout ready");
        }
        Err(e) => {
            debug_log(&format!("tray flyout init failed: {e:?}"));
        }
    }

    // System tray icon: left click opens (or closes) the flyout, double click shows the
    // main window, right click opens a context menu (main window / flyout forms / exit).
    {
        let q_fly = queue.clone();
        let q_show = queue.clone();
        let q_menu = queue.clone();
        let q_vis = queue.clone();
        let slot_fly = Arc::clone(&flyout_slot);
        let slot_show = Arc::clone(&flyout_slot);
        let slot_menu = Arc::clone(&flyout_slot);
        let act_fly = Arc::clone(&flyout_actions);
        let act_show = Arc::clone(&flyout_actions);
        let act_menu = Arc::clone(&flyout_actions);
        let samp_fly = Arc::clone(&sampler);
        let samp_menu = Arc::clone(&sampler);
        let sync_show = Arc::clone(&sync_power_state);
        let sync_menu = Arc::clone(&sync_power_state);
        let sync_vis = Arc::clone(&sync_power_state);

        let tray = tray::TrayIcon::new(
            hwnd,
            tray::TrayCallbacks {
                on_toggle_flyout: Box::new(move || {
                    let slot = Arc::clone(&slot_fly);
                    let act = Arc::clone(&act_fly);
                    let samp = Arc::clone(&samp_fly);
                    let _ = q_fly.TryEnqueue(&DispatcherQueueHandler::new(move || {
                        let h = windows::Win32::Foundation::HWND(hraw as *mut core::ffi::c_void);
                        let fly = slot.lock().unwrap().clone();
                        if let Some(f) = fly {
                            samp.wake_now();
                            let snap = samp.snapshot();
                            f.toggle(&snap, tray::is_topmost(h), &act);
                        } else {
                            tray::show_and_restore(h);
                        }
                        Ok(())
                    }));
                }),
                on_show_main: Box::new(move || {
                    let slot = Arc::clone(&slot_show);
                    let act = Arc::clone(&act_show);
                    let sync = Arc::clone(&sync_show);
                    let _ = q_show.TryEnqueue(&DispatcherQueueHandler::new(move || {
                        let fly = slot.lock().unwrap().clone();
                        if let Some(f) = fly {
                            f.hide(&act);
                        }
                        let h = windows::Win32::Foundation::HWND(hraw as *mut core::ffi::c_void);
                        tray::show_and_restore(h);
                        sync();
                        Ok(())
                    }));
                }),
                on_tray_menu: Box::new(move || {
                    let slot = Arc::clone(&slot_menu);
                    let act = Arc::clone(&act_menu);
                    let samp = Arc::clone(&samp_menu);
                    let sync = Arc::clone(&sync_menu);
                    let _ = q_menu.TryEnqueue(&DispatcherQueueHandler::new(move || {
                        let fly = slot.lock().unwrap().clone();
                        let (visible, form) = match fly.as_ref() {
                            Some(f) => (f.is_visible(), f.current_form()),
                            None => (false, flyout::FlyForm::Card),
                        };
                        let mut pt = POINT::default();
                        unsafe {
                            let _ = GetCursorPos(&mut pt);
                        }
                        let h = windows::Win32::Foundation::HWND(hraw as *mut core::ffi::c_void);
                        unsafe {
                            let Ok(menu) = CreatePopupMenu() else {
                                return Ok(());
                            };
                            let _ = SetForegroundWindow(h);
                            let check = |on: bool| {
                                if on {
                                    MF_STRING | MF_CHECKED
                                } else {
                                    MF_STRING
                                }
                            };
                            let _ = AppendMenuW(menu, MF_STRING, 1, w!("显示主界面"));
                            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
                            let _ = AppendMenuW(
                                menu,
                                check(visible && form == flyout::FlyForm::Card),
                                10,
                                w!("显示浮窗"),
                            );
                            let _ = AppendMenuW(
                                menu,
                                check(visible && form == flyout::FlyForm::Compact),
                                11,
                                w!("显示迷你胶囊"),
                            );
                            let _ = AppendMenuW(
                                menu,
                                check(visible && form == flyout::FlyForm::Bubble),
                                12,
                                w!("显示悬浮球"),
                            );
                            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
                            if visible {
                                let _ = AppendMenuW(menu, MF_STRING, 20, w!("隐藏浮窗"));
                            }
                            let _ = AppendMenuW(menu, MF_STRING, 21, w!("退出"));
                            let cmd = TrackPopupMenu(
                                menu,
                                TPM_RETURNCMD | TPM_RIGHTBUTTON,
                                pt.x,
                                pt.y,
                                None,
                                h,
                                None,
                            )
                            .0;
                            let _ = DestroyMenu(menu);
                            // Dismiss the menu immediately after a selection (classic tray trick).
                            let _ = PostMessageW(Some(h), 0, WPARAM(0), LPARAM(0));
                            match cmd {
                                1 => {
                                    if let Some(f) = fly.as_ref() {
                                        f.hide(&act);
                                    }
                                    tray::show_and_restore(h);
                                    sync();
                                }
                                10 | 11 | 12 => {
                                    let target = match cmd {
                                        10 => flyout::FlyForm::Card,
                                        11 => flyout::FlyForm::Compact,
                                        _ => flyout::FlyForm::Bubble,
                                    };
                                    if let Some(f) = fly.as_ref() {
                                        samp.wake_now();
                                        let snap = samp.snapshot();
                                        f.show_form(&snap, target, &act);
                                    } else {
                                        tray::show_and_restore(h);
                                    }
                                }
                                20 => {
                                    if let Some(f) = fly.as_ref() {
                                        f.hide(&act);
                                    }
                                }
                                21 => {
                                    (act.on_exit)();
                                }
                                _ => {}
                            }
                        }
                        Ok(())
                    }));
                }),
                on_visibility_changed: Box::new(move |_visible| {
                    let sync = Arc::clone(&sync_vis);
                    let _ = q_vis.TryEnqueue(&DispatcherQueueHandler::new(move || {
                        sync();
                        Ok(())
                    }));
                }),
                on_power_change: {
                    let samp_pwr = Arc::clone(&sampler);
                    Box::new(move || {
                        samp_pwr.notify_power_change();
                    })
                },
            },
        )?;
        std::mem::forget(tray);
    }

    // Event watcher: zero-CPU WaitForSingleObject(INFINITE) wakes existing window on second launch.
    {
        let q = queue.clone();
        let sync = Arc::clone(&sync_power_state);
        std::thread::spawn(move || {
            while instance.wait_for_show() {
                let sync2 = Arc::clone(&sync);
                if q.TryEnqueue(&DispatcherQueueHandler::new(move || {
                    let h = windows::Win32::Foundation::HWND(hraw as *mut core::ffi::c_void);
                    tray::show_and_restore(h);
                    sync2();
                    Ok(())
                }))
                .is_err()
                {
                    break;
                }
            }
        });
    }

    // Active UI 1 s refresh tick (automatically stopped when hidden in tray).
    {
        let sampler = Arc::clone(&sampler);
        let handles = Arc::clone(&handles);
        let slot = Arc::clone(&flyout_slot);
        let sync = Arc::clone(&sync_power_state);
        timer.Tick(&TypedEventHandler::new(move |_timer, _args| {
            let main_vis = tray::is_visible(windows::Win32::Foundation::HWND(hraw as *mut core::ffi::c_void));
            let fly_vis = slot.lock().unwrap().as_ref().map(|f| f.is_visible()).unwrap_or(false);
            if !main_vis && !fly_vis {
                sync();
                return Ok(());
            }
            let snap = sampler.snapshot();
            let live = snap.samples > 0 && snap.timestamp.elapsed() < Duration::from_secs(4);
            if main_vis {
                handles.update(&snap, live);
            } else {
                handles.stop_motion();
            }
            if fly_vis {
                let fly = slot.lock().unwrap().clone();
                if let Some(f) = fly {
                    f.update(&snap);
                }
            }
            Ok(())
        }))?;
        timer.Start()?;
        std::mem::forget(timer);
    }

    window.Activate()?;
    Ok(())
}

pub(crate) fn chrono_local_hhmmss() -> String {
    use windows::Win32::System::SystemInformation::GetLocalTime;
    unsafe {
        let st = GetLocalTime();
        format!("{:02}:{:02}:{:02}", st.wHour, st.wMinute, st.wSecond)
    }
}

fn main() -> Result<()> {
    debug_log("main enter");
    tray::ensure_dpi_awareness();
    debug_log(&format!("dpi awareness={}", tray::process_dpi_awareness()));
    let instance = match tray::SingleInstance::acquire() {
        Some(i) => Arc::new(i),
        None => {
            debug_log("second instance, exiting");
            return Ok(());
        }
    };
    debug_log("instance acquired");

    let _dependency = match attach_windows_app_sdk() {
        Ok(d) => {
            debug_log("bootstrap ok");
            d
        }
        Err(e) => {
            debug_log(&format!("bootstrap failed: {e:?}"));
            return Err(e);
        }
    };
    if let Err(e) = init_apartment(ApartmentType::SingleThreaded) {
        debug_log(&format!("init_apartment failed: {e:?}"));
        return Err(e);
    }
    debug_log("apartment initialized");

    let initial_eco = EcoPolicy::from_key(&load_pref("eco_mode"));
    // Default OFF: calm digital-charger steady-state power readout unless user enables realtime 1s refresh.
    let initial_realtime = load_pref("realtime_refresh").trim() == "on";
    let sampler = Arc::new(PowerSampler::start(initial_eco, initial_realtime));

    debug_log("main: starting application");
    let result = Application::Start(&ApplicationInitializationCallback::new(move |_args| {
        debug_log("callback: composing application");
        match app::compose(Arc::clone(&instance), Arc::clone(&sampler)) {
            Ok(application) => {
                std::mem::forget(application);
                Ok(())
            }
            Err(e) => {
                debug_log(&format!("compose failed: {e:?}"));
                Err(e)
            }
        }
    }));
    debug_log(&format!("Application::Start returned: {result:?}"));
    result?;
    Ok(())
}
