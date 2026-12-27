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

use crate::estimator::{PowerEstimate, PowerEstimator};

const CLSID_WBEM_LOCATOR: GUID = GUID::from_values(
    0x4590F811, 0x1D3A, 0x11D0, [0x89, 0x1F, 0x00, 0xAA, 0x00, 0x4B, 0x2E, 0x24],
);

const BATTERY_SMOOTHING: f64 = 0.58;
const CHIP_SMOOTHING: f64 = 0.46;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowerMode {
    Unknown,
    Charging,
    PluggedIdle,
    Discharging,
    Hybrid,
}

/// Detected source of the processor package energy counters.
/// AMD APU platforms expose `Apu Power` / `Socket Power`;
/// Intel platforms expose `RAPL_Package0_*` counters.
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
    pub chip_available: bool,
    pub platform: PackagePlatform,
    pub package_w: f64,
    pub cpu_w: f64,
    pub gpu_w: f64,
    pub npu_w: f64,
    pub reported_system_w: f64,
    pub brightness_percent: f64,
    pub dgpu_active: bool,
    pub dgpu_measured_w: f64,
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
            chip_available: false,
            platform: PackagePlatform::Unknown,
            package_w: 0.0,
            cpu_w: 0.0,
            gpu_w: 0.0,
            npu_w: 0.0,
            reported_system_w: 0.0,
            brightness_percent: 56.0,
            dgpu_active: false,
            dgpu_measured_w: -1.0,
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
            8 => value.bstrVal.to_string().trim().parse::<f64>().ok(), // VT_BSTR (WMI perf provider returns UI64 as string)
            2 => Some(value.iVal as f64),                // VT_I2
            3 => Some(value.lVal as f64),                // VT_I4
            4 => Some(value.fltVal as f64),              // VT_R4
            5 => Some(value.dblVal),                     // VT_R8
            11 => Some(if value.boolVal == VARIANT_BOOL(0) { 0.0 } else { 1.0 }), // VT_BOOL
            17 => Some(value.bVal as f64),               // VT_UI1
            18 => Some(value.uiVal as f64),              // VT_UI2
            19 => Some(value.ulVal as f64),              // VT_UI4
            20 => Some(value.llVal as f64),              // VT_I8
            21 => Some(value.ullVal as f64),             // VT_UI8
            22 => Some(value.intVal as f64),             // VT_INT
            23 => Some(value.uintVal as f64),            // VT_UINT
            _ => None,
        }
    }
}

fn connect_wmi(namespace: &str) -> windows_core::Result<IWbemServices> {
    unsafe {
        let locator: IWbemLocator = CoCreateInstance(&CLSID_WBEM_LOCATOR, None, CLSCTX_INPROC_SERVER)?;
        let empty = BSTR::new();
        let services = locator.ConnectServer(
            &BSTR::from(namespace),
            &empty,
            &empty,
            &empty,
            0,
            &empty,
            None::<&windows::Win32::System::Wmi::IWbemContext>,
        )?;
        CoSetProxyBlanket(
            &services,
            10, // RPC_C_AUTHN_WINNT
            0,  // RPC_C_AUTHZ_NONE
            None,
            RPC_C_AUTHN_LEVEL(RPC_C_AUTHN_LEVEL_CALL.0),
            RPC_C_IMP_LEVEL(RPC_C_IMP_LEVEL_IMPERSONATE.0),
            None,
            EOAC_NONE,
        )?;
        Ok(services)
    }
}

fn wmi_query(services: &IWbemServices, query: &str) -> windows_core::Result<Vec<HashMap<String, f64>>> {
    unsafe {
        let enumerator: IEnumWbemClassObject = services.ExecQuery(
            &BSTR::from("WQL"),
            &BSTR::from(query),
            WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
            None,
        )?;
        let mut rows = Vec::new();
        loop {
            let mut objects = [None; 1];
            let mut returned = 0u32;
            let result = enumerator.Next(WBEM_INFINITE, &mut objects, &mut returned);
            if result.is_err() || returned == 0 {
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
            let result = object.Get(&bstr, 0, &mut variant, None, None);
            if result.is_ok() {
                if let Some(value) = variant_number(&variant) {
                    map.insert(name.to_string(), value);
                }
                let _ = VariantClear(&mut variant);
            }
        }
    }
    // Name is a string, read separately below if needed.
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

fn worker_loop(latest: Arc<Mutex<PowerSnapshot>>) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }

    let battery_svc = connect_wmi("root\\WMI");
    let cim_svc = connect_wmi("root\\CIMV2");
    crate::debug_log(&format!("wmi battery={:?} cim={:?}", battery_svc.as_ref().map(|_| "ok").map_err(|e| format!("{e:?}")), cim_svc.as_ref().map(|_| "ok").map_err(|e| format!("{e:?}"))));

    let mut full_mwh = 0.0;
    let mut pct_from_cim = -1.0;
    let mut smoothed_charge = 0.0;
    let mut smoothed_discharge = 0.0;
    let mut smoothed_voltage = 0.0;
    let mut have_battery = false;
    let mut smoothed_package = 0.0;
    let mut smoothed_cpu = 0.0;
    let mut smoothed_gpu = 0.0;
    let mut smoothed_npu = 0.0;
    let mut smoothed_system = 0.0;
    let mut have_chip = false;
    let mut platform = PackagePlatform::Unknown;
    let mut prev_energy: HashMap<String, (i64, i64)> = HashMap::new();
    let mut sample_count: u32 = 0;
    let mut iteration: u64 = 0;
    let mut brightness = 56.0f64;
    let mut dgpu_active = false;
    let mut dgpu_measured_w = -1.0f64;
    let mut estimator = PowerEstimator::new();

    loop {
        let started = Instant::now();
        let mut errors: Vec<String> = Vec::new();
        let mut next = PowerSnapshot::default();

        // Slow-changing display / discrete-GPU state only needs refreshing every ~4 seconds.
        if iteration % 8 == 0 {
            if let Ok(svc) = &battery_svc {
                if let Ok(rows) = wmi_query(svc, "SELECT CurrentBrightness FROM WmiMonitorBrightness") {
                    if let Some(value) = rows.first().and_then(|r| r.get("CurrentBrightness")) {
                        brightness = value.clamp(0.0, 100.0);
                    }
                }
            }
            if let Ok(cim) = &cim_svc {
                dgpu_active = query_has_nvidia(cim);
                if dgpu_active {
                    dgpu_measured_w = query_nvidia_power().unwrap_or(-1.0);
                } else {
                    dgpu_measured_w = -1.0;
                }
            }
        }
        iteration = iteration.wrapping_add(1);
        next.brightness_percent = brightness;
        next.dgpu_active = dgpu_active;
        next.dgpu_measured_w = dgpu_measured_w;

        if let Ok(svc) = &battery_svc {
            match wmi_query(
                svc,
                "SELECT Active, ChargeRate, Charging, DischargeRate, Discharging, PowerOnline, RemainingCapacity, Voltage FROM BatteryStatus",
            ) {
                Ok(rows) => {
                    if let Some(row) = rows.first() {
                        let active = row.get("Active").copied().unwrap_or(0.0) != 0.0;
                        if active {
                            if full_mwh <= 0.0 {
                                if let Ok(full_rows) = wmi_query(svc, "SELECT FullChargedCapacity FROM BatteryFullChargedCapacity") {
                                    if let Some(v) = full_rows.first().and_then(|r| r.get("FullChargedCapacity")) {
                                        full_mwh = *v;
                                    }
                                }
                            }
                            if pct_from_cim < 0.0 {
                                if let Ok(cim) = &cim_svc {
                                    if let Ok(pct_rows) = wmi_query(cim, "SELECT EstimatedChargeRemaining FROM Win32_Battery") {
                                        if let Some(v) = pct_rows.first().and_then(|r| r.get("EstimatedChargeRemaining")) {
                                            pct_from_cim = *v;
                                        }
                                    }
                                }
                            }

                            let charge_rate = row.get("ChargeRate").copied().unwrap_or(0.0);
                            let discharge_rate = row.get("DischargeRate").copied().unwrap_or(0.0);
                            let voltage = row.get("Voltage").copied().unwrap_or(0.0);
                            let remaining = row.get("RemainingCapacity").copied().unwrap_or(0.0);
                            let charging_flag = row.get("Charging").copied().unwrap_or(0.0) != 0.0;
                            let discharging_flag = row.get("Discharging").copied().unwrap_or(0.0) != 0.0;
                            let online = row.get("PowerOnline").copied().unwrap_or(0.0) != 0.0;

                            let raw_charge = (charge_rate / 1000.0).max(0.0);
                            let raw_discharge = (discharge_rate / 1000.0).max(0.0);
                            let raw_voltage = if voltage > 1000.0 { voltage / 1000.0 } else { 0.0 };

                            if !have_battery {
                                smoothed_charge = raw_charge;
                                smoothed_discharge = raw_discharge;
                                smoothed_voltage = raw_voltage;
                                have_battery = true;
                            } else {
                                smoothed_charge = if raw_charge <= 0.001 {
                                    0.0
                                } else {
                                    smoothed_charge + BATTERY_SMOOTHING * (raw_charge - smoothed_charge)
                                };
                                smoothed_discharge = if raw_discharge <= 0.001 {
                                    0.0
                                } else {
                                    smoothed_discharge + BATTERY_SMOOTHING * (raw_discharge - smoothed_discharge)
                                };
                                if raw_voltage > 4.0 {
                                    smoothed_voltage = if smoothed_voltage <= 0.0 {
                                        raw_voltage
                                    } else {
                                        smoothed_voltage + 0.35 * (raw_voltage - smoothed_voltage)
                                    };
                                }
                            }
                            if smoothed_charge < 0.015 { smoothed_charge = 0.0; }
                            if smoothed_discharge < 0.015 { smoothed_discharge = 0.0; }

                            next.battery_available = true;
                            next.power_online = online;
                            next.charging = charging_flag;
                            next.discharging = discharging_flag;
                            next.charge_w = smoothed_charge;
                            next.discharge_w = smoothed_discharge;
                            next.voltage_v = smoothed_voltage;
                            next.remaining_wh = remaining / 1000.0;
                            next.full_wh = full_mwh / 1000.0;
                            next.battery_percent = if pct_from_cim >= 0.0 {
                                pct_from_cim
                            } else if full_mwh > 0.0 {
                                (100.0 * remaining / full_mwh).clamp(0.0, 100.0)
                            } else {
                                0.0
                            };
                            let current_w = if online && !discharging_flag {
                                smoothed_charge
                            } else {
                                smoothed_discharge
                            };
                            next.battery_current_a = if smoothed_voltage > 4.0 {
                                current_w / smoothed_voltage
                            } else {
                                0.0
                            };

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
                    }
                }
                Err(e) => errors.push(format!("电池电量计：{e}")),
            }
        } else {
            errors.push("无法连接 root\\WMI".to_string());
        }

        if let Ok(cim) = &cim_svc {
            match query_energy(cim) {
                Ok(rows) => {
                    if sample_count == 0 {
                        crate::debug_log(&format!("energy rows={} sample={:?}", rows.len(), rows.iter().take(10).collect::<Vec<_>>()));
                    }
                    if platform == PackagePlatform::Unknown {
                        if rows.iter().any(|(name, _, _)| name == "RAPL_Package0_PKG") {
                            platform = PackagePlatform::Intel;
                        } else if rows.iter().any(|(name, _, _)| name == "Apu Power" || name == "Socket Power") {
                            platform = PackagePlatform::AmdApu;
                        }
                    }
                    let mut raw: HashMap<String, f64> = HashMap::new();
                    for (name, energy, ticks) in &rows {
                        if let Some((old_energy, old_ticks)) = prev_energy.get(name) {
                            let dt = (*ticks - *old_ticks) as f64;
                            let de = (*energy - *old_energy) as f64;
                            if dt > 0.0 && de >= 0.0 {
                                // Picowatt-hours / millisecond -> watts: 0.0036 * dE / dT / 1000.
                                raw.insert(name.clone(), 0.0036 * de / dt / 1000.0);
                            }
                        }
                        prev_energy.insert(name.clone(), (*energy, *ticks));
                    }
                    // Counter names differ by platform:
                    // AMD APU: Apu Power / Socket Power, CPU Power, GPU Power, NPU Power
                    // Intel RAPL: RAPL_Package0_PKG, PP0 (CPU), PP1 (iGPU)
                    let package = raw.get("Apu Power")
                        .or_else(|| raw.get("Socket Power"))
                        .or_else(|| raw.get("RAPL_Package0_PKG"))
                        .copied();
                    let cpu = raw.get("CPU Power")
                        .or_else(|| raw.get("RAPL_Package0_PP0"))
                        .copied();
                    let gpu = raw.get("GPU Power")
                        .or_else(|| raw.get("RAPL_Package0_PP1"))
                        .copied();
                    let npu = raw.get("NPU Power").copied();
                    let system = raw.get("System Power").copied();
                    if sample_count == 0 {
                        crate::debug_log(&format!("raw power={:?}", raw));
                    }
                    if let Some(raw_package) = package {
                        if !have_chip {
                            smoothed_package = raw_package;
                            smoothed_cpu = cpu.unwrap_or(0.0);
                            smoothed_gpu = gpu.unwrap_or(0.0);
                            smoothed_npu = npu.unwrap_or(0.0);
                            smoothed_system = system.unwrap_or(0.0);
                            have_chip = true;
                        } else {
                            smoothed_package += CHIP_SMOOTHING * (raw_package - smoothed_package);
                            if let Some(v) = cpu { smoothed_cpu += CHIP_SMOOTHING * (v - smoothed_cpu); }
                            if let Some(v) = gpu { smoothed_gpu += CHIP_SMOOTHING * (v - smoothed_gpu); }
                            if let Some(v) = npu { smoothed_npu += CHIP_SMOOTHING * (v - smoothed_npu); }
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
                }
                Err(e) => errors.push(format!("能耗计数器：{e}")),
            }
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

        let elapsed = started.elapsed();
        if elapsed < Duration::from_millis(500) {
            thread::sleep(Duration::from_millis(500) - elapsed);
        }
    }
}

fn query_energy(services: &IWbemServices) -> windows_core::Result<Vec<(String, i64, i64)>> {
    unsafe {
        let enumerator: IEnumWbemClassObject = services.ExecQuery(
            &BSTR::from("WQL"),
            &BSTR::from("SELECT Name, Energy, Time FROM Win32_PerfRawData_PowerMeterCounter_EnergyMeter"),
            WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
            None,
        )?;
        let mut rows = Vec::new();
        loop {
            let mut objects = [None; 1];
            let mut returned = 0u32;
            if enumerator.Next(WBEM_INFINITE, &mut objects, &mut returned).is_err() || returned == 0 {
                break;
            }
            if let Some(object) = &objects[0] {
                let name_opt = read_name(object);
                let map = read_object_clean(object);
                if let Some(name) = name_opt {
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

fn query_has_nvidia(services: &IWbemServices) -> bool {
    unsafe {
        let Ok(enumerator) = services.ExecQuery(
            &BSTR::from("WQL"),
            &BSTR::from("SELECT Name FROM Win32_VideoController"),
            WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
            None,
        ) else {
            return false;
        };
        loop {
            let mut objects = [None; 1];
            let mut returned = 0u32;
            if enumerator.Next(WBEM_INFINITE, &mut objects, &mut returned).is_err() || returned == 0 {
                break;
            }
            if let Some(object) = &objects[0] {
                if let Some(name) = read_name(object) {
                    if name.to_ascii_uppercase().contains("NVIDIA") {
                        return true;
                    }
                }
            }
        }
    }
    false
}

fn query_nvidia_power() -> Option<f64> {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    let output = Command::new("nvidia-smi.exe")
        .args(["--query-gpu=power.draw", "--format=csv,noheader,nounits"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let value = text.lines().next()?.trim().parse::<f64>().ok()?;
    if value.is_finite() && value >= 0.0 && value < 500.0 {
        Some(value)
    } else {
        None
    }
}
