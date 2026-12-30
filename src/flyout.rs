use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use naui_winui3::Microsoft::UI::Dispatching::{DispatcherQueue, DispatcherQueueHandler};
use naui_winui3::Microsoft::UI::Windowing::{AppWindow, OverlappedPresenter};
use naui_winui3::Microsoft::UI::Xaml::Controls::{Border, Button, FontIcon, Grid, TextBlock};
use naui_winui3::Microsoft::UI::Xaml::Markup::XamlReader;
use naui_winui3::Microsoft::UI::Xaml::Media::SolidColorBrush;
use naui_winui3::Microsoft::UI::Xaml::{FrameworkElement, RoutedEventHandler, UIElement, Visibility, Window};
use naui_winui3::IWindowNative;
use naui_winui3::Microsoft::UI::Xaml::Input::PointerEventHandler;
use windows::Graphics::RectInt32;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_ROUND,
};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, ScreenToClient, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetWindowLongPtrW, GetWindowRect, SendMessageW,
    SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, GWL_EXSTYLE, GWL_STYLE, HWND_TOPMOST,
    HTCAPTION, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    WA_INACTIVE, WM_ACTIVATE, WM_EXITSIZEMOVE, WM_KEYDOWN, WM_NCHITTEST, WM_NCLBUTTONDOWN,
    WS_CAPTION, WS_EX_TOOLWINDOW, WS_POPUP, WS_THICKFRAME,
};
use windows_core::{HSTRING, Interface};

use crate::sampler::{PowerMode, PowerSnapshot};
use crate::theme::{format_duration_hours, load_color, load_tier_label, FestiveKind, ThemeId};
use crate::ui::{make_brush, mode_color, set_border_bg, set_border_stroke, set_text, set_text_color};

#[link(name = "user32")]
unsafe extern "system" {
    fn ReleaseCapture();
}

const FLYOUT_XAML: &str = include_str!("flyout.xaml");
const FLY_BARS: usize = 16;
const FLYOUT_W_DIP: i32 = 344;
const FLYOUT_H_DIP: i32 = 434;

struct FlyoutHook {
    on_blur: Box<dyn Fn() + Send>,
}

struct SendHook(Option<FlyoutHook>);
unsafe impl Send for SendHook {}
unsafe impl Sync for SendHook {}

static FLYOUT_HOOK: Mutex<SendHook> = Mutex::new(SendHook(None));
/// When pinned, the flyout stays visible on blur/Escape and keeps its drag position.
static FLYOUT_PINNED: AtomicBool = AtomicBool::new(false);
static FLYOUT_CUSTOM_POS: Mutex<Option<(i32, i32)>> = Mutex::new(None);

unsafe extern "system" fn flyout_subclass_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    let pinned = FLYOUT_PINNED.load(Ordering::Relaxed);
    if msg == WM_ACTIVATE {
        let state = (wparam.0 & 0xFFFF) as u32;
        if state == WA_INACTIVE && !pinned {
            if let Some(hook) = FLYOUT_HOOK.lock().unwrap().0.as_ref() {
                (hook.on_blur)();
            }
        }
    } else if msg == WM_KEYDOWN && (wparam.0 as u32) == 0x1B {
        if !pinned {
            if let Some(hook) = FLYOUT_HOOK.lock().unwrap().0.as_ref() {
                (hook.on_blur)();
            }
            return LRESULT(0);
        }
    } else if msg == WM_NCHITTEST && pinned {
        // Make the header band draggable like a caption while pinned.
        let raw = lparam.0 as i32;
        let mut pt = POINT {
            x: (raw & 0xFFFF) as i16 as i32,
            y: ((raw >> 16) & 0xFFFF) as i16 as i32,
        };
        if ScreenToClient(hwnd, &mut pt).as_bool() {
            let dpi = GetDpiForWindow(hwnd).max(96) as i32;
            if pt.y >= 0 && pt.y <= 48 * dpi / 96 {
                return LRESULT(HTCAPTION as isize);
            }
        }
    } else if msg == WM_EXITSIZEMOVE && pinned {
        let mut r = RECT::default();
        if GetWindowRect(hwnd, &mut r).is_ok() {
            *FLYOUT_CUSTOM_POS.lock().unwrap() = Some((r.left, r.top));
        }
    }
    DefSubclassProc(hwnd, msg, wparam, lparam)
}

pub struct FlyoutActions {
    pub on_open_main: Box<dyn Fn() + Send + Sync>,
    pub on_toggle_pin: Box<dyn Fn() -> bool + Send + Sync>,
    pub on_open_settings: Box<dyn Fn() + Send + Sync>,
    pub on_exit: Box<dyn Fn() + Send + Sync>,
    pub on_visibility_changed: Box<dyn Fn(bool) + Send + Sync>,
}

pub struct TrayFlyout {
    window: Window,
    app_window: AppWindow,
    hwnd_raw: isize,
    activated_once: AtomicBool,
    visible: Arc<AtomicBool>,
    last_hidden: Arc<Mutex<Option<Instant>>>,

    root_border: Border,
    festive_line: Border,
    festive_tag: Border,
    festive_tag_text: TextBlock,
    cards: Vec<Border>,
    wave_card: Border,
    tracks: Vec<Border>,

    status_pill: Border,
    status_dot: Border,
    status_text: TextBlock,
    hero_label: TextBlock,
    tier_pill: Border,
    tier_text: TextBlock,
    hero_watts: TextBlock,
    charger_text: TextBlock,
    gauge_fill: Border,
    time_icon: FontIcon,
    time_text: TextBlock,

    batt_fill: Border,
    batt_bolt: UIElement,
    batt_main: TextBlock,
    batt_sub: TextBlock,
    batt_rate: TextBlock,

    pkg_label: TextBlock,
    pkg_val: TextBlock,
    pkg_bar: Border,
    rest_val: TextBlock,
    rest_bar: Border,
    dgpu_label: TextBlock,
    dgpu_val: TextBlock,
    dgpu_bar: Border,

    wave_stats: TextBlock,
    bars: Vec<Border>,
    pin_text: TextBlock,

    brush_teal: SolidColorBrush,
    brush_cyan: SolidColorBrush,
    brush_amber: SolidColorBrush,
    brush_coral: SolidColorBrush,
    brush_muted: SolidColorBrush,
}

impl TrayFlyout {
    pub fn create(
        queue: DispatcherQueue,
        initial_theme: ThemeId,
        actions: Arc<FlyoutActions>,
    ) -> windows_core::Result<Arc<Self>> {
        let root_val = XamlReader::Load(&HSTRING::from(FLYOUT_XAML))?;
        let root = root_val.cast::<FrameworkElement>()?;

        macro_rules! find {
            ($name:literal, $ty:ty) => {
                root.FindName(&HSTRING::from($name))?.cast::<$ty>()?
            };
        }

        let window = Window::new()?;
        window.SetContent(&root)?;
        let _ = window.SetExtendsContentIntoTitleBar(true);
        let app_window = window.AppWindow()?;
        let _ = app_window.SetIsShownInSwitchers(false);

        if let Ok(presenter) = app_window.Presenter().and_then(|p| p.cast::<OverlappedPresenter>()) {
            let _ = presenter.SetIsResizable(false);
            let _ = presenter.SetIsMaximizable(false);
            let _ = presenter.SetIsMinimizable(false);
            let _ = presenter.SetIsAlwaysOnTop(true);
            let _ = presenter.SetBorderAndTitleBar(false, false);
        }

        let hwnd = unsafe { window.cast::<IWindowNative>()?.WindowHandle()? };
        unsafe {
            // Strip native caption/thick-frame & mark as tool window so no "WinUI Desktop" bar ever appears.
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
            let clean_style = (style & !(WS_CAPTION.0 | WS_THICKFRAME.0)) | WS_POPUP.0;
            SetWindowLongPtrW(hwnd, GWL_STYLE, clean_style as isize);
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, (ex | WS_EX_TOOLWINDOW.0) as isize);
            let _ = SetWindowPos(
                hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
            let dark: i32 = 1;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                &dark as *const _ as *const core::ffi::c_void,
                std::mem::size_of_val(&dark) as u32,
            );
            let pref = DWMWCP_ROUND;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &pref as *const _ as *const core::ffi::c_void,
                std::mem::size_of_val(&pref) as u32,
            );
        }

        let visible = Arc::new(AtomicBool::new(false));
        let last_hidden = Arc::new(Mutex::new(None));

        let mut bars = Vec::with_capacity(FLY_BARS);
        for i in 0..FLY_BARS {
            bars.push(root.FindName(&HSTRING::from(format!("FBar{i}")))?.cast::<Border>()?);
        }

        let pin_text = find!("FlyPinText", TextBlock);

        let flyout = Arc::new(Self {
            window,
            app_window: app_window.clone(),
            hwnd_raw: hwnd.0 as isize,
            activated_once: AtomicBool::new(false),
            visible: Arc::clone(&visible),
            last_hidden: Arc::clone(&last_hidden),
            root_border: find!("FlyoutRoot", Border),
            festive_line: find!("FlyFestiveLine", Border),
            festive_tag: find!("FlyFestiveTag", Border),
            festive_tag_text: find!("FlyFestiveTagText", TextBlock),
            cards: vec![
                find!("FlyHeroCard", Border),
                find!("FlyBattCard", Border),
                find!("FlyBreakCard", Border),
            ],
            wave_card: find!("FlyWaveCard", Border),
            tracks: vec![
                find!("FlyGaugeTrack", Border),
                find!("FlyPkgTrack", Border),
                find!("FlyRestTrack", Border),
                find!("FlyDgpuTrack", Border),
            ],
            status_pill: find!("FlyStatusPill", Border),
            status_dot: find!("FlyStatusDot", Border),
            status_text: find!("FlyStatusText", TextBlock),
            hero_label: find!("FlyHeroLabel", TextBlock),
            tier_pill: find!("FlyTierPill", Border),
            tier_text: find!("FlyTierText", TextBlock),
            hero_watts: find!("FlyHeroWatts", TextBlock),
            charger_text: find!("FlyChargerText", TextBlock),
            gauge_fill: find!("FlyGaugeFill", Border),
            time_icon: find!("FlyTimeIcon", FontIcon),
            time_text: find!("FlyTimeText", TextBlock),
            batt_fill: find!("FlyBattFill", Border),
            batt_bolt: find!("FlyBattBolt", UIElement),
            batt_main: find!("FlyBattMain", TextBlock),
            batt_sub: find!("FlyBattSub", TextBlock),
            batt_rate: find!("FlyBattRate", TextBlock),
            pkg_label: find!("FlyPkgLabel", TextBlock),
            pkg_val: find!("FlyPkgVal", TextBlock),
            pkg_bar: find!("FlyPkgBar", Border),
            rest_val: find!("FlyRestVal", TextBlock),
            rest_bar: find!("FlyRestBar", Border),
            dgpu_label: find!("FlyDgpuLabel", TextBlock),
            dgpu_val: find!("FlyDgpuVal", TextBlock),
            dgpu_bar: find!("FlyDgpuBar", Border),
            wave_stats: find!("FlyWaveStats", TextBlock),
            bars,
            pin_text: pin_text.clone(),
            brush_teal: make_brush(0xCC2DD4BF)?,
            brush_cyan: make_brush(0xCC38BDF8)?,
            brush_amber: make_brush(0xCCF59E0B)?,
            brush_coral: make_brush(0xCCFB7185)?,
            brush_muted: make_brush(0x22FFFFFF)?,
        });

        flyout.apply_theme(initial_theme);

        // Quick action button wiring
        {
            let f = Arc::clone(&flyout);
            let act = Arc::clone(&actions);
            find!("FlyOpenMain", Button).Click(&RoutedEventHandler::new(move |_, _| {
                f.hide(&act);
                (act.on_open_main)();
                Ok(())
            }))?;
        }
        {
            let act = Arc::clone(&actions);
            let pt = pin_text.clone();
            find!("FlyPinBtn", Button).Click(&RoutedEventHandler::new(move |_, _| {
                let pinned = (act.on_toggle_pin)();
                set_text(&pt, if pinned { "已置顶" } else { "置顶" });
                Ok(())
            }))?;
        }
        {
            let f = Arc::clone(&flyout);
            let act = Arc::clone(&actions);
            find!("FlySettingsBtn", Button).Click(&RoutedEventHandler::new(move |_, _| {
                f.hide(&act);
                (act.on_open_settings)();
                Ok(())
            }))?;
        }
        {
            let f = Arc::clone(&flyout);
            let act = Arc::clone(&actions);
            find!("FlyExitBtn", Button).Click(&RoutedEventHandler::new(move |_, _| {
                f.hide(&act);
                (act.on_exit)();
                Ok(())
            }))?;
        }

        // Draggable header when pinned: use XAML pointer events (WinUI routes mouse
        // input to the XAML island rather than the top-level subclass window).
        {
            let f = Arc::clone(&flyout);
            let hraw = hwnd.0 as isize;
            find!("FlyDragHandle", Grid)
                .PointerPressed(&PointerEventHandler::new(move |_, _| {
                    if !f.is_pinned() {
                        return Ok(());
                    }
                    unsafe {
                        let _ = ReleaseCapture();
                        let _ = SendMessageW(
                            HWND(hraw as *mut core::ffi::c_void),
                            WM_NCLBUTTONDOWN,
                            Some(windows::Win32::Foundation::WPARAM(HTCAPTION as usize)),
                            Some(windows::Win32::Foundation::LPARAM(0)),
                        );
                    }
                    Ok(())
                }))?;
        }

        // Subclass for instant auto-dismiss when clicking anywhere outside or pressing Escape.
        {
            let f = Arc::clone(&flyout);
            let act = Arc::clone(&actions);
            let q = queue.clone();
            FLYOUT_HOOK.lock().unwrap().0 = Some(FlyoutHook {
                on_blur: Box::new(move || {
                    let f2 = Arc::clone(&f);
                    let a2 = Arc::clone(&act);
                    let _ = q.TryEnqueue(&DispatcherQueueHandler::new(move || {
                        f2.hide(&a2);
                        Ok(())
                    }));
                }),
            });
            unsafe {
                let _ = SetWindowSubclass(hwnd, Some(flyout_subclass_proc), 2, 0);
            }
        }

        let _ = app_window.Hide();
        Ok(flyout)
    }

    fn hwnd(&self) -> HWND {
        HWND(self.hwnd_raw as *mut core::ffi::c_void)
    }

    pub fn is_visible(&self) -> bool {
        self.visible.load(Ordering::Relaxed)
    }

    pub fn set_pin_state(&self, pinned: bool) {
        set_text(&self.pin_text, if pinned { "已置顶" } else { "置顶" });
    }

    pub fn is_pinned(&self) -> bool {
        FLYOUT_PINNED.load(Ordering::Relaxed)
    }

    /// Pin the flyout itself: keep it visible on blur, stay topmost, and allow dragging.
    pub fn set_pinned(&self, pinned: bool) {
        FLYOUT_PINNED.store(pinned, Ordering::SeqCst);
        self.set_pin_state(pinned);
        if pinned {
            if self.is_visible() && FLYOUT_CUSTOM_POS.lock().unwrap().is_none() {
                let mut r = RECT::default();
                if unsafe { GetWindowRect(self.hwnd(), &mut r) }.is_ok() {
                    *FLYOUT_CUSTOM_POS.lock().unwrap() = Some((r.left, r.top));
                }
            }
            if let Ok(presenter) = self.app_window.Presenter().and_then(|p| p.cast::<OverlappedPresenter>()) {
                let _ = presenter.SetIsAlwaysOnTop(true);
            }
            unsafe {
                let _ = SetWindowPos(
                    self.hwnd(),
                    Some(HWND_TOPMOST),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
        } else {
            *FLYOUT_CUSTOM_POS.lock().unwrap() = None;
        }
    }

    pub fn apply_theme(&self, theme: ThemeId) {
        let p = theme.palette();
        set_border_bg(&self.root_border, p.flyout_bg);
        set_border_stroke(&self.root_border, p.flyout_border);
        for c in &self.cards {
            set_border_bg(c, p.card_bg);
            set_border_stroke(c, p.card_border);
        }
        set_border_bg(&self.wave_card, p.subcard_bg);
        set_border_stroke(&self.wave_card, p.surface_border);
        for t in &self.tracks {
            set_border_bg(t, p.track_bg);
        }
        match p.festive {
            FestiveKind::None => {
                let _ = self.festive_line.SetVisibility(Visibility::Collapsed);
                let _ = self.festive_tag.SetVisibility(Visibility::Collapsed);
            }
            FestiveKind::Christmas => {
                let _ = self.festive_line.SetVisibility(Visibility::Visible);
                set_border_bg(&self.festive_line, 0xAAF4C97A);
                let _ = self.festive_tag.SetVisibility(Visibility::Visible);
                set_text(&self.festive_tag_text, "❄ 圣诞");
            }
            FestiveKind::SpringFestival => {
                let _ = self.festive_line.SetVisibility(Visibility::Visible);
                set_border_bg(&self.festive_line, 0xCCF7CA72);
                let _ = self.festive_tag.SetVisibility(Visibility::Visible);
                set_text(&self.festive_tag_text, "🏮 新春");
            }
        }
    }

    pub fn toggle(&self, snap: &PowerSnapshot, pinned: bool, actions: &FlyoutActions) {
        if self.is_visible() {
            self.hide(actions);
            return;
        }
        // Debounce: if clicking the tray icon just blurred & auto-hid the flyout <280ms ago, stay hidden.
        if let Some(t) = *self.last_hidden.lock().unwrap() {
            if t.elapsed().as_millis() < 280 {
                return;
            }
        }
        self.show(snap, pinned, actions);
    }

    pub fn show(&self, snap: &PowerSnapshot, _pinned: bool, actions: &FlyoutActions) {
        let pinned = self.is_pinned();
        self.set_pinned(pinned);
        self.update(snap);
        let mut rect = self.compute_anchor_rect();
        if pinned {
            if let Some((x, y)) = *FLYOUT_CUSTOM_POS.lock().unwrap() {
                rect.X = x;
                rect.Y = y;
            } else {
                *FLYOUT_CUSTOM_POS.lock().unwrap() = Some((rect.X, rect.Y));
            }
        }
        let _ = self.app_window.MoveAndResize(rect);
        // WinUI 3 requires Window::Activate() to initialize and render its XAML Island!
        if !self.activated_once.swap(true, Ordering::SeqCst) {
            let _ = self.window.Activate();
            if let Ok(presenter) = self.app_window.Presenter().and_then(|p| p.cast::<OverlappedPresenter>()) {
                let _ = presenter.SetBorderAndTitleBar(false, false);
                let _ = presenter.SetIsAlwaysOnTop(true);
            }
            unsafe {
                let h = self.hwnd();
                let style = GetWindowLongPtrW(h, GWL_STYLE) as u32;
                let clean = (style & !(WS_CAPTION.0 | WS_THICKFRAME.0)) | WS_POPUP.0;
                SetWindowLongPtrW(h, GWL_STYLE, clean as isize);
                let _ = SetWindowPos(
                    h,
                    None,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
            }
            let _ = self.app_window.MoveAndResize(rect);
        } else {
            let _ = self.app_window.Show();
            let _ = self.window.Activate();
        }
        unsafe {
            let _ = SetForegroundWindow(self.hwnd());
        }
        self.visible.store(true, Ordering::SeqCst);
        (actions.on_visibility_changed)(true);
    }

    pub fn hide(&self, actions: &FlyoutActions) {
        if self.visible.swap(false, Ordering::SeqCst) {
            *self.last_hidden.lock().unwrap() = Some(Instant::now());
            let _ = self.app_window.Hide();
            (actions.on_visibility_changed)(false);
        }
    }

    fn compute_anchor_rect(&self) -> RectInt32 {
        unsafe {
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let hmon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
            let mut info = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            let work = if GetMonitorInfoW(hmon, &mut info).as_bool() {
                info.rcWork
            } else {
                windows::Win32::Foundation::RECT { left: 0, top: 0, right: 1920, bottom: 1040 }
            };
            let dpi = GetDpiForWindow(self.hwnd()).max(96) as i32;
            let w = FLYOUT_W_DIP * dpi / 96;
            let h = FLYOUT_H_DIP * dpi / 96;
            let margin = 12 * dpi / 96;

            // Anchor cleanly near the tray icon X, clamped strictly inside the monitor's work area.
            let min_x = work.left + margin;
            let max_x = (work.right - w - margin).max(min_x);
            let preferred_x = pt.x - w / 2;
            let x = preferred_x.clamp(min_x, max_x);

            // Place above bottom taskbar, or below top taskbar if cursor is near the top edge.
            let y = if pt.y < work.top + (work.bottom - work.top) / 3 {
                work.top + margin
            } else {
                (work.bottom - h - margin).max(work.top + margin)
            };

            RectInt32 { X: x, Y: y, Width: w, Height: h }
        }
    }

    pub fn update(&self, s: &PowerSnapshot) {
        let est = &s.estimate;
        let m_color = mode_color(s.mode);
        let discharging = matches!(s.mode, PowerMode::Discharging | PowerMode::Hybrid);

        set_border_bg(&self.status_dot, m_color);
        set_border_bg(&self.status_pill, (m_color & 0x00FF_FFFF) | 0x1A00_0000);
        set_border_stroke(&self.status_pill, (m_color & 0x00FF_FFFF) | 0x4D00_0000);
        set_text(
            &self.status_text,
            match s.mode {
                PowerMode::Charging => "充电中",
                PowerMode::Discharging => "电池供电",
                PowerMode::Hybrid => "混合补电",
                PowerMode::PluggedIdle => "已接通",
                PowerMode::Unknown => "连接中",
            },
        );

        let system_load_w = if discharging { s.discharge_w } else { est.system_load_w };
        let hero_w = if discharging { s.discharge_w } else { est.adapter_output_w };
        let l_color = load_color(system_load_w);

        set_border_bg(&self.tier_pill, (l_color & 0x00FF_FFFF) | 0x1E00_0000);
        set_text_color(&self.tier_text, l_color);
        set_text(&self.tier_text, load_tier_label(system_load_w));
        set_border_bg(&self.gauge_fill, l_color);
        let _ = self.gauge_fill.SetWidth(((hero_w / 100.0).clamp(0.0, 1.0) * 288.0).max(3.0));

        if discharging {
            set_text(&self.hero_label, "整机实时输出（电池实测）");
            set_text(&self.hero_watts, &format!("−{:.1} W", s.discharge_w));
            set_text(&self.charger_text, "电池直供");
        } else {
            set_text(&self.hero_label, "适配器输出 / 主机负载");
            set_text(&self.hero_watts, &format!("≈{:.1} W", est.adapter_output_w));
            set_text(
                &self.charger_text,
                &format!("{} · 主机 ≈{:.1} W", s.charger.short_label(), est.system_load_w),
            );
        }

        let (glyph, time_msg) = match s.mode {
            PowerMode::Discharging | PowerMode::Hybrid => {
                if s.discharge_w > 0.5 && s.remaining_wh > 0.1 {
                    ("\u{E823}", format!("预计续航约 {}", format_duration_hours(s.remaining_wh / s.discharge_w)))
                } else {
                    ("\u{E823}", "正在计算剩余续航…".to_string())
                }
            }
            PowerMode::Charging => {
                let to_full = (s.full_wh - s.remaining_wh).max(0.0);
                if s.charge_w > 1.0 && to_full > 0.2 {
                    ("\u{E945}", format!("预计 {} 充满 · 充电 +{:.1} W", format_duration_hours(to_full / s.charge_w * 1.12), s.charge_w))
                } else {
                    ("\u{E945}", "即将充满 · 涓流维护中".to_string())
                }
            }
            PowerMode::PluggedIdle => {
                if system_load_w > 0.5 && s.remaining_wh > 0.1 {
                    ("\u{E823}", format!("已满电 · 断电约续航 {}", format_duration_hours(s.remaining_wh / system_load_w)))
                } else {
                    ("\u{E945}", "外接电源供电 · 电池已充满".to_string())
                }
            }
            PowerMode::Unknown => ("\u{E823}", "正在连接传感器…".to_string()),
        };
        let _ = self.time_icon.SetGlyph(&HSTRING::from(glyph));
        set_text(&self.time_text, &time_msg);

        // Battery capsule
        let pct = s.battery_percent.clamp(0.0, 100.0);
        let _ = self.batt_fill.SetWidth((pct / 100.0 * 31.0).clamp(2.0, 31.0));
        let batt_col = if s.mode == PowerMode::Charging {
            0xFF34D399
        } else if pct < 15.0 {
            0xFFFB7185
        } else if pct < 30.0 {
            0xFFF59E0B
        } else {
            0xFF34D399
        };
        set_border_bg(&self.batt_fill, batt_col);
        let _ = self.batt_bolt.SetVisibility(if s.mode == PowerMode::Charging {
            Visibility::Visible
        } else {
            Visibility::Collapsed
        });
        set_text(&self.batt_main, &format!("{:.1}%  ·  {:.1} / {:.1} Wh", pct, s.remaining_wh, s.full_wh));
        set_text(&self.batt_sub, &format!("{:.2} V · {:.2} A · 健康 {:.1}%", s.voltage_v, s.battery_current_a, s.health_percent));
        let rate = match s.mode {
            PowerMode::Charging => format!("+{:.1} W", s.charge_w),
            PowerMode::Discharging | PowerMode::Hybrid => format!("−{:.1} W", s.discharge_w),
            PowerMode::PluggedIdle => "满电".to_string(),
            PowerMode::Unknown => "--".to_string(),
        };
        set_text(&self.batt_rate, &rate);
        set_text_color(&self.batt_rate, if discharging { 0xFFF59E0B } else { 0xFF34D399 });

        // Hardware breakdown bars
        let denom = system_load_w.max(s.package_w + est.rest_w).max(0.1);
        let non_dgpu_rest = (est.rest_w - est.dgpu_w).max(0.0);
        set_text(&self.pkg_label, &format!("{}（CPU {:.1} / 核显 {:.1}）", s.platform.label(), s.cpu_w, s.gpu_w));
        set_text(&self.pkg_val, &format!("{:.1} W", s.package_w));
        let _ = self.pkg_bar.SetWidth(((s.package_w / denom).clamp(0.0, 1.0) * 288.0).max(if s.package_w > 0.1 { 3.0 } else { 0.0 }));

        set_text(&self.rest_val, &format!("≈{:.1} W", non_dgpu_rest));
        let _ = self.rest_bar.SetWidth(((non_dgpu_rest / denom).clamp(0.0, 1.0) * 288.0).max(if non_dgpu_rest > 0.1 { 3.0 } else { 0.0 }));

        if s.dgpu_active {
            set_text(&self.dgpu_label, &format!("NVIDIA 独显（负载 {}%）", s.dgpu_util));
            set_text(
                &self.dgpu_val,
                &if est.dgpu_measured { format!("实测 {:.1} W", est.dgpu_w) } else { format!("≈{:.1} W", est.dgpu_w) },
            );
            let _ = self.dgpu_bar.SetWidth(((est.dgpu_w / denom).clamp(0.0, 1.0) * 288.0).max(4.0));
        } else {
            set_text(&self.dgpu_label, "NVIDIA 独显（深度休眠）");
            set_text(&self.dgpu_val, "0.0 W");
            let _ = self.dgpu_bar.SetWidth(0.0);
        }

        // Mini 16-bar waveform
        let hist = &s.history;
        let max_v = hist.iter().map(|p| p.total_w).fold(0.0f32, f32::max);
        let scale = if max_v > 65.0 { 100.0 } else if max_v > 38.0 { 65.0 } else { 42.0 };
        set_text(&self.wave_stats, &format!("峰值 {:.1} W · 均值 {:.1} W", s.peak_w, s.avg_w));

        let n = hist.len();
        let start = n.saturating_sub(FLY_BARS);
        let slice = &hist[start..];
        let pad = FLY_BARS.saturating_sub(slice.len());
        for i in 0..FLY_BARS {
            if i < pad {
                let _ = self.bars[i].SetHeight(2.0);
                let _ = self.bars[i].SetBackground(&self.brush_muted);
            } else {
                let w = slice[i - pad].total_w;
                let h = ((w / scale).clamp(0.0, 1.0) * 22.0).max(2.5) as f64;
                let _ = self.bars[i].SetHeight(h);
                let brush = if w < 15.0 {
                    &self.brush_teal
                } else if w < 35.0 {
                    &self.brush_cyan
                } else if w < 60.0 {
                    &self.brush_amber
                } else {
                    &self.brush_coral
                };
                let _ = self.bars[i].SetBackground(brush);
            }
        }
    }
}
