//! Native ACPI battery IOCTL reader (BATTERY0 interface).
//! Provides EC design/full capacity, cycle count, and native status rate.

use windows::Win32::Foundation::HANDLE;
use windows_core::GUID;

use crate::winio::{close, debug_log, enumerate_interfaces, ioctl, open_interface};

const GUID_DEVINTERFACE_BATTERY: GUID = GUID::from_values(
    0x72631E54, 0x78A4, 0x11D0, [0xBC, 0xF7, 0x00, 0xAA, 0x00, 0xB7, 0xB3, 0x2A],
);

const IOCTL_BATTERY_QUERY_TAG: u32 = 0x0029_4040;
const IOCTL_BATTERY_QUERY_INFORMATION: u32 = 0x0029_4044;
const IOCTL_BATTERY_QUERY_STATUS: u32 = 0x0029_404C;

pub struct BatteryStatusRaw {
    pub rate_mw: i32,
    pub voltage_mv: u32,
    pub remaining_mwh: u32,
    pub power_online: bool,
    pub charging: bool,
    pub discharging: bool,
}

pub struct BatteryDevice {
    handle: HANDLE,
    tag: u32,
    pub design_mwh: u32,
    pub full_mwh: u32,
    pub cycle_count: u32,
}

impl BatteryDevice {
    pub fn connect() -> Option<Self> {
        let path = enumerate_interfaces(&GUID_DEVINTERFACE_BATTERY).into_iter().next()?;
        let handle = open_interface(&path)?;
        let mut tag_bytes = [0u8; 4];
        let wait = [0u8; 4];
        if unsafe { ioctl(handle, IOCTL_BATTERY_QUERY_TAG, Some(&wait), &mut tag_bytes) }.is_none() {
            close(handle);
            return None;
        }
        let tag = u32::from_le_bytes(tag_bytes);
        if tag == 0 {
            close(handle);
            return None;
        }
        let mut query = [0u8; 12];
        query[0..4].copy_from_slice(&tag.to_le_bytes());
        let mut info = [0u8; 36];
        if unsafe { ioctl(handle, IOCTL_BATTERY_QUERY_INFORMATION, Some(&query), &mut info) }.is_none() {
            close(handle);
            return None;
        }
        let design_mwh = u32::from_le_bytes(info[12..16].try_into().unwrap());
        let full_mwh = u32::from_le_bytes(info[16..20].try_into().unwrap());
        let cycle_count = u32::from_le_bytes(info[32..36].try_into().unwrap());
        debug_log(&format!("Battery IOCTL: tag={tag} design={design_mwh} full={full_mwh} cycles={cycle_count}"));
        Some(Self { handle, tag, design_mwh, full_mwh, cycle_count })
    }

    pub fn status(&self) -> Option<BatteryStatusRaw> {
        let mut tag = [0u8; 4];
        tag.copy_from_slice(&self.tag.to_le_bytes());
        let mut buffer = [0u8; 28];
        unsafe { ioctl(self.handle, IOCTL_BATTERY_QUERY_STATUS, Some(&tag), &mut buffer) }?;
        let power_state = u32::from_le_bytes(buffer[0..4].try_into().unwrap());
        let capacity = u32::from_le_bytes(buffer[4..8].try_into().unwrap());
        let voltage = u32::from_le_bytes(buffer[8..12].try_into().unwrap());
        let rate = i32::from_le_bytes(buffer[12..16].try_into().unwrap());
        // BATTERY_CHARGING (0x00000004) / BATTERY_DISCHARGING (0x00000008) / BATTERY_CRITICAL (0x00000002)
        let power_online = (power_state & 0x0000_0001) != 0; // BATTERY_AC_ONLINE
        let charging = (power_state & 0x0000_0004) != 0;
        let discharging = (power_state & 0x0000_0008) != 0;
        Some(BatteryStatusRaw {
            rate_mw: rate,
            voltage_mv: voltage,
            remaining_mwh: capacity,
            power_online,
            charging,
            discharging,
        })
    }
}

impl Drop for BatteryDevice {
    fn drop(&mut self) {
        close(self.handle);
    }
}
