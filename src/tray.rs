use std::ffi::c_void;
use std::sync::Mutex;

use windows::Win32::Foundation::{GetLastError, HWND, LPARAM, LRESULT, WAIT_EVENT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleFileNameW;
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, GetCurrentProcess, OpenEventW, SetEvent, WaitForSingleObject,
    INFINITE, MUTEX_ALL_ACCESS,
};
use windows::Win32::UI::HiDpi::{
    GetProcessDpiAwareness, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT,
};
use windows::Win32::UI::Shell::{
    DefSubclassProc, ExtractIconExW, RemoveWindowSubclass, SetWindowSubclass, Shell_NotifyIconW,
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyIcon, GetWindowLongPtrW, IsIconic, IsWindowVisible, SetForegroundWindow, SetWindowPos,
    ShowWindow, GWL_EXSTYLE, HWND_NOTOPMOST, HWND_TOPMOST, MINMAXINFO, SIZE_MINIMIZED,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_RESTORE, SW_SHOW, WM_APP, WM_CONTEXTMENU,
    WM_GETMINMAXINFO, WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_RBUTTONUP, WM_SHOWWINDOW, WM_SIZE,
    WS_EX_TOPMOST,
};
use windows_core::{PCWSTR, Result};

const TRAY_MESSAGE: u32 = WM_APP + 0x41;
const TRAY_ID: u32 = 1;
const WM_POWERBROADCAST: u32 = 0x0218;
const PBT_APMPOWERSTATUSCHANGE: usize = 0x000A;

pub struct TrayCallbacks {
    /// Left click: open (or close) the floating flyout.
    pub on_toggle_flyout: Box<dyn Fn() + Send>,
    /// Double click: show the main window.
    pub on_show_main: Box<dyn Fn() + Send>,
    /// Right click: pop up the tray context menu (main window / flyout forms / exit).
    pub on_tray_menu: Box<dyn Fn() + Send>,
    pub on_visibility_changed: Box<dyn Fn(bool) + Send>,
    /// Fired immediately on Windows AC/PD plug-in or unplug (`WM_POWERBROADCAST`).
    pub on_power_change: Box<dyn Fn() + Send>,
}

struct TrayState {
    callbacks: TrayCallbacks,
}

struct TrayTipCache {
    data: Option<NOTIFYICONDATAW>,
    last_tip: String,
}

struct SendCell<T>(T);
unsafe impl<T> Send for SendCell<T> {}
unsafe impl<T> Sync for SendCell<T> {}

static TRAY_STATE: Mutex<SendCell<Option<TrayState>>> = Mutex::new(SendCell(None));
static TRAY_DATA: Mutex<SendCell<TrayTipCache>> = Mutex::new(SendCell(TrayTipCache {
    data: None,
    last_tip: String::new(),
}));

fn tray_state() -> std::sync::MutexGuard<'static, SendCell<Option<TrayState>>> {
    TRAY_STATE.lock().unwrap()
}

pub struct SingleInstance {
    _mutex: windows::Win32::Foundation::HANDLE,
    pub show_event: windows::Win32::Foundation::HANDLE,
}

unsafe impl Send for SingleInstance {}
unsafe impl Sync for SingleInstance {}

impl SingleInstance {
    pub fn acquire() -> Option<Self> {
        unsafe {
            let name = windows_core::w!("Local\\PowerLens.Rust.SingleInstance.v1");
            let mutex = CreateMutexW(None, false, name).ok()?;
            if GetLastError() == windows::Win32::Foundation::ERROR_ALREADY_EXISTS {
                let event_name = windows_core::w!("Local\\PowerLens.Rust.ShowWindow.v1");
                if let Ok(event) = OpenEventW(MUTEX_ALL_ACCESS, false, event_name) {
                    let _ = SetEvent(event);
                }
                return None;
            }
            let event_name = windows_core::w!("Local\\PowerLens.Rust.ShowWindow.v1");
            let show_event = CreateEventW(None, false, false, event_name).ok()?;
            Some(Self { _mutex: mutex, show_event })
        }
    }

    /// Sleeps with zero CPU wakeups until another PowerLens launch signals the event.
    pub fn wait_for_show(&self) -> bool {
        unsafe { WaitForSingleObject(self.show_event, INFINITE) == WAIT_EVENT(0) }
    }
}

pub struct TrayIcon {
    hwnd: HWND,
    data: NOTIFYICONDATAW,
    icon: windows::Win32::UI::WindowsAndMessaging::HICON,
    added: bool,
}

impl TrayIcon {
    pub fn new(hwnd: HWND, callbacks: TrayCallbacks) -> Result<Self> {
        tray_state().0 = Some(TrayState { callbacks });
        unsafe {
            SetWindowSubclass(hwnd, Some(subclass_proc), 1, 0).ok()?;
        }

        let mut large = Default::default();
        let mut small = Default::default();
        unsafe {
            let mut path = [0u16; 32768];
            let len = GetModuleFileNameW(None, &mut path) as usize;
            if len > 0 {
                let _ = ExtractIconExW(PCWSTR::from_raw(path.as_ptr()), 0, Some(&mut large), Some(&mut small), 1);
            }
        }
        let icon = if small.0.is_null() { large } else { small };
        if !large.0.is_null() && large != icon {
            unsafe { let _ = DestroyIcon(large); }
        }

        let mut data = NOTIFYICONDATAW::default();
        data.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        data.hWnd = hwnd;
        data.uID = TRAY_ID;
        data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        data.uCallbackMessage = TRAY_MESSAGE;
        data.hIcon = icon;
        let initial_tip = "Power Lens · 正在读取功耗";
        set_tooltip_raw(&mut data, initial_tip);
        let added = unsafe { Shell_NotifyIconW(NIM_ADD, &data).as_bool() };
        if added {
            let mut cache = TRAY_DATA.lock().unwrap();
            cache.0.data = Some(data);
            cache.0.last_tip = initial_tip.to_string();
        }
        Ok(Self { hwnd, data, icon, added })
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        if self.added {
            unsafe { let _ = Shell_NotifyIconW(NIM_DELETE, &self.data); }
            let mut cache = TRAY_DATA.lock().unwrap();
            cache.0.data = None;
            cache.0.last_tip.clear();
        }
        unsafe {
            let _ = RemoveWindowSubclass(self.hwnd, Some(subclass_proc), 1);
            if !self.icon.0.is_null() {
                let _ = DestroyIcon(self.icon);
            }
        }
        tray_state().0 = None;
    }
}

pub fn remove_tray_icon() {
    let mut cache = TRAY_DATA.lock().unwrap();
    if let Some(data) = cache.0.data.take() {
        unsafe { let _ = Shell_NotifyIconW(NIM_DELETE, &data); }
    }
}

fn set_tooltip_raw(data: &mut NOTIFYICONDATAW, text: &str) {
    for slot in data.szTip.iter_mut() {
        *slot = 0;
    }
    let mut idx = 0;
    for ch in text.chars().take(127) {
        let mut buf = [0u16; 2];
        for unit in ch.encode_utf16(&mut buf) {
            if idx < 127 {
                data.szTip[idx] = *unit;
                idx += 1;
            }
        }
    }
}

pub fn set_tray_tooltip(text: &str) {
    let mut guard = TRAY_DATA.lock().unwrap();
    if guard.0.last_tip == text {
        return;
    }
    if let Some(data) = guard.0.data.as_mut() {
        set_tooltip_raw(data, text);
        data.uFlags = NIF_TIP;
        unsafe { let _ = Shell_NotifyIconW(NIM_MODIFY, data); }
        guard.0.last_tip.clear();
        guard.0.last_tip.push_str(text);
    }
}

unsafe extern "system" fn subclass_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    if msg == TRAY_MESSAGE {
        let mouse = (lparam.0 as u32) & 0xFFFF;
        if mouse == WM_LBUTTONDBLCLK {
            if let Some(state) = tray_state().0.as_ref() {
                (state.callbacks.on_show_main)();
            }
        } else if mouse == WM_LBUTTONUP {
            // Left click: open (or close) the floating flyout.
            if let Some(state) = tray_state().0.as_ref() {
                (state.callbacks.on_toggle_flyout)();
            }
        } else if mouse == WM_RBUTTONUP || mouse == WM_CONTEXTMENU {
            // Right click: popup menu (show main window / flyout forms / exit).
            if let Some(state) = tray_state().0.as_ref() {
                (state.callbacks.on_tray_menu)();
            }
        }
        return LRESULT(0);
    }
    if msg == WM_POWERBROADCAST && wparam.0 == PBT_APMPOWERSTATUSCHANGE {
        if let Some(state) = tray_state().0.as_ref() {
            (state.callbacks.on_power_change)();
        }
    } else if msg == WM_SIZE {
        let minimized = wparam.0 as u32 == SIZE_MINIMIZED;
        let visible = !minimized && IsWindowVisible(hwnd).as_bool();
        if let Some(state) = tray_state().0.as_ref() {
            (state.callbacks.on_visibility_changed)(visible);
        }
    } else if msg == WM_SHOWWINDOW {
        let shown = wparam.0 != 0 && !IsIconic(hwnd).as_bool();
        if let Some(state) = tray_state().0.as_ref() {
            (state.callbacks.on_visibility_changed)(shown);
        }
    } else if msg == WM_GETMINMAXINFO && lparam.0 != 0 {
        let result = DefSubclassProc(hwnd, msg, wparam, lparam);
        let info = &mut *(lparam.0 as *mut MINMAXINFO);
        let dpi = windows::Win32::UI::HiDpi::GetDpiForWindow(hwnd).max(96) as i32;
        info.ptMinTrackSize.x = (860 * dpi / 96).min(info.ptMaxSize.x.max(1));
        info.ptMinTrackSize.y = (540 * dpi / 96).min(info.ptMaxSize.y.max(1));
        return result;
    }
    DefSubclassProc(hwnd, msg, wparam, lparam)
}

pub fn set_topmost(hwnd: HWND, value: bool) -> Result<()> {
    unsafe {
        SetWindowPos(
            hwnd,
            if value { Some(HWND_TOPMOST) } else { Some(HWND_NOTOPMOST) },
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        )?;
    }
    Ok(())
}

pub fn is_topmost(hwnd: HWND) -> bool {
    unsafe { ((GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32) & WS_EX_TOPMOST.0) != 0 }
}

pub fn show_and_restore(hwnd: HWND) {
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = ShowWindow(hwnd, SW_RESTORE);
        let _ = SetForegroundWindow(hwnd);
    }
}

pub fn is_visible(hwnd: HWND) -> bool {
    unsafe { !IsIconic(hwnd).as_bool() && IsWindowVisible(hwnd).as_bool() }
}

pub fn ensure_dpi_awareness() {
    unsafe {
        // DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2 = -4
        let context = DPI_AWARENESS_CONTEXT(-4isize as *mut c_void);
        let _ = SetProcessDpiAwarenessContext(context);
    }
}

pub fn process_dpi_awareness() -> i32 {
    unsafe { GetProcessDpiAwareness(Some(GetCurrentProcess())).map(|v| v.0).unwrap_or(0) }
}
