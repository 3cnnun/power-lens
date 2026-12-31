//! Standalone Win32 layered floating widget (Card / Compact capsule / Bubble).
//!
//! The flyout is completely independent from the WinUI main window:
//!  - its "pin" state only affects the flyout itself (`WS_EX_TOPMOST` + stay on blur);
//!  - dragging works like an ordinary window (press and move, no long-press delay);
//!  - dragging the border resizes it, and crossing size thresholds morphs it between
//!    Card <-> Compact capsule <-> Bubble automatically;
//!  - the Bubble snaps half off-screen when released near a side edge;
//!  - a right-click context menu gives access to every form / action.
//!
//! Rendering is done by `flyout_view` with GDI+ into a premultiplied DIB and pushed
//! through `UpdateLayeredWindow`, avoiding WinUI 3 XAML Island layout limitations.

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::sync::Arc;
use std::sync::Once;
use std::time::Instant;

use naui_winui3::Microsoft::UI::Dispatching::DispatcherQueue;
use windows::core::{PCWSTR, w};
use windows::Win32::Foundation::{
    GetLastError, HINSTANCE, HMODULE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
    ScreenToClient,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForSystem, GetDpiForWindow};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, VK_ESCAPE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CREATESTRUCTW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu,
    DestroyWindow, GWLP_USERDATA, GetCursorPos, GetWindowLongPtrW, GetWindowRect, HWND_NOTOPMOST,
    HWND_TOPMOST, IDC_ARROW, IDC_HAND, IDC_SIZENESW, IDC_SIZENS, IDC_SIZENWSE, IDC_SIZEWE,
    LoadCursorW, MA_NOACTIVATE, MF_CHECKED, MF_SEPARATOR, MF_STRING, PostMessageW, RegisterClassExW,
    SW_HIDE, SW_SHOW, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    SetCursor, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, ShowWindow, TPM_RETURNCMD,
    TPM_RIGHTBUTTON, TrackPopupMenu, WA_INACTIVE, WM_ACTIVATE, WM_CAPTURECHANGED, WM_DPICHANGED,
    WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE,
    WM_NCCREATE, WM_NCDESTROY, WM_RBUTTONUP, WM_SETCURSOR, WNDCLASSEXW, WS_EX_LAYERED,
    WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows_core::Result;

use crate::flyout_view::{
    BUBBLE_DIP, CARD_H_DIP, CARD_W_DIP, COMPACT_H_DIP, COMPACT_W_DIP, card_button_at,
};
use crate::sampler::PowerSnapshot;
use crate::theme::{ThemeId, ThemePalette, load_pref, save_pref};

const WM_MOUSELEAVE: u32 = 0x02A3;

// Resize / morph thresholds (DIP).
const CARD_TO_COMPACT_W: f32 = 240.0;
const CARD_TO_COMPACT_H: f32 = 90.0;
const CARD_MIN_W: f32 = 241.0;
const CARD_MIN_H: f32 = 91.0;
const CARD_MAX_W: f32 = 720.0;
const CARD_MAX_H: f32 = 900.0;
const COMPACT_TO_BUBBLE_W: f32 = 96.0;
const COMPACT_TO_CARD_W: f32 = 300.0;
const COMPACT_MIN_W: f32 = 97.0;
const COMPACT_MAX_W: f32 = 299.0;
/// How close (DIP) the bubble needs to be to a side edge to snap half off-screen.
const BUBBLE_SNAP_DIP: f32 = 22.0;

pub struct FlyoutActions {
    pub on_open_main: Box<dyn Fn() + Send + Sync>,
    pub on_toggle_pin: Box<dyn Fn() -> bool + Send + Sync>,
    pub on_open_settings: Box<dyn Fn() + Send + Sync>,
    pub on_exit: Box<dyn Fn() + Send + Sync>,
    pub on_visibility_changed: Box<dyn Fn(bool) + Send + Sync>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FlyForm {
    Card,
    Compact,
    Bubble,
}

impl FlyForm {
    fn key(self) -> &'static str {
        match self {
            FlyForm::Card => "card",
            FlyForm::Compact => "compact",
            FlyForm::Bubble => "bubble",
        }
    }
    fn from_key(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "compact" | "capsule" => FlyForm::Compact,
            "bubble" | "ball" => FlyForm::Bubble,
            _ => FlyForm::Card,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DockEdge {
    None,
    Left,
    Right,
}

impl DockEdge {
    fn key(self) -> &'static str {
        match self {
            DockEdge::None => "none",
            DockEdge::Left => "left",
            DockEdge::Right => "right",
        }
    }
    fn from_key(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "left" => DockEdge::Left,
            "right" => DockEdge::Right,
            _ => DockEdge::None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ButtonId {
    OpenMain,
    Pin,
    Settings,
    Exit,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum DragKind {
    Move,
    Resize,
    Button(ButtonId),
}

#[derive(Clone, Copy, Default)]
struct EdgeFlags {
    left: bool,
    right: bool,
    top: bool,
    bottom: bool,
}

impl EdgeFlags {
    fn any(&self) -> bool {
        self.left || self.right || self.top || self.bottom
    }
}

#[derive(Clone, Copy)]
struct DragState {
    kind: DragKind,
    start_cursor: POINT,
    start_rect: RECT,
    moved: bool,
    edge: EdgeFlags,
}

struct Inner {
    form: FlyForm,
    pinned: bool,
    visible: bool,
    last_hidden: Option<Instant>,
    card_w_dip: f32,
    card_h_dip: f32,
    pos: Option<(i32, i32)>,
    dock: DockEdge,
    theme: ThemePalette,
    last_snap: Option<PowerSnapshot>,
    drag: Option<DragState>,
    hover: Option<ButtonId>,
    pressed: Option<ButtonId>,
    menu_open: bool,
    tracking_leave: bool,
}

pub struct TrayFlyout {
    hwnd: Cell<isize>,
    inner: RefCell<Inner>,
    actions: Arc<FlyoutActions>,
}

// All window access happens on the WinUI UI thread. The main loop only hands us
// shared references (via Arc) from UI-thread callbacks, so manual Sync is sound.
unsafe impl Send for TrayFlyout {}
unsafe impl Sync for TrayFlyout {}

fn rect_w(r: &RECT) -> i32 {
    r.right - r.left
}
fn rect_h(r: &RECT) -> i32 {
    r.bottom - r.top
}

fn dpi_scale(hwnd: HWND) -> f32 {
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    dpi.max(96) as f32 / 96.0
}

fn px(dip: f32, scale: f32) -> i32 {
    (dip * scale).round() as i32
}

fn form_px_size(form: FlyForm, card_w_dip: f32, card_h_dip: f32, scale: f32) -> (i32, i32) {
    match form {
        FlyForm::Card => (px(card_w_dip, scale).max(1), px(card_h_dip, scale).max(1)),
        FlyForm::Compact => (
            px(COMPACT_W_DIP, scale).max(1),
            px(COMPACT_H_DIP, scale).max(1),
        ),
        FlyForm::Bubble => {
            let b = px(BUBBLE_DIP, scale).max(1);
            (b, b)
        }
    }
}

unsafe fn monitor_work(hmon: HMONITOR) -> RECT {
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if GetMonitorInfoW(hmon, &mut info).as_bool() {
        info.rcWork
    } else {
        RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        }
    }
}

fn work_rect_at(pt: POINT) -> RECT {
    unsafe {
        let hmon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        monitor_work(hmon)
    }
}

fn clamp_origin(x: i32, y: i32, w: i32, h: i32, work: RECT, margin: i32) -> (i32, i32) {
    let min_x = work.left + margin;
    let max_x = (work.right - w - margin).max(min_x);
    let min_y = work.top + margin;
    let max_y = (work.bottom - h - margin).max(min_y);
    (x.clamp(min_x, max_x), y.clamp(min_y, max_y))
}

fn load_card_size() -> (f32, f32) {
    let raw = load_pref("flyout_card_size");
    let mut it = raw.trim().split(',');
    let w = it
        .next()
        .and_then(|s| s.trim().parse::<f32>().ok())
        .unwrap_or(CARD_W_DIP);
    let h = it
        .next()
        .and_then(|s| s.trim().parse::<f32>().ok())
        .unwrap_or(CARD_H_DIP);
    (
        w.clamp(CARD_MIN_W, CARD_MAX_W),
        h.clamp(CARD_MIN_H, CARD_MAX_H),
    )
}

fn save_card_size(w: f32, h: f32) {
    save_pref("flyout_card_size", &format!("{:.2},{:.2}", w, h));
}

fn load_pos() -> Option<(i32, i32)> {
    let raw = load_pref("flyout_pos");
    let mut it = raw.trim().split(',');
    let x = it.next()?.trim().parse::<i32>().ok()?;
    let y = it.next()?.trim().parse::<i32>().ok()?;
    Some((x, y))
}

fn save_pos(pos: (i32, i32)) {
    save_pref("flyout_pos", &format!("{},{}", pos.0, pos.1));
}

unsafe fn get_rect(hwnd: HWND) -> RECT {
    let mut r = RECT::default();
    let _ = GetWindowRect(hwnd, &mut r);
    r
}

fn client_xy(lparam: LPARAM) -> (i32, i32) {
    let x = (lparam.0 & 0xFFFF) as i16 as i32;
    let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
    (x, y)
}

fn edge_cursor(e: EdgeFlags) -> PCWSTR {
    if (e.left && e.top) || (e.right && e.bottom) {
        IDC_SIZENWSE
    } else if (e.right && e.top) || (e.left && e.bottom) {
        IDC_SIZENESW
    } else if e.left || e.right {
        IDC_SIZEWE
    } else {
        IDC_SIZENS
    }
}

enum ResizeOutcome {
    Apply(RECT),
    Switch(FlyForm, i32, i32, i32, i32),
}

static CLASS_ONCE: Once = Once::new();

fn ensure_window_class() {
    CLASS_ONCE.call_once(|| unsafe {
        let hinstance = GetModuleHandleW(None)
            .map(|m: HMODULE| HINSTANCE(m.0))
            .unwrap_or_default();
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: Default::default(),
            lpfnWndProc: Some(wndproc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: Default::default(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hbrBackground: Default::default(),
            lpszMenuName: PCWSTR::null(),
            lpszClassName: w!("PowerLensFlyoutWindow"),
            hIconSm: Default::default(),
        };
        let atom = RegisterClassExW(&wc);
        if atom == 0 {
            // Class may already exist in this process; CreateWindowExW will report a real error.
            let _ = GetLastError();
        }
    });
}

unsafe fn module_instance() -> HINSTANCE {
    GetModuleHandleW(None)
        .map(|m: HMODULE| HINSTANCE(m.0))
        .unwrap_or_default()
}

impl TrayFlyout {
    pub fn create(
        _queue: DispatcherQueue,
        initial_theme: ThemeId,
        actions: Arc<FlyoutActions>,
    ) -> Result<Arc<Self>> {
        ensure_window_class();

        let form = FlyForm::from_key(&load_pref("flyout_form"));
        let (card_w_dip, card_h_dip) = load_card_size();
        let pos = load_pos();
        let dock = DockEdge::from_key(&load_pref("flyout_dock"));

        let scale = unsafe { GetDpiForSystem().max(96) as f32 / 96.0 };
        let (w0, h0) = form_px_size(form, card_w_dip, card_h_dip, scale);

        let flyout = Arc::new(Self {
            hwnd: Cell::new(0),
            actions: Arc::clone(&actions),
            inner: RefCell::new(Inner {
                form,
                pinned: false,
                visible: false,
                last_hidden: None,
                card_w_dip,
                card_h_dip,
                pos,
                dock,
                theme: initial_theme.palette(),
                last_snap: None,
                drag: None,
                hover: None,
                pressed: None,
                menu_open: false,
                tracking_leave: false,
            }),
        });

        let ptr = Arc::as_ptr(&flyout) as *const c_void;
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOOLWINDOW,
                w!("PowerLensFlyoutWindow"),
                w!("PowerLens Flyout"),
                WS_POPUP,
                0,
                0,
                w0,
                h0,
                None,
                None,
                Some(module_instance()),
                Some(ptr),
            )?
        };
        flyout.hwnd.set(hwnd.0 as isize);

        // Recompute canonical size with the real window DPI.
        let real_scale = dpi_scale(hwnd);
        let (w, h) = form_px_size(form, card_w_dip, card_h_dip, real_scale);
        unsafe {
            let _ = SetWindowPos(
                hwnd,
                None,
                0,
                0,
                w,
                h,
                SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
        Ok(flyout)
    }

    fn hwnd(&self) -> HWND {
        HWND(self.hwnd.get() as *mut c_void)
    }

    pub fn is_visible(&self) -> bool {
        self.inner.borrow().visible
    }

    pub fn is_pinned(&self) -> bool {
        self.inner.borrow().pinned
    }

    pub fn apply_theme(&self, theme: ThemeId) {
        {
            self.inner.borrow_mut().theme = theme.palette();
        }
        self.repaint();
    }

    pub fn update(&self, snap: &PowerSnapshot) {
        {
            let mut s = self.inner.borrow_mut();
            s.last_snap = Some(snap.clone());
        }
        self.repaint();
    }

    fn repaint(&self) {
        let hwnd = self.hwnd();
        if hwnd.0.is_null() {
            return;
        }
        let (form, pinned, dock, theme, snap, hover, pressed) = {
            let s = self.inner.borrow();
            if !s.visible {
                return;
            }
            (
                s.form,
                s.pinned,
                s.dock,
                s.theme,
                s.last_snap.clone(),
                s.hover,
                s.pressed,
            )
        };
        let rect = unsafe { get_rect(hwnd) };
        let dpi = unsafe { GetDpiForWindow(hwnd).max(96) as i32 };
        let view = crate::flyout_view::FlyView {
            form,
            width_px: rect_w(&rect).max(1),
            height_px: rect_h(&rect).max(1),
            dpi,
            theme,
            snap: snap.as_ref(),
            pinned,
            hover,
            pressed,
            dock,
        };
        let _ = crate::flyout_view::render(hwnd, &view);
    }

    /// Pin the flyout itself: stay visible on blur, topmost, and remember position.
    pub fn set_pinned(&self, pinned: bool) {
        let hwnd = self.hwnd();
        let captured = if pinned && !hwnd.0.is_null() {
            let r = unsafe { get_rect(hwnd) };
            Some((r.left, r.top))
        } else {
            None
        };
        {
            let mut s = self.inner.borrow_mut();
            s.pinned = pinned;
            if pinned && s.visible && s.pos.is_none() {
                if let Some(p) = captured {
                    s.pos = Some(p);
                    save_pos(p);
                }
            }
        }
        if !hwnd.0.is_null() {
            unsafe {
                let insert = if pinned {
                    Some(HWND_TOPMOST)
                } else {
                    Some(HWND_NOTOPMOST)
                };
                let _ = SetWindowPos(
                    hwnd,
                    insert,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
        }
        self.repaint();
    }

    pub fn toggle(&self, snap: &PowerSnapshot, _pinned: bool, _actions: &FlyoutActions) {
        if self.inner.borrow().visible {
            self.hide_internal();
            return;
        }
        // Debounce: tray icon click that just blurred/hid the flyout <280ms ago stays hidden.
        let recent = self
            .inner
            .borrow()
            .last_hidden
            .map(|t| t.elapsed().as_millis() < 280)
            .unwrap_or(false);
        if recent {
            return;
        }
        self.show(snap, false, _actions);
    }

    pub fn show(&self, snap: &PowerSnapshot, _pinned: bool, _actions: &FlyoutActions) {
        let hwnd = self.hwnd();
        if hwnd.0.is_null() {
            return;
        }
        let (form, pinned, pos, dock, card_w, card_h) = {
            let mut s = self.inner.borrow_mut();
            s.last_snap = Some(snap.clone());
            s.drag = None;
            s.hover = None;
            s.pressed = None;
            s.menu_open = false;
            s.tracking_leave = false;
            // Compact capsule / bubble are persistent floating widgets: auto-pin them.
            if s.form != FlyForm::Card && !s.pinned {
                s.pinned = true;
            }
            (
                s.form,
                s.pinned,
                s.pos,
                s.dock,
                s.card_w_dip,
                s.card_h_dip,
            )
        };

        let scale = dpi_scale(hwnd);
        let (w, h) = form_px_size(form, card_w, card_h, scale);
        let margin = px(6.0, scale);
        let (x, y) = match pos {
            Some((px0, py0)) => {
                if form == FlyForm::Bubble && dock != DockEdge::None {
                    (px0, py0)
                } else {
                    let work = work_rect_at(POINT {
                        x: px0 + w / 2,
                        y: py0 + h / 2,
                    });
                    clamp_origin(px0, py0, w, h, work, margin)
                }
            }
            None => compute_anchor(hwnd, w, h),
        };

        {
            let mut s = self.inner.borrow_mut();
            s.visible = true;
            if pinned && s.pos.is_none() {
                s.pos = Some((x, y));
                save_pos((x, y));
            }
        }

        unsafe {
            let insert = if pinned {
                Some(HWND_TOPMOST)
            } else {
                Some(HWND_NOTOPMOST)
            };
            let _ = SetWindowPos(hwnd, insert, x, y, w, h, SWP_NOACTIVATE);
        }
        self.repaint();
        unsafe {
            if pinned {
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            } else {
                let _ = ShowWindow(hwnd, SW_SHOW);
                // Force above ordinary windows even when the shell call does not grant
                // foreground activation rights (e.g. invoked from a tray callback).
                let _ = SetWindowPos(
                    hwnd,
                    Some(HWND_TOPMOST),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
                let _ = SetWindowPos(
                    hwnd,
                    Some(HWND_NOTOPMOST),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
                let _ = SetForegroundWindow(hwnd);
            }
        }
        (self.actions.on_visibility_changed)(true);
    }

    /// Current widget form — used by the tray context menu to mark the active form.
    pub fn current_form(&self) -> FlyForm {
        self.inner.borrow().form
    }

    /// Show the flyout forced into `target` form (tray context menu:
    /// 显示浮窗 / 显示迷你胶囊 / 显示悬浮球). No-op when already visible in that form.
    pub fn show_form(&self, snap: &PowerSnapshot, target: FlyForm, actions: &FlyoutActions) {
        {
            let s = self.inner.borrow();
            if s.visible && s.form == target {
                return;
            }
        }
        self.switch_form(target);
        self.show(snap, false, actions);
    }

    pub fn hide(&self, _actions: &FlyoutActions) {
        self.hide_internal();
    }

    fn hide_internal(&self) {
        let hwnd = self.hwnd();
        {
            let mut s = self.inner.borrow_mut();
            if !s.visible {
                return;
            }
            s.visible = false;
            s.last_hidden = Some(Instant::now());
            s.drag = None;
            s.hover = None;
            s.pressed = None;
            s.tracking_leave = false;
        }
        unsafe {
            let _ = ReleaseCapture();
            if !hwnd.0.is_null() {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
        }
        (self.actions.on_visibility_changed)(false);
    }

    fn perform_button(&self, id: ButtonId) {
        match id {
            ButtonId::OpenMain => {
                self.hide_internal();
                (self.actions.on_open_main)();
            }
            ButtonId::Pin => {
                let _ = (self.actions.on_toggle_pin)();
                self.repaint();
            }
            ButtonId::Settings => {
                self.hide_internal();
                (self.actions.on_open_settings)();
            }
            ButtonId::Exit => {
                self.hide_internal();
                (self.actions.on_exit)();
            }
        }
    }

    /// Change the widget form programmatically (context menu / capsule & bubble clicks).
    fn switch_form(&self, target: FlyForm) {
        let hwnd = self.hwnd();
        if hwnd.0.is_null() {
            return;
        }
        let (old_form, dock, card_w_dip, card_h_dip) = {
            let s = self.inner.borrow();
            (s.form, s.dock, s.card_w_dip, s.card_h_dip)
        };
        if old_form == target && !(target == FlyForm::Bubble && dock != DockEdge::None) {
            return;
        }
        let rect = unsafe { get_rect(hwnd) };
        let scale = dpi_scale(hwnd);
        let (nw, nh) = form_px_size(target, card_w_dip, card_h_dip, scale);
        let margin = px(8.0, scale);
        let center_x = (rect.left + rect.right) / 2;
        let center_y = (rect.top + rect.bottom) / 2;
        let work = work_rect_at(POINT {
            x: center_x,
            y: center_y,
        });

        let (raw_x, raw_y) = match (old_form, target) {
            (FlyForm::Bubble, _) if dock != DockEdge::None => {
                let x = if dock == DockEdge::Left {
                    work.left + margin
                } else {
                    work.right - nw - margin
                };
                (x, center_y - nh / 2)
            }
            (FlyForm::Bubble, _) => (center_x - nw / 2, center_y - nh / 2),
            (FlyForm::Compact, FlyForm::Card) => (rect.left, rect.bottom - nh),
            _ => (rect.left, rect.top),
        };
        let (x, y) = clamp_origin(raw_x, raw_y, nw, nh, work, 0);

        {
            let mut s = self.inner.borrow_mut();
            s.form = target;
            s.dock = DockEdge::None;
            s.hover = None;
            s.pressed = None;
            s.drag = None;
            s.pos = Some((x, y));
        }
        save_pref("flyout_form", target.key());
        save_pref("flyout_dock", "none");
        save_pos((x, y));
        unsafe {
            let _ = ReleaseCapture();
            let _ = SetWindowPos(hwnd, None, x, y, nw, nh, SWP_NOZORDER | SWP_NOACTIVATE);
        }
        if target != FlyForm::Card {
            self.set_pinned(true);
        } else {
            self.repaint();
        }
    }

    fn window_size(&self) -> (i32, i32) {
        let hwnd = self.hwnd();
        if hwnd.0.is_null() {
            return (1, 1);
        }
        let r = unsafe { get_rect(hwnd) };
        (rect_w(&r).max(1), rect_h(&r).max(1))
    }

    fn edge_at(&self, px_x: i32, px_y: i32) -> EdgeFlags {
        let (form, scale) = {
            let s = self.inner.borrow();
            (s.form, dpi_scale(self.hwnd()))
        };
        let (w, h) = self.window_size();
        let (wf, hf) = (w as f32, h as f32);
        let m = 8.0 * scale;
        let mut e = EdgeFlags::default();
        match form {
            FlyForm::Card => {
                if (px_x as f32) <= m {
                    e.left = true;
                } else if (px_x as f32) >= wf - m {
                    e.right = true;
                }
                if (px_y as f32) <= m {
                    e.top = true;
                } else if (px_y as f32) >= hf - m {
                    e.bottom = true;
                }
            }
            FlyForm::Compact => {
                if (px_x as f32) <= m {
                    e.left = true;
                } else if (px_x as f32) >= wf - m {
                    e.right = true;
                }
            }
            FlyForm::Bubble => {}
        }
        e
    }

    fn cursor_for_pos(&self, px_x: i32, px_y: i32) -> PCWSTR {
        let e = self.edge_at(px_x, px_y);
        if e.any() {
            return edge_cursor(e);
        }
        let form = self.inner.borrow().form;
        match form {
            FlyForm::Card => {
                let (w, h) = self.window_size();
                if card_button_at(w, h, px_x, px_y).is_some() {
                    IDC_HAND
                } else {
                    IDC_ARROW
                }
            }
            FlyForm::Compact | FlyForm::Bubble => IDC_HAND,
        }
    }

    fn update_hover_from_client(&self, px_x: i32, px_y: i32) {
        let form = self.inner.borrow().form;
        let hover = if form == FlyForm::Card {
            let (w, h) = self.window_size();
            card_button_at(w, h, px_x, px_y)
        } else {
            None
        };
        let changed = {
            let mut s = self.inner.borrow_mut();
            let old = s.hover;
            s.hover = hover;
            old != hover
        };
        if changed {
            self.repaint();
        }
    }

    fn compute_resize(&self, state: &DragState, dx: i32, dy: i32, scale: f32) -> ResizeOutcome {
        let (form, card_w_dip, card_h_dip) = {
            let s = self.inner.borrow();
            (s.form, s.card_w_dip, s.card_h_dip)
        };
        let s = state.start_rect;
        let e = state.edge;
        match form {
            FlyForm::Card => {
                let mut left = s.left;
                let mut right = s.right;
                let mut top = s.top;
                let mut bottom = s.bottom;
                if e.left {
                    left = s.left + dx;
                } else if e.right {
                    right = s.right + dx;
                }
                if e.top {
                    top = s.top + dy;
                } else if e.bottom {
                    bottom = s.bottom + dy;
                }
                let new_w = right - left;
                let new_h = bottom - top;
                if new_w <= px(CARD_TO_COMPACT_W, scale)
                    || new_h <= px(CARD_TO_COMPACT_H, scale)
                {
                    let cw = px(COMPACT_W_DIP, scale);
                    let ch = px(COMPACT_H_DIP, scale);
                    let x = if e.left { right - cw } else { left };
                    let y = if e.top { bottom - ch } else { top };
                    let work = work_rect_at(POINT {
                        x: x + cw / 2,
                        y: y + ch / 2,
                    });
                    let (x, y) = clamp_origin(x, y, cw, ch, work, 0);
                    return ResizeOutcome::Switch(FlyForm::Compact, x, y, cw, ch);
                }
                // clamp to allowed card range
                let min_w = px(CARD_MIN_W, scale);
                let max_w = px(CARD_MAX_W, scale);
                let min_h = px(CARD_MIN_H, scale);
                let max_h = px(CARD_MAX_H, scale);
                let w = new_w.clamp(min_w, max_w);
                let h = new_h.clamp(min_h, max_h);
                let left = if e.left { right - w } else { left };
                let top = if e.top { bottom - h } else { top };
                ResizeOutcome::Apply(RECT {
                    left,
                    top,
                    right: left + w,
                    bottom: top + h,
                })
            }
            FlyForm::Compact => {
                let mut left = s.left;
                let mut right = s.right;
                if e.left {
                    left = s.left + dx;
                } else if e.right {
                    right = s.right + dx;
                }
                let new_w = right - left;
                if new_w <= px(COMPACT_TO_BUBBLE_W, scale) {
                    let bs = px(BUBBLE_DIP, scale);
                    let x = if e.left { right - bs } else { left };
                    let y = s.top + (rect_h(&s) - bs) / 2;
                    let work = work_rect_at(POINT {
                        x: x + bs / 2,
                        y: y + bs / 2,
                    });
                    let (x, y) = clamp_origin(x, y, bs, bs, work, 0);
                    return ResizeOutcome::Switch(FlyForm::Bubble, x, y, bs, bs);
                }
                if new_w >= px(COMPACT_TO_CARD_W, scale) {
                    let cw = px(card_w_dip, scale);
                    let ch = px(card_h_dip, scale);
                    let x = if e.left { right - cw } else { left };
                    let y = s.top;
                    let work = work_rect_at(POINT {
                        x: x + cw / 2,
                        y: y + ch / 2,
                    });
                    let (x, y) = clamp_origin(x, y, cw, ch, work, 0);
                    return ResizeOutcome::Switch(FlyForm::Card, x, y, cw, ch);
                }
                let w = new_w.clamp(px(COMPACT_MIN_W, scale), px(COMPACT_MAX_W, scale));
                let ch = px(COMPACT_H_DIP, scale);
                let left = if e.left { right - w } else { left };
                ResizeOutcome::Apply(RECT {
                    left,
                    top: s.top,
                    right: left + w,
                    bottom: s.top + ch,
                })
            }
            FlyForm::Bubble => ResizeOutcome::Apply(s),
        }
    }

    fn apply_morph(&self, form: FlyForm, x: i32, y: i32, w: i32, h: i32) {
        let hwnd = self.hwnd();
        let scale = dpi_scale(hwnd);
        {
            let mut s = self.inner.borrow_mut();
            s.form = form;
            s.dock = DockEdge::None;
            s.hover = None;
            s.pressed = None;
            s.drag = None;
            s.pos = Some((x, y));
            if form == FlyForm::Card {
                s.card_w_dip = w as f32 / scale;
                s.card_h_dip = h as f32 / scale;
            }
            save_pref("flyout_form", form.key());
            save_pref("flyout_dock", "none");
            save_pos((x, y));
            save_card_size(s.card_w_dip, s.card_h_dip);
        }
        unsafe {
            let _ = ReleaseCapture();
            let _ = SetWindowPos(hwnd, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
        }
        if form != FlyForm::Card {
            self.set_pinned(true);
        } else {
            self.repaint();
        }
    }

    fn handle_drag_move(&self, hwnd: HWND) {
        let mut state = match self.inner.borrow().drag {
            Some(d) => d,
            None => return,
        };
        let mut cur = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut cur);
        }
        let dx = cur.x - state.start_cursor.x;
        let dy = cur.y - state.start_cursor.y;
        let scale = dpi_scale(hwnd);
        let threshold = px(3.0, scale).max(2);
        if !state.moved {
            if dx.abs() < threshold && dy.abs() < threshold {
                return;
            }
            state.moved = true;
            if let Some(d) = self.inner.borrow_mut().drag.as_mut() {
                d.moved = true;
            }
        }
        match state.kind {
            DragKind::Button(_) => {}
            DragKind::Move => {
                let w = rect_w(&state.start_rect);
                let h = rect_h(&state.start_rect);
                let nx = state.start_rect.left + dx;
                let ny = state.start_rect.top + dy;
                let work = work_rect_at(cur);
                let (nx, ny) = clamp_origin(nx, ny, w, h, work, 0);
                unsafe {
                    let _ = SetWindowPos(
                        hwnd,
                        None,
                        nx,
                        ny,
                        0,
                        0,
                        SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
            }
            DragKind::Resize => match self.compute_resize(&state, dx, dy, scale) {
                ResizeOutcome::Apply(rect) => {
                    let (w, h) = (rect_w(&rect), rect_h(&rect));
                    unsafe {
                        let _ = SetWindowPos(
                            hwnd,
                            None,
                            rect.left,
                            rect.top,
                            w,
                            h,
                            SWP_NOZORDER | SWP_NOACTIVATE,
                        );
                    }
                    self.repaint();
                }
                ResizeOutcome::Switch(form, x, y, w, h) => {
                    self.apply_morph(form, x, y, w, h);
                }
            },
        }
    }

    fn finish_mouse_up(&self, hwnd: HWND, lparam: LPARAM) {
        let drag = {
            let mut s = self.inner.borrow_mut();
            let d = s.drag.take();
            s.pressed = None;
            d
        };
        let Some(d) = drag else {
            return;
        };
        unsafe {
            let _ = ReleaseCapture();
        }
        let visible = self.inner.borrow().visible;
        if !visible {
            return;
        }
        if !d.moved {
            match d.kind {
                DragKind::Button(b) => {
                    let (cx, cy) = client_xy(lparam);
                    let (w, h) = self.window_size();
                    if card_button_at(w, h, cx, cy) == Some(b) {
                        self.perform_button(b);
                    } else {
                        self.update_hover_from_client(cx, cy);
                    }
                }
                DragKind::Move => {
                    let form = self.inner.borrow().form;
                    match form {
                        FlyForm::Compact => self.switch_form(FlyForm::Card),
                        FlyForm::Bubble => self.switch_form(FlyForm::Compact),
                        FlyForm::Card => {
                            let (cx, cy) = client_xy(lparam);
                            self.update_hover_from_client(cx, cy);
                        }
                    }
                }
                DragKind::Resize => {}
            }
            return;
        }
        let form = self.inner.borrow().form;
        if matches!(d.kind, DragKind::Move) {
            let rect = unsafe { get_rect(hwnd) };
            let (w, h) = (rect_w(&rect), rect_h(&rect));
            let mut x = rect.left;
            let mut y = rect.top;
            let mut dock = DockEdge::None;
            if form == FlyForm::Bubble {
                let mut cur = POINT::default();
                unsafe {
                    let _ = GetCursorPos(&mut cur);
                }
                let work = work_rect_at(cur);
                let scale = dpi_scale(hwnd);
                let thresh = px(BUBBLE_SNAP_DIP, scale);
                let dl = x - work.left;
                let dr = work.right - (x + w);
                if dl <= thresh || dr <= thresh {
                    if dl <= dr {
                        dock = DockEdge::Left;
                        x = work.left - w / 2;
                    } else {
                        dock = DockEdge::Right;
                        x = work.right - w / 2;
                    }
                    y = y.clamp(work.top, (work.bottom - h).max(work.top));
                    unsafe {
                        let _ = SetWindowPos(
                            hwnd,
                            None,
                            x,
                            y,
                            0,
                            0,
                            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                        );
                    }
                }
            }
            {
                let mut s = self.inner.borrow_mut();
                s.pos = Some((x, y));
                s.dock = dock;
                s.hover = None;
            }
            save_pos((x, y));
            save_pref("flyout_dock", dock.key());
            self.repaint();
        } else if matches!(d.kind, DragKind::Resize) {
            let rect = unsafe { get_rect(hwnd) };
            let scale = dpi_scale(hwnd);
            {
                let mut s = self.inner.borrow_mut();
                s.pos = Some((rect.left, rect.top));
                if s.form == FlyForm::Card {
                    s.card_w_dip = rect_w(&rect) as f32 / scale;
                    s.card_h_dip = rect_h(&rect) as f32 / scale;
                }
                save_pos((rect.left, rect.top));
                save_card_size(s.card_w_dip, s.card_h_dip);
            }
            save_pref("flyout_dock", "none");
        }
    }

    fn show_menu(&self, screen_x: i32, screen_y: i32) {
        let hwnd = self.hwnd();
        let (form, pinned) = {
            let s = self.inner.borrow();
            (s.form, s.pinned)
        };
        self.inner.borrow_mut().menu_open = true;
        unsafe {
            let _ = SetForegroundWindow(hwnd);
            let Ok(menu) = CreatePopupMenu() else {
                self.inner.borrow_mut().menu_open = false;
                return;
            };
            let check = |on: bool| {
                if on {
                    MF_STRING | MF_CHECKED
                } else {
                    MF_STRING
                }
            };
            let _ = AppendMenuW(menu, MF_STRING, 1, w!("打开主界面"));
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            let _ = AppendMenuW(menu, check(form == FlyForm::Card), 10, w!("完整卡片"));
            let _ = AppendMenuW(menu, check(form == FlyForm::Compact), 11, w!("迷你胶囊"));
            let _ = AppendMenuW(menu, check(form == FlyForm::Bubble), 12, w!("悬浮球"));
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            let _ = AppendMenuW(menu, check(pinned), 20, w!("置顶"));
            let _ = AppendMenuW(menu, MF_STRING, 21, w!("设置"));
            let _ = AppendMenuW(menu, MF_STRING, 22, w!("隐藏"));
            let _ = AppendMenuW(menu, MF_STRING, 23, w!("退出"));
            let cmd = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_RIGHTBUTTON,
                screen_x,
                screen_y,
                None,
                hwnd,
                None,
            )
            .0;
            let _ = DestroyMenu(menu);
            let _ = PostMessageW(Some(hwnd), 0, WPARAM(0), LPARAM(0));
            self.inner.borrow_mut().menu_open = false;
            match cmd {
                1 => {
                    self.hide_internal();
                    (self.actions.on_open_main)();
                }
                10 => self.switch_form(FlyForm::Card),
                11 => self.switch_form(FlyForm::Compact),
                12 => self.switch_form(FlyForm::Bubble),
                20 => {
                    let _ = (self.actions.on_toggle_pin)();
                }
                21 => {
                    self.hide_internal();
                    (self.actions.on_open_settings)();
                }
                22 => self.hide_internal(),
                23 => {
                    self.hide_internal();
                    (self.actions.on_exit)();
                }
                _ => {
                    let need_hide = {
                        let s = self.inner.borrow();
                        !s.pinned && s.visible
                    };
                    if need_hide {
                        self.hide_internal();
                    }
                }
            }
        }
    }

    fn on_message(
        &self,
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> Option<LRESULT> {
        match msg {
            WM_NCDESTROY => {
                unsafe {
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                }
                self.hwnd.set(0);
                None
            }
            WM_CAPTURECHANGED => {
                let changed = {
                    let mut s = self.inner.borrow_mut();
                    let had = s.drag.is_some() || s.pressed.is_some();
                    s.drag = None;
                    s.pressed = None;
                    had
                };
                if changed {
                    self.repaint();
                }
                Some(LRESULT(0))
            }
            WM_ACTIVATE => {
                let state = (wparam.0 & 0xFFFF) as u32;
                if state == WA_INACTIVE {
                    let should_hide = {
                        let s = self.inner.borrow();
                        !s.pinned && s.drag.is_none() && !s.menu_open
                    };
                    if should_hide {
                        self.hide_internal();
                    }
                }
                Some(LRESULT(0))
            }
            WM_MOUSEACTIVATE => {
                if self.inner.borrow().pinned {
                    Some(LRESULT(MA_NOACTIVATE as isize))
                } else {
                    None
                }
            }
            WM_KEYDOWN => {
                if (wparam.0 as u32) == VK_ESCAPE.0 as u32 && !self.inner.borrow().pinned {
                    self.hide_internal();
                    return Some(LRESULT(0));
                }
                None
            }
            WM_ERASEBKGND => Some(LRESULT(1)),
            WM_SETCURSOR => {
                let mut pt = POINT::default();
                if unsafe { GetCursorPos(&mut pt) }.is_ok() {
                    unsafe {
                        let _ = ScreenToClient(hwnd, &mut pt);
                    }
                    let id = self.cursor_for_pos(pt.x, pt.y);
                    if let Ok(cursor) = unsafe { LoadCursorW(None, id) } {
                        unsafe {
                            SetCursor(Some(cursor));
                        }
                        return Some(LRESULT(1));
                    }
                }
                None
            }
            WM_MOUSEMOVE => {
                let dragging = self.inner.borrow().drag.is_some();
                if dragging {
                    self.handle_drag_move(hwnd);
                    return Some(LRESULT(0));
                }
                let (cx, cy) = client_xy(lparam);
                let need_track = {
                    let mut s = self.inner.borrow_mut();
                    if !s.tracking_leave {
                        s.tracking_leave = true;
                        true
                    } else {
                        false
                    }
                };
                if need_track {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    unsafe {
                        let _ = TrackMouseEvent(&mut tme);
                    }
                }
                self.update_hover_from_client(cx, cy);
                Some(LRESULT(0))
            }
            WM_MOUSELEAVE => {
                let changed = {
                    let mut s = self.inner.borrow_mut();
                    s.tracking_leave = false;
                    let old = s.hover;
                    s.hover = None;
                    old.is_some()
                };
                if changed {
                    self.repaint();
                }
                Some(LRESULT(0))
            }
            WM_LBUTTONDOWN => {
                let (cx, cy) = client_xy(lparam);
                let form = self.inner.borrow().form;
                let edge = self.edge_at(cx, cy);
                let (w, h) = self.window_size();
                let kind = if edge.any() {
                    DragKind::Resize
                } else {
                    match form {
                        FlyForm::Card => match card_button_at(w, h, cx, cy) {
                            Some(b) => DragKind::Button(b),
                            None => DragKind::Move,
                        },
                        _ => DragKind::Move,
                    }
                };
                let mut cur = POINT::default();
                unsafe {
                    let _ = GetCursorPos(&mut cur);
                }
                let start_rect = unsafe { get_rect(hwnd) };
                let mut repaint_needed = false;
                {
                    let mut s = self.inner.borrow_mut();
                    s.drag = Some(DragState {
                        kind,
                        start_cursor: cur,
                        start_rect,
                        moved: false,
                        edge,
                    });
                    match kind {
                        DragKind::Button(b) => {
                            s.pressed = Some(b);
                            s.hover = Some(b);
                            repaint_needed = true;
                        }
                        _ => {
                            s.pressed = None;
                        }
                    }
                }
                unsafe {
                    SetCapture(hwnd);
                }
                if repaint_needed {
                    self.repaint();
                }
                Some(LRESULT(0))
            }
            WM_LBUTTONUP => {
                self.finish_mouse_up(hwnd, lparam);
                Some(LRESULT(0))
            }
            WM_RBUTTONUP => {
                let mut pt = POINT::default();
                unsafe {
                    let _ = GetCursorPos(&mut pt);
                }
                self.show_menu(pt.x, pt.y);
                Some(LRESULT(0))
            }
            WM_DPICHANGED => {
                let new_dpi = ((wparam.0 >> 16) & 0xFFFF) as f32;
                let scale = (new_dpi / 96.0).max(1.0);
                let (form, cw, ch) = {
                    let s = self.inner.borrow();
                    (s.form, s.card_w_dip, s.card_h_dip)
                };
                let (w, h) = form_px_size(form, cw, ch, scale);
                let (mut x, mut y) = {
                    let r = unsafe { get_rect(hwnd) };
                    (r.left, r.top)
                };
                if lparam.0 != 0 {
                    let suggested = unsafe { &*(lparam.0 as *const RECT) };
                    x = suggested.left;
                    y = suggested.top;
                }
                let work = work_rect_at(POINT {
                    x: x + w / 2,
                    y: y + h / 2,
                });
                let dock = self.inner.borrow().dock;
                if !(form == FlyForm::Bubble && dock != DockEdge::None) {
                    let (cx, cy) = clamp_origin(x, y, w, h, work, 0);
                    x = cx;
                    y = cy;
                }
                {
                    let mut s = self.inner.borrow_mut();
                    s.pos = Some((x, y));
                    save_pos((x, y));
                }
                unsafe {
                    let _ = SetWindowPos(hwnd, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
                }
                self.repaint();
                Some(LRESULT(0))
            }
            _ => None,
        }
    }
}

unsafe extern "system" fn wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCCREATE {
        let cs = &*(lparam.0 as *const CREATESTRUCTW);
        if !cs.lpCreateParams.is_null() {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
        }
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const TrayFlyout;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let fly = &*ptr;
    if let Some(result) = fly.on_message(hwnd, msg, wparam, lparam) {
        return result;
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

impl Drop for TrayFlyout {
    fn drop(&mut self) {
        let h = self.hwnd();
        if !h.0.is_null() {
            unsafe {
                SetWindowLongPtrW(h, GWLP_USERDATA, 0);
                let _ = DestroyWindow(h);
            }
            self.hwnd.set(0);
        }
    }
}

fn compute_anchor(hwnd: HWND, w: i32, h: i32) -> (i32, i32) {
    let mut pt = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut pt);
    }
    let work = work_rect_at(pt);
    let scale = dpi_scale(hwnd);
    let margin = px(12.0, scale);
    let min_x = work.left + margin;
    let max_x = (work.right - w - margin).max(min_x);
    let x = (pt.x - w / 2).clamp(min_x, max_x);
    let y = if pt.y < work.top + (work.bottom - work.top) / 3 {
        work.top + margin
    } else {
        (work.bottom - h - margin).max(work.top + margin)
    };
    (x, y)
}
