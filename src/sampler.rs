use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::VARIANT_BOOL;
use windows::Win32::Graphics::Gdi::{
    EnumDisplaySettingsW, DEVMODEW, ENUM_CURRENT_SETTINGS,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoSetProxyBlanket, CLSCTX_INPROC_SERVER,
    COINIT_MULTITHREADED, EOAC_NONE, RPC_C_AUTHN_LEVEL, RPC_C_AUTHN_LEVEL_CALL,
    RPC_C_IMP_LEVEL, RPC_C_IMP_LEVEL_IMPERSONATE,
};
use windows::Win32::System::Threading::{
    GetCurrentThread, SetThreadInformation, SetThreadPriority, ThreadPowerThrottling,
    THREAD_POWER_THROTTLING_CURRENT_VERSION, THREAD_POWER_THROTTLING_EXECUTION_SPEED,
    THREAD_POWER_THROTTLING_STATE, THREAD_PRIORITY_BELOW_NORMAL, THREAD_PRIORITY_NORMAL,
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

pub const HISTORY_LEN: usize = 40;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum SamplerActivity {
    Active = 0,
    Flyout = 1,
    Background = 2,
}

impl SamplerActivity {
    fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::Active,
            1 => Self::Flyout,
            _ => Self::Background,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum EcoPolicy {
    /// Background: 5 s native battery-IOCTL only (no WMI/NVML/UIA wakeups).
    Eco5s = 0,
    /// Background: zero polling until tray flyout or main window opens.
    DeepSleep = 1,
    /// Background: 2 s lightweight battery + EMI IOCTL to keep trend graph live.
    Continuous2s = 2,
}

impl EcoPolicy {
    pub fn from_key(s: &str) -> Self {
        match s.trim() {
            "sleep" => Self::DeepSleep,
            "continuous" => Self::Continuous2s,
            _ => Self::Eco5s,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Eco5s => "eco5s",
            Self::DeepSleep => "sleep",
            Self::Continuous2s => "continuous",
        }
    }

    fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::DeepSleep,
            2 => Self::Continuous2s,
            _ => Self::Eco5s,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct HistoryPoint {
    pub total_w: f32,
    pub package_w: f32,
}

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
    pub soc_w: f64,
    pub reported_system_w: f64,
    pub brightness_percent: f64,
    pub refresh_hz: f64,
    pub dgpu_active: bool,
    pub dgpu_measured_w: f64,
    pub dgpu_util: u32,
    pub dgpu_energy_based: bool,
    pub charger: ChargerKind,
    pub charger_signal: &'static str,
    pub estimate: PowerEstimate,
    pub samples: u32,
    pub error: String,
    pub has_battery_ioctl: bool,
    pub has_emi: bool,
    pub has_nvml: bool,
    pub history: Vec<HistoryPoint>,
    pub peak_w: f64,
    pub avg_w: f64,
    pub is_steady_mode: bool,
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
            soc_w: 0.0,
            reported_system_w: 0.0,
            brightness_percent: 56.0,
            refresh_hz: 165.0,
            dgpu_active: false,
            dgpu_measured_w: -1.0,
            dgpu_util: 0,
            dgpu_energy_based: false,
            charger: ChargerKind::Auto,
            charger_signal: "自动检测",
            estimate: PowerEstimate::default(),
            samples: 0,
            error: "正在连接电量计…".to_string(),
            has_battery_ioctl: false,
            has_emi: false,
            has_nvml: false,
            history: Vec::new(),
            peak_w: 0.0,
            avg_w: 0.0,
            is_steady_mode: true,
        }
    }
}

/// Digital USB-C GaN charger style steady-state display filter.
///
/// Instead of jumping wildly every second, applies a smooth slow-settling filter
/// with deadband hysteresis and calm 2.5 s stepped updates — just like a hardware
/// power meter / PD charger OLED screen. Resets immediately on power-mode changes
/// (plugging/unplugging charger) so state changes stay crisp and responsive.
#[derive(Default)]
struct ChargerSteadyFilter {
    initialized: bool,
    last_mode: Option<PowerMode>,
    last_charger: Option<ChargerKind>,
    last_commit: Option<Instant>,
    // Slow-settling EMA accumulators
    ema_adapter: f64,
    ema_sys: f64,
    ema_charge: f64,
    ema_discharge: f64,
    ema_pkg: f64,
    ema_cpu: f64,
    ema_gpu: f64,
    ema_npu: f64,
    ema_rest: f64,
    ema_disp: f64,
    ema_plat: f64,
    ema_dgpu: f64,
    // Committed displayed values (with deadband hysteresis)
    disp_adapter: f64,
    disp_sys: f64,
    disp_charge: f64,
    disp_discharge: f64,
    disp_pkg: f64,
    disp_cpu: f64,
    disp_gpu: f64,
    disp_npu: f64,
    disp_rest: f64,
    disp_disp: f64,
    disp_plat: f64,
    disp_dgpu: f64,
}

fn deadband_commit(current: f64, target: f64, abs_band: f64, rel_band: f64) -> f64 {
    if target < 0.12 {
        return 0.0;
    }
    let band = abs_band.max(current.abs() * rel_band);
    if (target - current).abs() >= band || current < 0.12 {
        // Quantize gently to 0.1 W cleanly without jitter
        (target * 10.0).round() / 10.0
    } else {
        current
    }
}

impl ChargerSteadyFilter {
    fn reset_from(&mut self, s: &PowerSnapshot) {
        self.initialized = true;
        self.last_mode = Some(s.mode);
        self.last_charger = Some(s.charger);
        self.last_commit = Some(Instant::now());

        self.ema_adapter = s.estimate.adapter_output_w;
        self.ema_sys = s.estimate.system_load_w;
        self.ema_charge = s.charge_w;
        self.ema_discharge = s.discharge_w;
        self.ema_pkg = s.package_w;
        self.ema_cpu = s.cpu_w;
        self.ema_gpu = s.gpu_w;
        self.ema_npu = s.npu_w;
        self.ema_rest = s.estimate.rest_w;
        self.ema_disp = s.estimate.display_w;
        self.ema_plat = s.estimate.platform_w;
        self.ema_dgpu = s.estimate.dgpu_w;

        self.disp_adapter = self.ema_adapter;
        self.disp_sys = self.ema_sys;
        self.disp_charge = self.ema_charge;
        self.disp_discharge = self.ema_discharge;
        self.disp_pkg = self.ema_pkg;
        self.disp_cpu = self.ema_cpu;
        self.disp_gpu = self.ema_gpu;
        self.disp_npu = self.ema_npu;
        self.disp_rest = self.ema_rest;
        self.disp_disp = self.ema_disp;
        self.disp_plat = self.ema_plat;
        self.disp_dgpu = self.ema_dgpu;
    }

    fn apply(&mut self, raw: &PowerSnapshot, realtime: bool) -> PowerSnapshot {
        let mut out = raw.clone();
        out.is_steady_mode = !realtime;
        if realtime {
            self.reset_from(raw);
            return out;
        }
        if !self.initialized
            || self.last_mode != Some(raw.mode)
            || self.last_charger != Some(raw.charger)
        {
            self.reset_from(raw);
            return out;
        }

        // Slow charger-meter damping (tau ~ 3.2 s at 1 Hz)
        let a = 0.24;
        self.ema_adapter += a * (raw.estimate.adapter_output_w - self.ema_adapter);
        self.ema_sys += a * (raw.estimate.system_load_w - self.ema_sys);
        self.ema_charge += a * (raw.charge_w - self.ema_charge);
        self.ema_discharge += a * (raw.discharge_w - self.ema_discharge);
        self.ema_pkg += a * (raw.package_w - self.ema_pkg);
        self.ema_cpu += a * (raw.cpu_w - self.ema_cpu);
        self.ema_gpu += a * (raw.gpu_w - self.ema_gpu);
        self.ema_npu += a * (raw.npu_w - self.ema_npu);
        self.ema_rest += a * (raw.estimate.rest_w - self.ema_rest);
        self.ema_disp += a * (raw.estimate.display_w - self.ema_disp);
        self.ema_plat += a * (raw.estimate.platform_w - self.ema_plat);
        self.ema_dgpu += a * (raw.estimate.dgpu_w - self.ema_dgpu);

        // Step displayed numbers smoothly every 2.4 s (or immediately on a large >5 W jump)
        let big_jump = (self.ema_sys - self.disp_sys).abs() >= 5.0
            || (self.ema_charge - self.disp_charge).abs() >= 4.0
            || (self.ema_discharge - self.disp_discharge).abs() >= 4.0;
        let elapsed_ok = self
            .last_commit
            .map(|t| t.elapsed() >= Duration::from_millis(2400))
            .unwrap_or(true);

        if elapsed_ok || big_jump {
            self.last_commit = Some(Instant::now());
            self.disp_charge = deadband_commit(self.disp_charge, self.ema_charge, 0.5, 0.025);
            self.disp_discharge = deadband_commit(self.disp_discharge, self.ema_discharge, 0.5, 0.025);
            self.disp_pkg = deadband_commit(self.disp_pkg, self.ema_pkg, 0.5, 0.03);
            self.disp_cpu = deadband_commit(self.disp_cpu, self.ema_cpu, 0.4, 0.04);
            self.disp_gpu = deadband_commit(self.disp_gpu, self.ema_gpu, 0.3, 0.04);
            self.disp_npu = deadband_commit(self.disp_npu, self.ema_npu, 0.2, 0.05);
            self.disp_disp = deadband_commit(self.disp_disp, self.ema_disp, 0.2, 0.03);
            self.disp_plat = deadband_commit(self.disp_plat, self.ema_plat, 0.3, 0.03);
            self.disp_dgpu = deadband_commit(self.disp_dgpu, self.ema_dgpu, 0.4, 0.03);
            self.disp_rest = (self.disp_disp + self.disp_plat + self.disp_dgpu).max(0.0);
            self.disp_sys = match raw.mode {
                PowerMode::Discharging | PowerMode::Hybrid => self.disp_discharge,
                _ => self.disp_pkg + self.disp_rest,
            };
            let charge_branch = if self.disp_charge > 0.05 {
                self.disp_charge / raw.estimate.charge_efficiency.max(0.80)
            } else {
                0.0
            };
            self.disp_adapter = self.disp_sys + charge_branch;
        }

        out.charge_w = self.disp_charge;
        out.discharge_w = self.disp_discharge;
        out.package_w = self.disp_pkg;
        out.cpu_w = self.disp_cpu;
        out.gpu_w = self.disp_gpu;
        out.npu_w = self.disp_npu;
        out.soc_w = (self.disp_pkg - self.disp_cpu - self.disp_gpu - self.disp_npu).max(0.0);
        out.estimate.display_w = self.disp_disp;
        out.estimate.platform_w = self.disp_plat;
        out.estimate.dgpu_w = self.disp_dgpu;
        out.estimate.rest_w = self.disp_rest;
        out.estimate.system_load_w = self.disp_sys;
        out.estimate.adapter_output_w = self.disp_adapter;
        let charge_branch = if self.disp_charge > 0.05 {
            self.disp_charge / raw.estimate.charge_efficiency.max(0.80)
        } else {
            0.0
        };
        out.estimate.charge_branch_w = charge_branch;
        out.estimate.charge_loss_w = (charge_branch - self.disp_charge).max(0.0);
        out
    }
}

struct SamplerControl {
    activity: AtomicU8,
    eco_policy: AtomicU8,
    realtime_refresh: AtomicBool,
    power_changed: AtomicBool,
    wake_lock: Mutex<u64>,
    wake_cv: Condvar,
}

pub struct PowerSampler {
    latest: Arc<Mutex<PowerSnapshot>>,
    display_latest: Arc<Mutex<PowerSnapshot>>,
    control: Arc<SamplerControl>,
}

impl PowerSampler {
    pub fn start(initial_eco: EcoPolicy, initial_realtime: bool) -> Self {
        let latest = Arc::new(Mutex::new(PowerSnapshot::default()));
        let display_latest = Arc::new(Mutex::new(PowerSnapshot::default()));
        let control = Arc::new(SamplerControl {
            activity: AtomicU8::new(SamplerActivity::Active as u8),
            eco_policy: AtomicU8::new(initial_eco as u8),
            realtime_refresh: AtomicBool::new(initial_realtime),
            power_changed: AtomicBool::new(false),
            wake_lock: Mutex::new(0),
            wake_cv: Condvar::new(),
        });
        let shared_raw = Arc::clone(&latest);
        let shared_disp = Arc::clone(&display_latest);
        let ctrl = Arc::clone(&control);
        thread::spawn(move || worker_loop(shared_raw, shared_disp, ctrl));
        Self {
            latest,
            display_latest,
            control,
        }
    }

    /// Returns the display snapshot (steady-state charger-filtered by default, or live 1 s when realtime_refresh is ON).
    pub fn snapshot(&self) -> PowerSnapshot {
        self.display_latest.lock().unwrap().clone()
    }

    pub fn set_activity(&self, activity: SamplerActivity) {
        let prev = self.control.activity.swap(activity as u8, Ordering::SeqCst);
        if prev != activity as u8 && activity != SamplerActivity::Background {
            self.wake_now();
        }
    }

    pub fn set_eco_policy(&self, policy: EcoPolicy) {
        self.control.eco_policy.store(policy as u8, Ordering::SeqCst);
        self.wake_now();
    }

    pub fn eco_policy(&self) -> EcoPolicy {
        EcoPolicy::from_u8(self.control.eco_policy.load(Ordering::Relaxed))
    }

    pub fn set_realtime_refresh(&self, enabled: bool) {
        self.control.realtime_refresh.store(enabled, Ordering::SeqCst);
        // Immediately sync display snapshot when toggling!
        if enabled {
            let raw = self.latest.lock().unwrap().clone();
            let mut disp = raw;
            disp.is_steady_mode = false;
            *self.display_latest.lock().unwrap() = disp;
        }
        self.wake_now();
    }

    pub fn realtime_refresh(&self) -> bool {
        self.control.realtime_refresh.load(Ordering::Relaxed)
    }

    /// Called on Windows `WM_POWERBROADCAST` (AC/PD plug or unplug) for instant re-detection.
    pub fn notify_power_change(&self) {
        self.control.power_changed.store(true, Ordering::SeqCst);
        self.wake_now();
    }

    pub fn wake_now(&self) {
        let mut gen = self.control.wake_lock.lock().unwrap();
        *gen = gen.wrapping_add(1);
        self.control.wake_cv.notify_all();
    }
}

fn query_display_refresh_hz() -> f64 {
    unsafe {
        let mut dm = DEVMODEW {
            dmSize: std::mem::size_of::<DEVMODEW>() as u16,
            ..Default::default()
        };
        if EnumDisplaySettingsW(None, ENUM_CURRENT_SETTINGS, &mut dm).as_bool()
            && dm.dmDisplayFrequency >= 40
            && dm.dmDisplayFrequency <= 360
        {
            return dm.dmDisplayFrequency as f64;
        }
    }
    165.0
}

fn set_thread_eco_qos(enable: bool) {
    unsafe {
        let thread = GetCurrentThread();
        let state = THREAD_POWER_THROTTLING_STATE {
            Version: THREAD_POWER_THROTTLING_CURRENT_VERSION,
            ControlMask: THREAD_POWER_THROTTLING_EXECUTION_SPEED,
            StateMask: if enable {
                THREAD_POWER_THROTTLING_EXECUTION_SPEED
            } else {
                0
            },
        };
        let _ = SetThreadInformation(
            thread,
            ThreadPowerThrottling,
            &state as *const _ as *const core::ffi::c_void,
            std::mem::size_of::<THREAD_POWER_THROTTLING_STATE>() as u32,
        );
        let _ = SetThreadPriority(
            thread,
            if enable {
                THREAD_PRIORITY_BELOW_NORMAL
            } else {
                THREAD_PRIORITY_NORMAL
            },
        );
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
        let locator: IWbemLocator =
            CoCreateInstance(&CLSID_WBEM_LOCATOR, None, CLSCTX_INPROC_SERVER)?;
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
            10,
            0,
            None,
            RPC_C_AUTHN_LEVEL(RPC_C_AUTHN_LEVEL_CALL.0),
            RPC_C_IMP_LEVEL(RPC_C_IMP_LEVEL_IMPERSONATE.0),
            None,
            EOAC_NONE,
        )?;
        Ok(services)
    }
}

fn wmi_query(
    services: &IWbemServices,
    query: &str,
) -> windows_core::Result<Vec<HashMap<String, f64>>> {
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
            if enumerator
                .Next(WBEM_INFINITE, &mut objects, &mut returned)
                .is_err()
                || returned == 0
            {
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
        "Active",
        "ChargeRate",
        "Charging",
        "DischargeRate",
        "Discharging",
        "PowerOnline",
        "RemainingCapacity",
        "Voltage",
        "FullChargedCapacity",
        "EstimatedChargeRemaining",
        "Energy",
        "Time",
        "CurrentBrightness",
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
            &BSTR::from(
                "SELECT Name, Energy, Time FROM Win32_PerfRawData_PowerMeterCounter_EnergyMeter",
            ),
            WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
            None,
        )?;
        let mut rows = Vec::new();
        loop {
            let mut objects = [None; 1];
            let mut returned = 0u32;
            if enumerator
                .Next(WBEM_INFINITE, &mut objects, &mut returned)
                .is_err()
                || returned == 0
            {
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
    if seconds <= 0.0 {
        return 0.5;
    }
    (1.0 - (-seconds / tau).exp()).clamp(0.05, 0.95)
}

fn smooth(previous: f64, raw: f64, alpha: f64, last_raw: &mut f64) -> f64 {
    if raw <= 0.001 {
        *last_raw = 0.0;
        return 0.0;
    }
    if (raw - *last_raw).abs() < 0.0001 {
        return previous;
    }
    *last_raw = raw;
    let value = previous + alpha * (raw - previous);
    if value < 0.015 {
        0.0
    } else {
        value
    }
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
    if count > 0 {
        Some(total)
    } else {
        None
    }
}

fn worker_loop(
    latest: Arc<Mutex<PowerSnapshot>>,
    display_latest: Arc<Mutex<PowerSnapshot>>,
    control: Arc<SamplerControl>,
) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }

    let mut source = ChargerSource::default();
    let battery_svc = connect_wmi("root\\WMI");
    let cim_svc = connect_wmi("root\\CIMV2");
    let battery_ioctl = BatteryDevice::connect();
    let mut emi = EmiSource::connect();
    let mut nvml = NvmlState::connect();
    let has_battery_ioctl = battery_ioctl.is_some();
    let has_emi = emi.is_available();
    let has_nvml = nvml.is_present();
    debug_log(&format!(
        "sources: battery_ioctl={has_battery_ioctl} emi={has_emi} nvml={has_nvml}"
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
    let mut refresh_hz = query_display_refresh_hz();
    let mut dgpu_energy_based = false;
    let mut last_dgpu_active = false;
    let mut last_dgpu_measured_w = -1.0;
    let mut last_dgpu_util = 0u32;
    let mut estimator = PowerEstimator::new();
    let mut steady_filter = ChargerSteadyFilter::default();
    let mut history: VecDeque<HistoryPoint> = VecDeque::with_capacity(HISTORY_LEN + 2);
    let mut eco_qos_enabled = false;
    let mut last_wake_gen = *control.wake_lock.lock().unwrap();

    loop {
        let activity = SamplerActivity::from_u8(control.activity.load(Ordering::Relaxed));
        let policy = EcoPolicy::from_u8(control.eco_policy.load(Ordering::Relaxed));
        let in_background = activity == SamplerActivity::Background;

        if control.power_changed.swap(false, Ordering::SeqCst) {
            source.invalidate();
        }

        if in_background != eco_qos_enabled {
            set_thread_eco_qos(in_background);
            eco_qos_enabled = in_background;
            debug_log(&format!(
                "eco_qos={eco_qos_enabled} activity={activity:?} policy={policy:?}"
            ));
        }

        if in_background && policy == EcoPolicy::DeepSleep && sample_count > 0 {
            let mut guard = control.wake_lock.lock().unwrap();
            while *guard == last_wake_gen
                && SamplerActivity::from_u8(control.activity.load(Ordering::Relaxed))
                    == SamplerActivity::Background
                && EcoPolicy::from_u8(control.eco_policy.load(Ordering::Relaxed))
                    == EcoPolicy::DeepSleep
            {
                guard = control.wake_cv.wait(guard).unwrap();
            }
            last_wake_gen = *guard;
            drop(guard);
            continue;
        }

        let started = Instant::now();
        let mut errors: Vec<String> = Vec::new();
        let mut next = PowerSnapshot::default();
        next.has_battery_ioctl = has_battery_ioctl;
        next.has_emi = has_emi;
        next.has_nvml = has_nvml;

        // Refresh brightness (WMI, throttled) & display refresh rate (zero-overhead Win32 GDI) only when active.
        if !in_background && iteration % 12 == 0 {
            refresh_hz = query_display_refresh_hz();
            if let Ok(svc) = &battery_svc {
                if let Ok(rows) =
                    wmi_query(svc, "SELECT CurrentBrightness FROM WmiMonitorBrightness")
                {
                    if let Some(value) = rows.first().and_then(|r| r.get("CurrentBrightness")) {
                        brightness = value.clamp(0.0, 100.0);
                    }
                }
            }
        }
        iteration = iteration.wrapping_add(1);
        next.brightness_percent = brightness;
        next.refresh_hz = refresh_hz;
        next.design_wh = design_mwh / 1000.0;
        next.full_wh = full_mwh / 1000.0;
        next.cycle_count = cycle_count;
        next.health_percent = if design_mwh > 0.0 && full_mwh > 0.0 {
            (100.0 * full_mwh / design_mwh).clamp(0.0, 100.0)
        } else {
            0.0
        };
        next.battery_source = if has_battery_ioctl {
            "电池 IOCTL"
        } else {
            "WMI 电量计"
        };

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
        if battery_row.is_none() && (!in_background || !has_battery_ioctl) {
            if let Ok(svc) = &battery_svc {
                if let Ok(rows) = wmi_query(
                    svc,
                    "SELECT Active, ChargeRate, Charging, DischargeRate, Discharging, PowerOnline, RemainingCapacity, Voltage FROM BatteryStatus",
                ) {
                    if let Some(row) = rows.first() {
                        if row.get("Active").copied().unwrap_or(0.0) != 0.0 {
                            if full_mwh <= 0.0 {
                                if let Ok(full_rows) = wmi_query(
                                    svc,
                                    "SELECT FullChargedCapacity FROM BatteryFullChargedCapacity",
                                ) {
                                    if let Some(v) =
                                        full_rows.first().and_then(|r| r.get("FullChargedCapacity"))
                                    {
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

        if let Some((
            charge_mw,
            discharge_mw,
            voltage_mv,
            remaining_mwh,
            online,
            charging_flag,
            discharging_flag,
        )) = battery_row
        {
            let dt = last_battery_tick
                .map(|t| started.duration_since(t))
                .unwrap_or(Duration::from_secs(1));
            last_battery_tick = Some(started);
            let alpha = adaptive_alpha(dt, 0.35);
            let raw_charge = (charge_mw / 1000.0).max(0.0);
            let raw_discharge = (discharge_mw / 1000.0).max(0.0);
            let raw_voltage = if voltage_mv > 1000.0 {
                voltage_mv / 1000.0
            } else {
                0.0
            };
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
                smoothed_discharge =
                    smooth(smoothed_discharge, raw_discharge, alpha, &mut last_discharge_raw);
                if raw_voltage > 4.0 {
                    smoothed_voltage =
                        smooth(smoothed_voltage, raw_voltage, 0.25, &mut last_voltage_raw);
                }
            }
            next.battery_available = true;
            next.power_online = online;
            next.charger = if in_background {
                source.cached(online || charging_flag)
            } else {
                source.detect(online || charging_flag)
            };
            next.charger_signal = source.signal_label();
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
            } else {
                0.0
            };
            next.battery_percent = if full_mwh > 0.0 {
                (100.0 * remaining_mwh / full_mwh).clamp(0.0, 100.0)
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
            next.mode = if online && (smoothed_discharge > 0.25 || discharging_flag) && !charging_flag
            {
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

        // ----- Discrete GPU via NVML: SKIP in background to preserve RTD3 deep sleep -----
        if !in_background && nvml.is_present() {
            let (power_w, util, energy_based) = nvml.poll();
            last_dgpu_util = util;
            last_dgpu_measured_w = power_w;
            dgpu_energy_based = energy_based;
            last_dgpu_active = power_w > 0.7 || util >= 3;
        } else if !nvml.is_present() {
            last_dgpu_measured_w = -1.0;
            last_dgpu_util = 0;
            last_dgpu_active = false;
        }
        next.dgpu_active = last_dgpu_active;
        next.dgpu_measured_w = last_dgpu_measured_w;
        next.dgpu_util = last_dgpu_util;
        next.dgpu_energy_based = dgpu_energy_based;

        // ----- Processor / iGPU / NPU / SoC -----
        let poll_chip = !in_background || policy == EcoPolicy::Continuous2s;
        if poll_chip {
            let mut raw: HashMap<String, f64> = HashMap::new();
            let use_emi = emi.is_available();
            if use_emi {
                next.chip_source = "EMI 原生";
                let emi_values = emi.sample();
                if !emi_values.is_empty() {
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
            if !use_emi && !in_background {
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
                                if rows
                                    .iter()
                                    .any(|(name, _, _)| name == "Apu Power" || name == "Socket Power")
                                {
                                    platform = PackagePlatform::AmdApu;
                                } else if rows.iter().any(|(name, _, _)| name == "RAPL_Package0_PKG")
                                {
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
                let dt = last_chip_tick
                    .map(|t| started.duration_since(t))
                    .unwrap_or(Duration::from_secs(1));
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
                    smoothed_package =
                        smooth(smoothed_package, raw_package, alpha, &mut last_package_raw);
                    if let Some(v) = cpu {
                        smoothed_cpu = smooth(smoothed_cpu, v, alpha, &mut last_cpu_raw);
                    }
                    if let Some(v) = gpu {
                        smoothed_gpu = smooth(smoothed_gpu, v, alpha, &mut last_gpu_raw);
                    }
                    if let Some(v) = npu {
                        smoothed_npu = smooth(smoothed_npu, v, alpha, &mut last_npu_raw);
                    }
                    if let Some(v) = system {
                        smoothed_system += 0.2 * (v - smoothed_system);
                    }
                }
            }
        } else if have_chip {
            next.chip_source = if has_emi {
                "EMI 原生"
            } else {
                "Energy Meter WMI"
            };
        }

        if have_chip {
            next.chip_available = true;
            next.platform = platform;
            next.package_w = smoothed_package.max(0.0);
            next.cpu_w = smoothed_cpu.max(0.0);
            next.gpu_w = smoothed_gpu.max(0.0);
            next.npu_w = smoothed_npu.max(0.0);
            next.soc_w = (next.package_w - next.cpu_w - next.gpu_w - next.npu_w).max(0.0);
            next.reported_system_w = smoothed_system.max(0.0);
        }

        if next.battery_available || next.chip_available {
            next.estimate = estimator.compute(&next);
            sample_count += 1;
            next.samples = sample_count;
            next.error = errors.first().cloned().unwrap_or_default();

            if !in_background || policy == EcoPolicy::Continuous2s {
                let total_load = match next.mode {
                    PowerMode::Discharging | PowerMode::Hybrid => next.discharge_w,
                    _ => next.estimate.system_load_w,
                };
                if history.len() >= HISTORY_LEN {
                    history.pop_front();
                }
                history.push_back(HistoryPoint {
                    total_w: total_load.max(0.0) as f32,
                    package_w: next.package_w.max(0.0) as f32,
                });
            }

            if !history.is_empty() {
                let mut peak = 0.0f64;
                let mut sum = 0.0f64;
                for p in &history {
                    let v = p.total_w as f64;
                    if v > peak {
                        peak = v;
                    }
                    sum += v;
                }
                next.peak_w = peak;
                next.avg_w = sum / history.len() as f64;
                next.history = history.iter().copied().collect();
            }

            let realtime = control.realtime_refresh.load(Ordering::Relaxed);
            let display_snap = steady_filter.apply(&next, realtime);

            crate::tray::set_tray_tooltip(&crate::format_tray(&display_snap));
            *latest.lock().unwrap() = next;
            *display_latest.lock().unwrap() = display_snap;
        } else {
            let mut fallback = PowerSnapshot::default();
            fallback.has_battery_ioctl = has_battery_ioctl;
            fallback.has_emi = has_emi;
            fallback.has_nvml = has_nvml;
            fallback.samples = sample_count;
            fallback.error = errors
                .first()
                .cloned()
                .unwrap_or_else(|| "未检测到可用的电池或功耗传感器".to_string());
            *latest.lock().unwrap() = fallback.clone();
            *display_latest.lock().unwrap() = fallback;
        }

        let interval = match (in_background, policy) {
            (false, _) => Duration::from_secs(1),
            (true, EcoPolicy::Eco5s) => Duration::from_secs(5),
            (true, EcoPolicy::Continuous2s) => Duration::from_secs(2),
            (true, EcoPolicy::DeepSleep) => Duration::from_secs(60),
        };
        let elapsed = started.elapsed();
        if elapsed < interval {
            let remaining = interval - elapsed;
            let mut guard = control.wake_lock.lock().unwrap();
            if *guard == last_wake_gen {
                let (new_guard, _) = control.wake_cv.wait_timeout(guard, remaining).unwrap();
                guard = new_guard;
            }
            last_wake_gen = *guard;
        }
    }
}
