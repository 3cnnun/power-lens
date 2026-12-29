use std::ffi::c_void;
use std::sync::Mutex;

use windows::Win32::Foundation::{GetLastError, HWND, LPARAM, LRESULT, POINT, WAIT_EVENT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleFileNameW;
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, GetCurrentProcess, OpenEventW, SetEvent, WaitForSingleObject,
    MUTEX_ALL_ACCESS,
};
use windows::Win32::UI::Shell::{
    DefSubclassProc, ExtractIconExW, RemoveWindowSubclass, SetWindowSubclass, Shell_NotifyIconW,
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyIcon, DestroyMenu, GetCursorPos, GetWindowLongPtrW,
    PostMessageW, SetForegroundWindow, SetWindowPos, ShowWindow, TrackPopupMenu, GWL_EXSTYLE,
    HWND_NOTOPMOST, HWND_TOPMOST, MENU_ITEM_FLAGS, MF_CHECKED, MF_SEPARATOR, MF_STRING, SW_SHOW,
    SW_RESTORE,
    SC_MINIMIZE, SW_HIDE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, TPM_BOTTOMALIGN,
    TPM_RETURNCMD, TPM_RIGHTBUTTON, WM_APP, WM_CONTEXTMENU, WM_LBUTTONDBLCLK, WM_NULL,
    WM_RBUTTONUP, WM_SYSCOMMAND, WS_EX_TOPMOST,
};
use windows::Win32::UI::HiDpi::{
    GetProcessDpiAwareness, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT,
};
use windows_core::{Result, PCWSTR};

const TRAY_MESSAGE: u32 = WM_APP + 0x41;
const TRAY_ID: u32 = 1;
const CMD_SHOW: u32 = 100;
const CMD_TOPMOST: u32 = 101;
const CMD_SOURCE: u32 = 102;
const CMD_EXIT: u32 = 103;

pub struct TrayCallbacks {
    pub on_show: Box<dyn Fn() + Send>,
    pub on_toggle_topmost: Box<dyn Fn() + Send>,
    pub on_cycle_source: Box<dyn Fn() + Send>,
    pub on_exit: Box<dyn Fn() + Send>,
}

struct TrayState {
    callbacks: TrayCallbacks,
    topmost: bool,
    source_label: String,
}

struct SendCell<T>(T);
unsafe impl<T> Send for SendCell<T> {}
unsafe impl<T> Sync for SendCell<T> {}

static TRAY_STATE: Mutex<SendCell<Option<TrayState>>> = Mutex::new(SendCell(None));
static TRAY_DATA: Mutex<SendCell<Option<NOTIFYICONDATAW>>> = Mutex::new(SendCell(None));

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

    pub fn wait_for_show(&self) -> bool {
        unsafe { WaitForSingleObject(self.show_event, 350) == WAIT_EVENT(0) }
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
        tray_state().0 = Some(TrayState { callbacks, topmost: false, source_label: "供电来源：自动（外接电源）".into() });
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
        set_tooltip_raw(&mut data, "Power Lens · 正在读取功耗");
        let added = unsafe { Shell_NotifyIconW(NIM_ADD, &data).as_bool() };
        if added {
            TRAY_DATA.lock().unwrap().0 = Some(data);
        }
        Ok(Self { hwnd, data, icon, added })
    }

    pub fn set_topmost(&self, value: bool) {
        if let Some(state) = tray_state().0.as_mut() {
            state.topmost = value;
        }
    }

    pub fn set_source_label(&self, label: String) {
        if let Some(state) = tray_state().0.as_mut() {
            state.source_label = label;
        }
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        if self.added {
            unsafe { let _ = Shell_NotifyIconW(NIM_DELETE, &self.data); }
            TRAY_DATA.lock().unwrap().0 = None;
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
    if let Some(data) = guard.0.as_mut() {
        set_tooltip_raw(data, text);
        data.uFlags = NIF_TIP;
        unsafe { let _ = Shell_NotifyIconW(NIM_MODIFY, data); }
    }
}

pub fn set_tray_source_label(label: &str) {
    if let Some(state) = tray_state().0.as_mut() {
        state.source_label = label.to_string();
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
                (state.callbacks.on_show)();
            }
        } else if mouse == WM_RBUTTONUP || mouse == WM_CONTEXTMENU {
            show_menu(hwnd);
        }
        return LRESULT(0);
    }
    if msg == WM_SYSCOMMAND && (wparam.0 & 0xFFF0) == SC_MINIMIZE as usize {
        let _ = ShowWindow(hwnd, SW_HIDE);
        return LRESULT(0);
    }
    DefSubclassProc(hwnd, msg, wparam, lparam)
}

fn show_menu(hwnd: HWND) {
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_err() { return; }
        let menu = menu.unwrap();
        let _ = AppendMenuW(menu, MF_STRING, CMD_SHOW as usize, windows_core::w!("显示主窗口"));
        let (checked, source_label) = tray_state().0.as_ref()
            .map(|s| (s.topmost, s.source_label.clone()))
            .unwrap_or((false, "供电来源：自动".into()));
        let flags = MF_STRING | if checked { MF_CHECKED } else { MENU_ITEM_FLAGS(0) };
        let _ = AppendMenuW(menu, flags, CMD_TOPMOST as usize, windows_core::w!("窗口置顶"));
        let source_wide: Vec<u16> = source_label.encode_utf16().chain(std::iter::once(0)).collect();
        let _ = AppendMenuW(menu, MF_STRING, CMD_SOURCE as usize, PCWSTR::from_raw(source_wide.as_ptr()));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING, CMD_EXIT as usize, windows_core::w!("退出 Power Lens"));

        let mut point = POINT::default();
        let _ = GetCursorPos(&mut point);
        let _ = SetForegroundWindow(hwnd);
        let command = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN,
            point.x,
            point.y,
            Some(0),
            hwnd,
            None,
        );
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);

        let state = tray_state();
        if let Some(state) = state.0.as_ref() {
            match command.0 as u32 {
                CMD_SHOW => (state.callbacks.on_show)(),
                CMD_TOPMOST => (state.callbacks.on_toggle_topmost)(),
                CMD_SOURCE => (state.callbacks.on_cycle_source)(),
                CMD_EXIT => (state.callbacks.on_exit)(),
                _ => {}
            }
        }
    }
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
    unsafe { windows::Win32::UI::WindowsAndMessaging::IsWindowVisible(hwnd).as_bool() }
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
