#![windows_subsystem = "windows"]

mod app;
mod battery_ioctl;
mod emi;
mod estimator;
mod nvml;
mod sampler;
mod source;
mod tray;
mod ui;
mod winio;

use std::sync::Arc;
use std::time::Duration;

use naui_winui3::bootstrap::{PackageDependency, Version};
use naui_winui3::Microsoft::UI::Dispatching::{DispatcherQueue, DispatcherQueueHandler};
use naui_winui3::Microsoft::UI::Xaml::Markup::XamlReader;
use naui_winui3::Microsoft::UI::Xaml::{
    Application, ApplicationInitializationCallback, ApplicationTheme, RoutedEventHandler, Window,
};
use naui_winui3::{init_apartment, ApartmentType, IWindowNative};
use sampler::{PowerMode, PowerSampler, PowerSnapshot};
use source::{ChargerKind, ChargerSource};
use windows::Foundation::{TimeSpan, TypedEventHandler};
use windows::Graphics::RectInt32;
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};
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

fn format_tray(s: &PowerSnapshot) -> String {
    if !s.battery_available && !s.chip_available {
        return "Power Lens · 正在读取传感器".to_string();
    }
    let pkg = s.platform.label();
    let src = if s.charger.is_pd() { "PD" } else if s.charger == ChargerKind::Barrel { "原装" } else { "外接" };
    match s.mode {
        PowerMode::Discharging => format!(
            "放电 {:.1} W（整机） · {} {:.1} W · 电量 {:.0}%",
            s.discharge_w, pkg, s.package_w, s.battery_percent
        ),
        PowerMode::Charging => format!(
            "{}充电 +{:.1} W · {} {:.1} W · 电量 {:.0}%",
            if s.charger.is_pd() { "PD " } else { "" }, s.charge_w, pkg, s.package_w, s.battery_percent
        ),
        PowerMode::Hybrid => format!(
            "外接供电 · 电池补电 {:.1} W · 电量 {:.0}%",
            s.discharge_w, s.battery_percent
        ),
        _ => format!(
            "已接通({src}) · 充电 {:.1} W · {} {:.1} W · 电量 {:.0}%",
            s.charge_w, pkg, s.package_w, s.battery_percent
        ),
    }
}

fn compute_window_rect() -> RectInt32 {
    unsafe {
        let scale = windows::Win32::UI::HiDpi::GetDpiForSystem() as f64 / 96.0;
        let screen_w = GetSystemMetrics(SM_CXSCREEN).max(800);
        let screen_h = GetSystemMetrics(SM_CYSCREEN).max(600);
        let taskbar = (52.0 * scale) as i32;
        let work_h = (screen_h - taskbar).max(500);
        // AppWindow works in physical pixels; XAML content is laid out in DIPs at the monitor DPI.
        let width = ((1120.0 * scale) as i32).min(screen_w - (24.0 * scale) as i32);
        let height = ((610.0 * scale) as i32).min(work_h - (16.0 * scale) as i32);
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
    source: Arc<ChargerSource>,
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
    let handles = match ui::UiHandles::from_root(root.clone()) {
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
    let queue = DispatcherQueue::GetForCurrentThread()?;

    // Pin button: native WinUI ToggleButton.
    {
        let pin = handles.pin_button.clone();
        let pin_raw = hwnd.0 as isize;
        let clicked = pin.clone();
        pin.Click(&RoutedEventHandler::new(move |_, _| {
            let checked = clicked.IsChecked().ok().and_then(|v| v.Value().ok()).unwrap_or(false);
            let h = windows::Win32::Foundation::HWND(pin_raw as *mut core::ffi::c_void);
            let _ = tray::set_topmost(h, checked);
            Ok(())
        }))?;
    }

    // Tray icon with Win32 callbacks marshalled onto the UI dispatcher.
    {
        let q_show = queue.clone();
        let q_top = queue.clone();
        let q_exit = queue.clone();
        let q_source = queue.clone();
        let hraw = hwnd.0 as isize;
        let pin = handles.pin_button.clone();
        let win_exit = window.clone();
        let source_for_menu = Arc::clone(&source);
        let tray_label_initial = source_label(source_for_menu.get());
        let tray = tray::TrayIcon::new(
            hwnd,
            tray::TrayCallbacks {
                on_show: Box::new(move || {
                    let q = q_show.clone();
                    let _ = q.TryEnqueue(&DispatcherQueueHandler::new(move || {
                        let h = windows::Win32::Foundation::HWND(hraw as *mut core::ffi::c_void);
                        tray::show_and_restore(h);
                        Ok(())
                    }));
                }),
                on_toggle_topmost: Box::new(move || {
                    let q = q_top.clone();
                    let pin = pin.clone();
                    let _ = q.TryEnqueue(&DispatcherQueueHandler::new(move || {
                        let h = windows::Win32::Foundation::HWND(hraw as *mut core::ffi::c_void);
                        let next = !tray::is_topmost(h);
                        let _ = tray::set_topmost(h, next);
                        if let Ok(value) = windows::Foundation::PropertyValue::CreateBoolean(next)
                            .and_then(|v| v.cast::<windows::Foundation::IReference<bool>>())
                        {
                            let _ = pin.SetIsChecked(&value);
                        }
                        Ok(())
                    }));
                }),
                on_cycle_source: Box::new(move || {
                    let q = q_source.clone();
                    let src = Arc::clone(&source_for_menu);
                    let _ = q.TryEnqueue(&DispatcherQueueHandler::new(move || {
                        let next = match src.get() {
                            ChargerKind::Auto => ChargerKind::UsbPd,
                            ChargerKind::UsbPd => ChargerKind::Barrel,
                            ChargerKind::Barrel => ChargerKind::Auto,
                        };
                        src.set(next);
                        tray::set_tray_source_label(&source_label(next));
                        Ok(())
                    }));
                }),
                on_exit: Box::new(move || {
                    let q = q_exit.clone();
                    let window = win_exit.clone();
                    let _ = q.TryEnqueue(&DispatcherQueueHandler::new(move || {
                        let _ = window.Close();
                        Ok(())
                    }));
                }),
            },
        )?;
        tray.set_topmost(false);
        tray.set_source_label(tray_label_initial);
        // Keep the tray object alive for the window's lifetime by leaking into a static slot
        // only once; Drop runs when the process exits.
        std::mem::forget(tray);
    }

    // Event watcher: a second click on the shortcut activates the existing window.
    {
        let q = queue.clone();
        let watch_raw = hwnd.0 as isize;
        std::thread::spawn(move || {
            while instance.wait_for_show() {
                let q = q.clone();
                if q.TryEnqueue(&DispatcherQueueHandler::new(move || {
                    let h = windows::Win32::Foundation::HWND(watch_raw as *mut core::ffi::c_void);
                    tray::show_and_restore(h);
                    Ok(())
                })).is_err() {
                    break;
                }
            }
        });
    }

    let timer = queue.CreateTimer()?;
    timer.SetInterval(TimeSpan { Duration: 250 * 10_000 })?;
    let timer_raw = hwnd.0 as isize;
    timer.Tick(&TypedEventHandler::new(move |_timer, _args| {
        let snap = sampler.snapshot();
        tray::set_tray_tooltip(&format_tray(&snap));

        if tray::is_visible(windows::Win32::Foundation::HWND(timer_raw as *mut core::ffi::c_void)) {
            let live = snap.samples > 0 && snap.timestamp.elapsed() < Duration::from_secs(3);
            handles.update(&snap, live);
            tray::set_tray_source_label(&source_label(snap.charger));
        }
        Ok(())
    }))?;
    timer.Start()?;
    std::mem::forget(timer);

    window.Activate()?;
    Ok(())
}

fn source_label(kind: ChargerKind) -> String {
    format!("供电来源：{}（点击切换）", match kind {
        ChargerKind::Auto => "自动·外接电源",
        ChargerKind::UsbPd => "USB-C PD",
        ChargerKind::Barrel => "原装适配器",
    })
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
        None => { debug_log("second instance, exiting"); return Ok(()); }
    };
    debug_log("instance acquired");

    let _dependency = match attach_windows_app_sdk() {
        Ok(d) => { debug_log("bootstrap ok"); d }
        Err(e) => { debug_log(&format!("bootstrap failed: {e:?}")); return Err(e); }
    };
    if let Err(e) = init_apartment(ApartmentType::SingleThreaded) {
        debug_log(&format!("init_apartment failed: {e:?}"));
        return Err(e);
    }
    debug_log("apartment initialized");
    let source = Arc::new(ChargerSource::new());
    let sampler = Arc::new(PowerSampler::start(Arc::clone(&source)));

    debug_log("main: starting application");
    let result = Application::Start(&ApplicationInitializationCallback::new(move |_args| {
        debug_log("callback: composing application");
        match app::compose(Arc::clone(&instance), Arc::clone(&sampler), Arc::clone(&source)) {
            Ok(application) => {
                // The composed Application must stay alive for the lifetime of the process.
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
