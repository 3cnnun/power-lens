use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::VARIANT_BOOL;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoSetProxyBlanket, CLSCTX_INPROC_SERVER,
    COINIT_MULTITHREADED, EOAC_NONE, RPC_C_AUTHN_LEVEL, RPC_C_AUTHN_LEVEL_CALL,
    RPC_C_IMP_LEVEL, RPC_C_IMP_LEVEL_IMPERSONATE,
};
use windows::Win32::System::Variant::{VariantClear, VARIANT};
use windows::Win32::System::Wmi::{
    IEnumWbemClassObject, IWbemClassObject, IWbemLocator, IWbemServices, WBEM_FLAG_FORWARD_ONLY,
    WBEM_FLAG_RETURN_IMMEDIATELY, WBEM_INFINITE,
};
use windows_core::{BSTR, GUID};

use crate::battery_ioctl::BatteryDevice;
use crate::emi::EmiSource;
use crate::estimator::{PowerEstimate, PowerEstimator};
use crate::nvml::NvmlState;
use crate::source::{ChargerKind, ChargerSource};
use crate::winio::debug_log;

const CLSID_WBEM_LOCATOR: GUID = GUID::from_values(
    0x4590F811, 0x1D3A, 0x11D0, [0x89, 0x1F, 0x00, 0xAA, 0x00, 0x4B, 0x2E, 0x24],
);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowerMode {
    Unknown,
    Charging,
    PluggedIdle,
    Discharging,
    Hybrid,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PackagePlatform {
    AmdApu,
    Intel,
    Unknown,
}

impl PackagePlatform {
    pub fn label(self) -> &'static str {
        match self {
            PackagePlatform::AmdApu => "APU 封装",
            PackagePlatform::Intel => "CPU 封装",
            PackagePlatform::Unknown => "处理器封装",
        }
    }
}

#[derive(Clone, Debug)]
pub struct PowerSnapshot {
    pub timestamp: Instant,
    pub battery_available: bool,
    pub power_online: bool,
    pub charging: bool,
    pub discharging: bool,
    pub mode: PowerMode,
    pub charge_w: f64,
    pub discharge_w: f64,
    pub voltage_v: f64,
    pub battery_current_a: f64,
    pub battery_percent: f64,
    pub remaining_wh: f64,
    pub full_wh: f64,
    pub design_wh: f64,
    pub cycle_count: u32,
    pub health_percent: f64,
    pub battery_source: &'static str,
    pub chip_available: bool,
    pub chip_source: &'static str,
    pub platform: PackagePlatform,
    pub package_w: f64,
    pub cpu_w: f64,
    pub gpu_w: f64,
    pub npu_w: f64,
    pub reported_system_w: f64,
    pub brightness_percent: f64,
    pub dgpu_active: bool,
    pub dgpu_measured_w: f64,
    pub dgpu_util: u32,
    pub dgpu_energy_based: bool,
    pub charger: ChargerKind,
    pub estimate: PowerEstimate,
    pub samples: u32,
    pub error: String,
}

impl Default for PowerSnapshot {
    fn default() -> Self {
        Self {
            timestamp: Instant::now(),
            battery_available: false,
            power_online: false,
            charging: false,
            discharging: false,
            mode: PowerMode::Unknown,
            charge_w: 0.0,
            discharge_w: 0.0,
            voltage_v: 0.0,
            battery_current_a: 0.0,
            battery_percent: 0.0,
            remaining_wh: 0.0,
            full_wh: 0.0,
            design_wh: 0.0,
            cycle_count: 0,
            health_percent: 0.0,
            battery_source: "等待电池",
            chip_available: false,
            chip_source: "等待传感器",
            platform: PackagePlatform::Unknown,
            package_w: 0.0,
            cpu_w: 0.0,
            gpu_w: 0.0,
            npu_w: 0.0,
            reported_system_w: 0.0,
            brightness_percent: 56.0,
            dgpu_active: false,
            dgpu_measured_w: -1.0,
            dgpu_util: 0,
            dgpu_energy_based: false,
            charger: ChargerKind::Auto,
            estimate: PowerEstimate::default(),
            samples: 0,
            error: "正在连接电量计…".to_string(),
        }
    }
}

pub struct PowerSampler {
    latest: Arc<Mutex<PowerSnapshot>>,
}

impl PowerSampler {
    pub fn start() -> Self {
        let latest = Arc::new(Mutex::new(PowerSnapshot::default()));
        let shared = Arc::clone(&latest);
        thread::spawn(move || worker_loop(shared));
        Self { latest }
    }

    pub fn snapshot(&self) -> PowerSnapshot {
        self.latest.lock().unwrap().clone()
    }
}

fn variant_number(v: &VARIANT) -> Option<f64> {
    unsafe {
        let inner = &v.Anonymous.Anonymous;
        let value = &inner.Anonymous;
        match inner.vt.0 as u32 {
            8 => value.bstrVal.to_string().trim().parse::<f64>().ok(),
            2 => Some(value.iVal as f64),
            3 => Some(value.lVal as f64),
            4 => Some(value.fltVal as f64),
            5 => Some(value.dblVal),
            11 => Some(if value.boolVal == VARIANT_BOOL(0) { 0.0 } else { 1.0 }),
            17 => Some(value.bVal as f64),
            18 => Some(value.uiVal as f64),
            19 => Some(value.ulVal as f64),
            20 => Some(value.llVal as f64),
            21 => Some(value.llVal as f64),
            22 => Some(value.intVal as f64),
            23 => Some(value.uintVal as f64),
            _ => None,
        }
    }
}

fn connect_wmi(namespace: &str) -> windows_core::Result<IWbemServices> {
    unsafe {
        let locator: IWbemLocator = CoCreateInstance(&CLSID_WBEM_LOCATOR, None, CLSCTX_INPROC_SERVER)?;
        let empty = BSTR::new();
        let services = locator.ConnectServer(
            &BSTR::from(namespace), &empty, &empty, &empty, 0, &empty,
            None::<&windows::Win32::System::Wmi::IWbemContext>,
        )?;
        CoSetProxyBlanket(
            &services, 10, 0, None,
            RPC_C_AUTHN_LEVEL(RPC_C_AUTHN_LEVEL_CALL.0),
            RPC_C_IMP_LEVEL(RPC_C_IMP_LEVEL_IMPERSONATE.0),
            None, EOAC_NONE,
        )?;
        Ok(services)
    }
}

fn wmi_query(services: &IWbemServices, query: &str) -> windows_core::Result<Vec<HashMap<String, f64>>> {
    unsafe {
        let enumerator: IEnumWbemClassObject = services.ExecQuery(
            &BSTR::from("WQL"), &BSTR::from(query),
            WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY, None,
        )?;
        let mut rows = Vec::new();
        loop {
            let mut objects = [None; 1];
            let mut returned = 0u32;
            if enumerator.Next(WBEM_INFINITE, &mut objects, &mut returned).is_err() || returned == 0 {
                break;
            }
            if let Some(object) = &objects[0] {
                rows.push(read_object_clean(object));
            }
        }
        Ok(rows)
    }
}

fn read_object_clean(object: &IWbemClassObject) -> HashMap<String, f64> {
    let mut map = HashMap::new();
    for name in [
        "Active", "ChargeRate", "Charging", "DischargeRate", "Discharging", "PowerOnline",
        "RemainingCapacity", "Voltage", "FullChargedCapacity", "EstimatedChargeRemaining",
        "Energy", "Time", "CurrentBrightness",
    ] {
        unsafe {
            let mut variant = VARIANT::default();
            let bstr = BSTR::from(name);
            if object.Get(&bstr, 0, &mut variant, None, None).is_ok() {
                if let Some(value) = variant_number(&variant) {
                    map.insert(name.to_string(), value);
                }
                let _ = VariantClear(&mut variant);
            }
        }
    }
    map
}

fn read_name(object: &IWbemClassObject) -> Option<String> {
    unsafe {
        let mut variant = VARIANT::default();
        let bstr = BSTR::from("Name");
        if object.Get(&bstr, 0, &mut variant, None, None).is_err() {
            return None;
        }
        if variant.Anonymous.Anonymous.vt.0 as u32 == 8 {
            let text = variant.Anonymous.Anonymous.Anonymous.bstrVal.to_string();
            let _ = VariantClear(&mut variant);
            return Some(text);
        }
        None
    }
}

fn query_energy(services: &IWbemServices) -> windows_core::Result<Vec<(String, i64, i64)>> {
    unsafe {
        let enumerator: IEnumWbemClassObject = services.ExecQuery(
            &BSTR::from("WQL"),
            &BSTR::from("SELECT Name, Energy, Time FROM Win32_PerfRawData_PowerMeterCounter_EnergyMeter"),
            WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY, None,
        )?;
        let mut rows = Vec::new();
        loop {
            let mut objects = [None; 1];
            let mut returned = 0u32;
            if enumerator.Next(WBEM_INFINITE, &mut objects, &mut returned).is_err() || returned == 0 {
                break;
            }
            if let Some(object) = &objects[0] {
                if let Some(name) = read_name(object) {
                    let map = read_object_clean(object);
                    let energy = map.get("Energy").copied().unwrap_or(0.0) as i64;
                    let ticks = map.get("Time").copied().unwrap_or(0.0) as i64;
                    if ticks > 0 {
                        rows.push((name, energy, ticks));
                    }
                }
            }
        }
        Ok(rows)
    }
}

fn adaptive_alpha(dt: Duration, tau: f64) -> f64 {
    let seconds = dt.as_secs_f64();
    if seconds <= 0.0 { return 0.5; }
    (1.0 - (-seconds / tau).exp()).clamp(0.05, 0.95)
}

fn smooth(previous: f64, raw: f64, alpha: f64, last_raw: &mut f64) -> f64 {
    if raw <= 0.001 {
        *last_raw = 0.0;
        return 0.0;
    }
    // EC reports at ~1 Hz; do not re-smooth an unchanged raw value.
    if (raw - *last_raw).abs() < 0.0001 {
        return previous;
    }
    *last_raw = raw;
    let value = previous + alpha * (raw - previous);
    if value < 0.015 { 0.0 } else { value }
}

fn channel_power(raw: &HashMap<String, f64>, keys: &[&str]) -> Option<f64> {
    keys.iter().find_map(|key| raw.get(*key).copied())
}

fn sum_core_channels(raw: &HashMap<String, f64>) -> Option<f64> {
    let mut total = 0.0;
    let mut count = 0;
    for (name, value) in raw {
        if name.starts_with("RAPL_Package0_Core") && name.ends_with("_CORE") {
            total += *value;
            count += 1;
        }
    }
    if count > 0 { Some(total) } else { None }
}

fn worker_loop(latest: Arc<Mutex<PowerSnapshot>>) {
    unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }

    let mut source = ChargerSource::default();
    let battery_svc = connect_wmi("root\\WMI");
    let cim_svc = connect_wmi("root\\CIMV2");
    let battery_ioctl = BatteryDevice::connect();
    let mut emi = EmiSource::connect();
    let mut nvml = NvmlState::connect();
    debug_log(&format!(
        "sources: battery_ioctl={} emi={} nvml={}",
        battery_ioctl.is_some(), emi.is_available(), nvml.is_present()
    ));

    let mut full_mwh = battery_ioctl.as_ref().map(|b| b.full_mwh as f64).unwrap_or(0.0);
    let design_mwh = battery_ioctl.as_ref().map(|b| b.design_mwh as f64).unwrap_or(0.0);
    let cycle_count = battery_ioctl.as_ref().map(|b| b.cycle_count).unwrap_or(0);
    let mut smoothed_charge = 0.0;
    let mut smoothed_discharge = 0.0;
    let mut smoothed_voltage = 0.0;
    let mut last_charge_raw = 0.0;
    let mut last_discharge_raw = 0.0;
    let mut last_voltage_raw = 0.0;
    let mut have_battery = false;
    let mut last_battery_tick: Option<Instant> = None;
    let mut smoothed_package = 0.0;
    let mut smoothed_cpu = 0.0;
    let mut smoothed_gpu = 0.0;
    let mut smoothed_npu = 0.0;
    let mut smoothed_system = 0.0;
    let mut last_package_raw = 0.0;
    let mut last_cpu_raw = 0.0;
    let mut last_gpu_raw = 0.0;
    let mut last_npu_raw = 0.0;
    let mut have_chip = false;
    let mut last_chip_tick: Option<Instant> = None;
    let mut platform = PackagePlatform::Unknown;
    let mut prev_energy: HashMap<String, (i64, i64)> = HashMap::new();
    let mut sample_count: u32 = 0;
    let mut iteration: u64 = 0;
    let mut brightness = 56.0f64;
    let mut dgpu_energy_based = false;
    let mut estimator = PowerEstimator::new();

    loop {
        let started = Instant::now();
        let mut errors: Vec<String> = Vec::new();
        let mut next = PowerSnapshot::default();


        if iteration % 8 == 0 {
            if let Ok(svc) = &battery_svc {
                if let Ok(rows) = wmi_query(svc, "SELECT CurrentBrightness FROM WmiMonitorBrightness") {
                    if let Some(value) = rows.first().and_then(|r| r.get("CurrentBrightness")) {
                        brightness = value.clamp(0.0, 100.0);
                    }
                }
            }
        }
        iteration = iteration.wrapping_add(1);
        next.brightness_percent = brightness;
        next.design_wh = design_mwh / 1000.0;
        next.full_wh = full_mwh / 1000.0;
        next.cycle_count = cycle_count;
        next.health_percent = if design_mwh > 0.0 && full_mwh > 0.0 {
            (100.0 * full_mwh / design_mwh).clamp(0.0, 100.0)
        } else { 0.0 };
        next.battery_source = if battery_ioctl.is_some() { "电池 IOCTL" } else { "WMI 电量计" };

        // ----- Battery: native IOCTL first, WMI fallback -----
        let mut battery_row: Option<(f64, f64, f64, f64, bool, bool, bool)> = None;
        if let Some(device) = &battery_ioctl {
            if let Some(status) = device.status() {
                let rate = status.rate_mw as f64;
                battery_row = Some((
                    if rate > 0.0 { rate } else { 0.0 },
                    if rate < 0.0 { -rate } else { 0.0 },
                    status.voltage_mv as f64,
                    status.remaining_mwh as f64,
                    status.power_online,
                    status.charging,
                    status.discharging,
                ));
            }
        }
        if battery_row.is_none() {
            if let Ok(svc) = &battery_svc {
                if let Ok(rows) = wmi_query(svc, "SELECT Active, ChargeRate, Charging, DischargeRate, Discharging, PowerOnline, RemainingCapacity, Voltage FROM BatteryStatus") {
                    if let Some(row) = rows.first() {
                        if row.get("Active").copied().unwrap_or(0.0) != 0.0 {
                            if full_mwh <= 0.0 {
                                if let Ok(full_rows) = wmi_query(svc, "SELECT FullChargedCapacity FROM BatteryFullChargedCapacity") {
                                    if let Some(v) = full_rows.first().and_then(|r| r.get("FullChargedCapacity")) {
                                        full_mwh = *v;
                                    }
                                }
                            }
                            battery_row = Some((
                                row.get("ChargeRate").copied().unwrap_or(0.0),
                                row.get("DischargeRate").copied().unwrap_or(0.0),
                                row.get("Voltage").copied().unwrap_or(0.0),
                                row.get("RemainingCapacity").copied().unwrap_or(0.0),
                                row.get("PowerOnline").copied().unwrap_or(0.0) != 0.0,
                                row.get("Charging").copied().unwrap_or(0.0) != 0.0,
                                row.get("Discharging").copied().unwrap_or(0.0) != 0.0,
                            ));
                        }
                    }
                }
            }
        }

        if let Some((charge_mw, discharge_mw, voltage_mv, remaining_mwh, online, charging_flag, discharging_flag)) = battery_row {
            let dt = last_battery_tick.map(|t| started.duration_since(t)).unwrap_or(Duration::from_secs(1));
            last_battery_tick = Some(started);
            let alpha = adaptive_alpha(dt, 0.35);
            let raw_charge = (charge_mw / 1000.0).max(0.0);
            let raw_discharge = (discharge_mw / 1000.0).max(0.0);
            let raw_voltage = if voltage_mv > 1000.0 { voltage_mv / 1000.0 } else { 0.0 };
            if !have_battery {
                smoothed_charge = raw_charge;
                smoothed_discharge = raw_discharge;
                smoothed_voltage = raw_voltage;
                last_charge_raw = raw_charge;
                last_discharge_raw = raw_discharge;
                last_voltage_raw = raw_voltage;
                have_battery = true;
            } else {
                smoothed_charge = smooth(smoothed_charge, raw_charge, alpha, &mut last_charge_raw);
                smoothed_discharge = smooth(smoothed_discharge, raw_discharge, alpha, &mut last_discharge_raw);
                if raw_voltage > 4.0 {
                    smoothed_voltage = smooth(smoothed_voltage, raw_voltage, 0.25, &mut last_voltage_raw);
                }
            }
            next.battery_available = true;
            next.power_online = online;
            next.charger = source.detect(online || charging_flag);
            next.charging = charging_flag;
            next.discharging = discharging_flag;
            next.charge_w = smoothed_charge;
            next.discharge_w = smoothed_discharge;
            next.voltage_v = smoothed_voltage;
            next.remaining_wh = remaining_mwh / 1000.0;
            next.full_wh = full_mwh / 1000.0;
            next.design_wh = design_mwh / 1000.0;
            next.health_percent = if design_mwh > 0.0 && full_mwh > 0.0 {
                (100.0 * full_mwh / design_mwh).clamp(0.0, 100.0)
            } else { 0.0 };
            // Prefer fine-grained RemainingCapacity / FullChargedCapacity over integer Win32_Battery.
            next.battery_percent = if full_mwh > 0.0 {
                (100.0 * remaining_mwh / full_mwh).clamp(0.0, 100.0)
            } else { 0.0 };
            let current_w = if online && !discharging_flag { smoothed_charge } else { smoothed_discharge };
            next.battery_current_a = if smoothed_voltage > 4.0 { current_w / smoothed_voltage } else { 0.0 };
            next.mode = if online && (smoothed_discharge > 0.25 || discharging_flag) && !charging_flag {
                PowerMode::Hybrid
            } else if online && (charging_flag || smoothed_charge > 0.08) {
                PowerMode::Charging
            } else if online || charging_flag {
                PowerMode::PluggedIdle
            } else if discharging_flag || smoothed_discharge > 0.08 {
                PowerMode::Discharging
            } else {
                PowerMode::Unknown
            };
        }

        // ----- Discrete GPU via NVML (no process spawn) -----
        let dgpu_active;
        let dgpu_measured_w;
        let dgpu_util;
        if nvml.is_present() {
            let (power_w, util, energy_based) = nvml.poll();
            dgpu_util = util;
            dgpu_measured_w = power_w;
            dgpu_energy_based = energy_based;
            dgpu_active = power_w > 0.7 || util >= 3;
        } else {
            dgpu_measured_w = -1.0;
            dgpu_util = 0;
            dgpu_active = false;
        }
        next.dgpu_active = dgpu_active;
        next.dgpu_measured_w = dgpu_measured_w;
        next.dgpu_util = dgpu_util;
        next.dgpu_energy_based = dgpu_energy_based;

        // ----- Processor / iGPU / NPU: native EMI first, WMI EnergyMeter fallback -----
        let mut raw: HashMap<String, f64> = HashMap::new();
        let use_emi = emi.is_available();
        if use_emi {
            next.chip_source = "EMI 原生";
            let emi_values = emi.sample();
            if !emi_values.is_empty() {
                // Keep native channel names so platform detection and logical
                // mapping use the same rules as the WMI fallback.
                for (name, value) in &emi_values {
                    raw.insert(name.clone(), *value);
                }
                if !raw.contains_key("CPU Power") && !raw.contains_key("RAPL_Package0_PP0") {
                    if let Some(v) = sum_core_channels(&raw) {
                        raw.insert("CPU Power".into(), v);
                    }
                }
            }
        }
        if !use_emi {
            next.chip_source = "Energy Meter WMI";
            if let Ok(cim) = &cim_svc {
                match query_energy(cim) {
                    Ok(rows) => {
                        for (name, energy, ticks) in &rows {
                            if let Some((old_energy, old_ticks)) = prev_energy.get(name) {
                                let dt = (*ticks - *old_ticks) as f64;
                                let de = (*energy - *old_energy) as f64;
                                if dt > 0.0 && de >= 0.0 {
                                    raw.insert(name.clone(), 0.0036 * de / dt / 1000.0);
                                }
                            }
                            prev_energy.insert(name.clone(), (*energy, *ticks));
                        }
                        if platform == PackagePlatform::Unknown {
                            if rows.iter().any(|(name, _, _)| name == "Apu Power" || name == "Socket Power") {
                                platform = PackagePlatform::AmdApu;
                            } else if rows.iter().any(|(name, _, _)| name == "RAPL_Package0_PKG") {
                                platform = PackagePlatform::Intel;
                            }
                        }
                    }
                    Err(e) => errors.push(format!("能耗计数器：{e}")),
                }
            }
        }
        if platform == PackagePlatform::Unknown {
            if raw.contains_key("Apu Power") || raw.contains_key("Socket Power") {
                platform = PackagePlatform::AmdApu;
            } else if raw.contains_key("RAPL_Package0_PKG") {
                platform = PackagePlatform::Intel;
            }
        }

        let package = channel_power(&raw, &["Apu Power", "Socket Power", "RAPL_Package0_PKG"]);
        let cpu = channel_power(&raw, &["CPU Power", "RAPL_Package0_PP0"]);
        let gpu = channel_power(&raw, &["GPU Power", "RAPL_Package0_PP1"]);
        let npu = raw.get("NPU Power").copied();
        let system = raw.get("System Power").copied();
        if let Some(raw_package) = package {
            let dt = last_chip_tick.map(|t| started.duration_since(t)).unwrap_or(Duration::from_secs(1));
            last_chip_tick = Some(started);
            let alpha = adaptive_alpha(dt, 0.25);
            if !have_chip {
                smoothed_package = raw_package;
                smoothed_cpu = cpu.unwrap_or(0.0);
                smoothed_gpu = gpu.unwrap_or(0.0);
                smoothed_npu = npu.unwrap_or(0.0);
                smoothed_system = system.unwrap_or(0.0);
                last_package_raw = raw_package;
                last_cpu_raw = smoothed_cpu;
                last_gpu_raw = smoothed_gpu;
                last_npu_raw = smoothed_npu;
                have_chip = true;
            } else {
                smoothed_package = smooth(smoothed_package, raw_package, alpha, &mut last_package_raw);
                if let Some(v) = cpu { smoothed_cpu = smooth(smoothed_cpu, v, alpha, &mut last_cpu_raw); }
                if let Some(v) = gpu { smoothed_gpu = smooth(smoothed_gpu, v, alpha, &mut last_gpu_raw); }
                if let Some(v) = npu { smoothed_npu = smooth(smoothed_npu, v, alpha, &mut last_npu_raw); }
                if let Some(v) = system { smoothed_system += 0.2 * (v - smoothed_system); }
            }
        }
        if have_chip {
            next.chip_available = true;
            next.platform = platform;
            next.package_w = smoothed_package.max(0.0);
            next.cpu_w = smoothed_cpu.max(0.0);
            next.gpu_w = smoothed_gpu.max(0.0);
            next.npu_w = smoothed_npu.max(0.0);
            next.reported_system_w = smoothed_system.max(0.0);
        }

        if next.battery_available || next.chip_available {
            next.estimate = estimator.compute(&next);
            sample_count += 1;
            next.samples = sample_count;
            next.error = errors.first().cloned().unwrap_or_default();
            *latest.lock().unwrap() = next;
        } else {
            let mut fallback = PowerSnapshot::default();
            fallback.samples = sample_count;
            fallback.error = errors.first().cloned().unwrap_or_else(|| "未检测到可用的电池或功耗传感器".to_string());
            *latest.lock().unwrap() = fallback;
        }

        let interval = Duration::from_secs(1);
        let elapsed = started.elapsed();
        if elapsed < interval {
            thread::sleep(interval - elapsed);
        }
    }
}
