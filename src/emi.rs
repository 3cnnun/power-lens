//! Native Windows Energy Meter Interface (EMI) reader.
//!
//! Enumerates `GUID_DEVICE_ENERGY_METER` device interfaces and reads
//! `EMI_METADATA_V2` / `EMI_CHANNEL_MEASUREMENT_DATA` directly via IOCTL.
//! `AbsoluteEnergy` is in picowatt-hours and `AbsoluteTime` in 100 ns units,
//! so power in watts is `0.036 * dE / dT` (verified against the WMI provider).

use std::collections::HashMap;

use windows::Win32::Foundation::HANDLE;
use windows_core::GUID;

use crate::winio::{close, debug_log, enumerate_interfaces, ioctl, open_interface};

const GUID_DEVICE_ENERGY_METER: GUID = GUID::from_values(
    0x45BD8344, 0x7ED6, 0x49CF, [0xA4, 0x40, 0xC2, 0x76, 0xC9, 0x33, 0xB0, 0x53],
);

const IOCTL_EMI_GET_VERSION: u32 = 0x0022_4000;
const IOCTL_EMI_GET_METADATA_SIZE: u32 = 0x0022_4004;
const IOCTL_EMI_GET_METADATA: u32 = 0x0022_4008;
const IOCTL_EMI_GET_MEASUREMENT: u32 = 0x0022_400C;

struct EmiDevice {
    handle: HANDLE,
    channels: Vec<String>,
    previous: Vec<Option<(u64, u64)>>,
}

pub struct EmiSource {
    devices: Vec<EmiDevice>,
}

impl EmiSource {
    pub fn connect() -> Self {
        let mut devices = Vec::new();
        for path in enumerate_interfaces(&GUID_DEVICE_ENERGY_METER) {
            let Some(handle) = open_interface(&path) else { continue };
            let mut version = [0u8; 2];
            if unsafe { ioctl(handle, IOCTL_EMI_GET_VERSION, None, &mut version) }.is_none()
                || u16::from_le_bytes(version) < 2
            { close(handle); continue; }
            let mut meta_size = [0u8; 4];
            if unsafe { ioctl(handle, IOCTL_EMI_GET_METADATA_SIZE, None, &mut meta_size) }.is_none() {
                close(handle); continue;
            }
            let size = u32::from_le_bytes(meta_size) as usize;
            if size < 68 || size > 65536 { close(handle); continue; }
            let mut meta = vec![0u8; size];
            if unsafe { ioctl(handle, IOCTL_EMI_GET_METADATA, None, &mut meta) }.is_none() {
                close(handle); continue;
            }
            if let Some((_, _, channels)) = parse_metadata_v2(&meta) {
                if !channels.is_empty() {
                    let count = channels.len();
                    devices.push(EmiDevice { handle, channels, previous: vec![None; count] });
                    continue;
                }
            }
            close(handle);
        }
        if !devices.is_empty() {
            debug_log(&format!(
                "EMI V2 connected: {} devices, channels={:?}",
                devices.len(),
                devices.iter().flat_map(|d| d.channels.iter().cloned()).collect::<Vec<_>>()
            ));
        }
        Self { devices }
    }

    pub fn is_available(&self) -> bool {
        !self.devices.is_empty()
    }

    /// Returns instantaneous watts by EMI channel name; empty when no new samples are available.
    pub fn sample(&mut self) -> HashMap<String, f64> {
        let mut out = HashMap::new();
        for device in &mut self.devices {
            let mut buffer = vec![0u8; device.channels.len() * 16];
            if unsafe { ioctl(device.handle, IOCTL_EMI_GET_MEASUREMENT, None, &mut buffer) }.is_none() {
                continue;
            }
            for (i, name) in device.channels.iter().enumerate() {
                let energy = u64::from_le_bytes(buffer[i * 16..i * 16 + 8].try_into().unwrap());
                let time = u64::from_le_bytes(buffer[i * 16 + 8..i * 16 + 16].try_into().unwrap());
                if time == 0 {
                    continue;
                }
                if let Some((old_energy, old_time)) = device.previous[i] {
                    let dt = time.wrapping_sub(old_time);
                    if dt > 0 && dt < 2_000_000_000 {
                        let de = energy.wrapping_sub(old_energy);
                        // A zero energy delta means the counter has not ticked yet,
                        // not that power is zero. Keep the previous reading.
                        if de > 0 {
                            // pWh / 100ns -> watts: 0.036 * dE / dT.
                            let watts = 0.036 * de as f64 / dt as f64;
                            if watts.is_finite() && watts >= 0.0 && watts < 600.0 {
                                out.insert(name.clone(), watts);
                            }
                        }
                    }
                }
                device.previous[i] = Some((energy, time));
            }
        }
        out
    }
}

impl Drop for EmiSource {
    fn drop(&mut self) {
        for device in &self.devices {
            close(device.handle);
        }
    }
}

fn read_utf16(bytes: &[u8], len_bytes: usize) -> String {
    String::from_utf16_lossy(&let_units(bytes, len_bytes / 2))
        .trim_end_matches('\0').to_string()
}

fn let_units(bytes: &[u8], count: usize) -> Vec<u16> {
    let mut v = Vec::with_capacity(count);
    for i in 0..count {
        if 2 * i + 1 < bytes.len() {
            v.push(u16::from_le_bytes([bytes[2 * i], bytes[2 * i + 1]]));
        }
    }
    v
}

fn parse_metadata_v2(meta: &[u8]) -> Option<(String, String, Vec<String>)> {
    let oem = read_utf16(meta, 32);
    let model = read_utf16(&meta[32..], 32);
    let count = u16::from_le_bytes([meta[66], meta[67]]) as usize;
    let mut offset = 68usize;
    let mut channels = Vec::new();
    for _ in 0..count {
        if offset + 6 > meta.len() { break; }
        let name_size = u16::from_le_bytes([meta[offset + 4], meta[offset + 5]]) as usize;
        offset += 6;
        if offset + name_size > meta.len() { break; }
        channels.push(read_utf16(&meta[offset..], name_size));
        offset += name_size;
    }
    if channels.is_empty() { None } else { Some((oem, model, channels)) }
}
