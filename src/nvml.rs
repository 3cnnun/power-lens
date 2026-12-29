//! Lightweight NVML direct bindings for NVIDIA discrete-GPU power telemetry.
//! Prefers `nvmlDeviceGetTotalEnergyConsumption` (mJ counter) for interval
//! power, falling back to `nvmlDeviceGetPowerUsage` (mW) and GPU utilization.

use std::ffi::c_void;
use std::time::Instant;

use windows::Win32::Foundation::{FreeLibrary, HMODULE};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

type NvmlInitV2 = unsafe extern "C" fn() -> i32;
type NvmlShutdown = unsafe extern "C" fn() -> i32;
type NvmlDeviceGetCountV2 = unsafe extern "C" fn(*mut u32) -> i32;
type NvmlDeviceGetHandleByIndexV2 = unsafe extern "C" fn(u32, *mut *mut c_void) -> i32;
type NvmlDeviceGetTotalEnergyConsumption = unsafe extern "C" fn(*mut c_void, *mut u64) -> i32;
type NvmlDeviceGetPowerUsage = unsafe extern "C" fn(*mut c_void, *mut u32) -> i32;
type NvmlDeviceGetUtilizationRates = unsafe extern "C" fn(*mut c_void, *mut NvmlUtilization) -> i32;

#[repr(C)]
struct NvmlUtilization {
    gpu: u32,
    memory: u32,
}

pub struct NvmlState {
    library: Option<HMODULE>,
    init: Option<NvmlInitV2>,
    shutdown: Option<NvmlShutdown>,
    count: Option<NvmlDeviceGetCountV2>,
    handle: Option<NvmlDeviceGetHandleByIndexV2>,
    energy: Option<NvmlDeviceGetTotalEnergyConsumption>,
    power: Option<NvmlDeviceGetPowerUsage>,
    util: Option<NvmlDeviceGetUtilizationRates>,
    device: *mut c_void,
    last_energy: Option<(u64, Instant)>,
    last_power_w: f64,
    present: bool,
}

// The NVML handle is an opaque pointer owned by the loaded library.
unsafe impl Send for NvmlState {}

impl NvmlState {
    pub fn connect() -> Self {
        let mut state = Self {
            library: None,
            init: None,
            shutdown: None,
            count: None,
            handle: None,
            energy: None,
            power: None,
            util: None,
            device: std::ptr::null_mut(),
            last_energy: None,
            last_power_w: 0.0,
            present: false,
        };
        unsafe {
            let wide: Vec<u16> = r"C:\Windows\System32\nvml.dll".encode_utf16().chain(std::iter::once(0)).collect();
            let lib = match LoadLibraryW(windows_core::PCWSTR::from_raw(wide.as_ptr())) {
                Ok(lib) if !lib.is_invalid() => lib,
                _ => return state,
            };
            macro_rules! sym {
                ($name:literal, $ty:ty) => {
                    GetProcAddress(lib, windows_core::PCSTR::from_raw(concat!($name, "\0").as_ptr()))
                        .map(|p| std::mem::transmute::<*const c_void, $ty>(p as *const c_void))
                };
            }
            state.init = sym!("nvmlInit_v2", NvmlInitV2);
            state.shutdown = sym!("nvmlShutdown", NvmlShutdown);
            state.count = sym!("nvmlDeviceGetCount_v2", NvmlDeviceGetCountV2);
            state.handle = sym!("nvmlDeviceGetHandleByIndex_v2", NvmlDeviceGetHandleByIndexV2);
            state.energy = sym!("nvmlDeviceGetTotalEnergyConsumption", NvmlDeviceGetTotalEnergyConsumption);
            state.power = sym!("nvmlDeviceGetPowerUsage", NvmlDeviceGetPowerUsage);
            state.util = sym!("nvmlDeviceGetUtilizationRates", NvmlDeviceGetUtilizationRates);
            state.library = Some(lib);

            if let (Some(init), Some(count), Some(handle)) = (state.init, state.count, state.handle) {
                if init() == 0 {
                    let mut n = 0u32;
                    if count(&mut n) == 0 && n > 0 {
                        if handle(0, &mut state.device) == 0 {
                            state.present = true;
                            let mut mj = 0u64;
                            if let Some(energy) = state.energy {
                                if energy(state.device, &mut mj) == 0 {
                                    state.last_energy = Some((mj, Instant::now()));
                                }
                            }
                        }
                    }
                }
            }
        }
        if state.present {
            crate::debug_log("NVML connected: energy counter available");
        }
        state
    }

    /// True only when an NVIDIA GPU is present; not whether it is actively rendering.
    pub fn is_present(&self) -> bool {
        self.present
    }

    /// Polls GPU power (watts) and utilization (%). Returns `(watts, utilization, energy_based)`.
    pub fn poll(&mut self) -> (f64, u32, bool) {
        if !self.present || self.device.is_null() {
            return (0.0, 0, false);
        }
        let mut util = 0u32;
        unsafe {
            if let Some(f) = self.util {
                let mut u = NvmlUtilization { gpu: 0, memory: 0 };
                if f(self.device, &mut u) == 0 {
                    util = u.gpu;
                }
            }
        }
        if let Some(energy) = self.energy {
            let mut mj = 0u64;
            let now = Instant::now();
            unsafe {
                if energy(self.device, &mut mj) == 0 {
                    if let Some((old_mj, old_time)) = self.last_energy {
                        let dt = now.duration_since(old_time).as_secs_f64();
                        if dt > 0.001 {
                            let de = mj.wrapping_sub(old_mj);
                            let w = de as f64 / 1000.0 / dt;
                            if w.is_finite() && w >= 0.0 && w < 1000.0 {
                                self.last_power_w = w;
                                self.last_energy = Some((mj, now));
                                return (w, util, true);
                            }
                        }
                    }
                    self.last_energy = Some((mj, now));
                }
            }
        }

        unsafe {
            if let Some(power) = self.power {
                let mut mw = 0u32;
                if power(self.device, &mut mw) == 0 {
                    self.last_power_w = mw as f64 / 1000.0;
                    return (self.last_power_w, util, false);
                }
            }
        }
        (self.last_power_w, util, false)
    }
}

impl Drop for NvmlState {
    fn drop(&mut self) {
        unsafe {
            if let Some(shutdown) = self.shutdown { let _ = shutdown(); }
            if let Some(lib) = self.library { let _ = FreeLibrary(lib); }
        }
    }
}
