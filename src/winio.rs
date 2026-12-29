use std::ffi::c_void;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;

use windows::Win32::Devices::DeviceAndDriverInstallation::{
    SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW,
    SetupDiGetDeviceInterfaceDetailW, SP_DEVICE_INTERFACE_DATA,
    SP_DEVICE_INTERFACE_DETAIL_DATA_W, DIGCF_DEVICEINTERFACE, DIGCF_PRESENT,
};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_GENERIC_READ, FILE_SHARE_READ, FILE_SHARE_WRITE,
    OPEN_EXISTING,
};
use windows::Win32::System::IO::DeviceIoControl;
use windows_core::{GUID, PCWSTR};

pub fn enumerate_interfaces(class: &GUID) -> Vec<Vec<u16>> {
    let mut result = Vec::new();
    unsafe {
        let hdev = match SetupDiGetClassDevsW(
            Some(class as *const GUID), None, None, DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
        ) {
            Ok(h) if (h.0 as isize) != -1 => h,
            _ => return result,
        };
        let mut index = 0u32;
        loop {
            let mut iface = SP_DEVICE_INTERFACE_DATA::default();
            iface.cbSize = std::mem::size_of::<SP_DEVICE_INTERFACE_DATA>() as u32;
            if SetupDiEnumDeviceInterfaces(hdev, None, class as *const GUID, index, &mut iface).is_err() {
                break;
            }
            index += 1;
            let mut needed = 0u32;
            let _ = SetupDiGetDeviceInterfaceDetailW(hdev, &iface, None, 0, Some(&mut needed), None);
            if needed == 0 { continue; }
            let mut buffer = vec![0u8; needed as usize];
            let detail = buffer.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
            (*detail).cbSize = std::mem::size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
            if SetupDiGetDeviceInterfaceDetailW(hdev, &iface, Some(detail), needed, Some(&mut needed), None).is_err() {
                continue;
            }
            let count = (needed as usize).saturating_sub(4).min(buffer.len().saturating_sub(4)) / 2;
            let mut path = Vec::with_capacity(count + 1);
            for i in 0..count {
                let unit = u16::from_le_bytes([buffer[4 + i * 2], buffer[5 + i * 2]]);
                if unit == 0 { break; }
                path.push(unit);
            }
            if !path.is_empty() {
                path.push(0);
                result.push(path);
            }
        }
        let _ = SetupDiDestroyDeviceInfoList(hdev);
    }
    result
}

pub fn open_interface(path: &[u16]) -> Option<HANDLE> {
    unsafe {
        CreateFileW(
            PCWSTR::from_raw(path.as_ptr()),
            FILE_GENERIC_READ.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            None,
        ).ok()
    }
}

pub unsafe fn ioctl(handle: HANDLE, code: u32, input: Option<&[u8]>, output: &mut [u8]) -> Option<usize> {
    let mut returned = 0u32;
    DeviceIoControl(
        handle,
        code,
        input.and_then(|b| if b.is_empty() { None } else { Some(b.as_ptr() as *const c_void) }),
        input.map(|b| b.len() as u32).unwrap_or(0),
        Some(output.as_mut_ptr() as *mut c_void),
        output.len() as u32,
        Some(&mut returned),
        None,
    ).ok().map(|_| returned as usize)
}

pub fn close(handle: HANDLE) {
    unsafe { let _ = CloseHandle(handle); }
}

pub fn debug_log(message: &str) {
    if std::env::var_os("POWERLENS_LOG").is_none() {
        return;
    }
    let target = if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        PathBuf::from(local).join("PowerLens").join("powerlens.log")
    } else {
        std::env::temp_dir().join("powerlens.log")
    };
    if let Some(parent) = target.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(target) {
        let _ = writeln!(file, "[{}] {message}", chrono_time());
    }
}

fn chrono_time() -> String {
    use windows::Win32::System::SystemInformation::GetLocalTime;
    unsafe {
        let t = GetLocalTime();
        format!("{:02}:{:02}:{:02}", t.wHour, t.wMinute, t.wSecond)
    }
}
