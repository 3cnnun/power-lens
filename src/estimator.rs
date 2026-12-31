//! Calibrated power-destination estimator.
//!
//! Measured anchors:
//! - Native `BATTERY0` IOCTL charge/discharge power (whole-machine DC input on battery)
//! - Native EMI V2 processor package / CPU / iGPU / NPU (+ derived SoC/uncore)
//! - Direct NVML discrete-GPU power and utilization
//! - Display brightness (`WmiMonitorBrightness`) + live refresh rate (`EnumDisplaySettingsW`)
//!
//! Improvements in v4.1+:
//! - Refresh-rate aware display power model (60 Hz vs 120–165 Hz TCON delta)
//! - Load-coupled VRM + fan + DRAM power scaling relative to silicon load
//! - Smooth continuous charging efficiency curve (modeling buck-boost quiescent + I²R losses
//!   and USB-C PD conversion overhead without discontinuous jumps)
//! - Spike-resistant battery calibration (skips mode-transition transients & sharp package jumps)

use std::fs;
use std::path::PathBuf;

use crate::sampler::{PowerMode, PowerSnapshot};
use crate::source::ChargerKind;

const REF_BRIGHTNESS: f64 = 56.0;
const REF_REFRESH_HZ: f64 = 165.0;
const REF_SILICON_W: f64 = 12.0;
const DEFAULT_REST_REF_W: f64 = 10.6;
const DEFAULT_DISPLAY_SLOPE: f64 = 4.0;
const DISPLAY_FLOOR_W: f64 = 2.0;
const DGPU_IDLE_FALLBACK_W: f64 = 3.5;
const EWMA_TAU_S: f64 = 12.0;
const MAX_FIT_SAMPLES: usize = 48;

#[derive(Clone, Debug)]
pub struct PowerEstimate {
    pub rest_w: f64,
    pub display_w: f64,
    pub platform_w: f64,
    pub dgpu_w: f64,
    pub dgpu_measured: bool,
    pub dgpu_active: bool,
    pub system_load_w: f64,
    pub adapter_output_w: f64,
    pub charge_branch_w: f64,
    pub charge_loss_w: f64,
    pub charge_efficiency: f64,
    pub uncertainty_w: f64,
    pub calibrated: bool,
    pub brightness: f64,
    pub refresh_hz: f64,
    pub display_slope: f64,
}

impl Default for PowerEstimate {
    fn default() -> Self {
        Self {
            rest_w: 0.0,
            display_w: 0.0,
            platform_w: 0.0,
            dgpu_w: 0.0,
            dgpu_measured: false,
            dgpu_active: false,
            system_load_w: 0.0,
            adapter_output_w: 0.0,
            charge_branch_w: 0.0,
            charge_loss_w: 0.0,
            charge_efficiency: 0.94,
            uncertainty_w: 2.2,
            calibrated: false,
            brightness: REF_BRIGHTNESS,
            refresh_hz: REF_REFRESH_HZ,
            display_slope: DEFAULT_DISPLAY_SLOPE,
        }
    }
}

pub struct PowerEstimator {
    rest_ref_w: f64,
    display_slope: f64,
    samples: u32,
    fit: Vec<(f64, f64)>, // (brightness_percent, normalized_observed_rest)
    state_path: Option<PathBuf>,
    last_mode: PowerMode,
    mode_stable_ticks: u32,
    last_package_w: f64,
}

impl PowerEstimator {
    pub fn new() -> Self {
        let mut state_path = None;
        let mut rest_ref_w = DEFAULT_REST_REF_W;
        let mut display_slope = DEFAULT_DISPLAY_SLOPE;
        let mut samples = 0u32;
        let mut fit = Vec::new();
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            let dir = PathBuf::from(local).join("PowerLens");
            let path = dir.join("estimator_state.txt");
            if let Ok(text) = fs::read_to_string(&path) {
                let mut lines = text.lines();
                if let Some(v) = lines.next().and_then(|s| s.trim().parse::<f64>().ok()) {
                    if (4.0..=22.0).contains(&v) {
                        rest_ref_w = v;
                    }
                }
                if let Some(n) = lines.next().and_then(|s| s.trim().parse::<u32>().ok()) {
                    samples = n;
                }
                if let Some(v) = lines.next().and_then(|s| s.trim().parse::<f64>().ok()) {
                    if (1.0..=8.0).contains(&v) {
                        display_slope = v;
                    }
                }
                for line in lines.skip(3) {
                    let parts: Vec<&str> = line.split_whitespace().collect();
                    if parts.len() == 2 {
                        if let (Ok(b), Ok(r)) = (parts[0].parse::<f64>(), parts[1].parse::<f64>()) {
                            fit.push((b, r));
                        }
                    }
                }
            }
            let _ = fs::create_dir_all(&dir);
            state_path = Some(path);
        }
        Self {
            rest_ref_w,
            display_slope,
            samples,
            fit,
            state_path,
            last_mode: PowerMode::Unknown,
            mode_stable_ticks: 0,
            last_package_w: 0.0,
        }
    }

    fn save(&self) {
        if let Some(path) = &self.state_path {
            let mut text = format!(
                "{:.4}\n{}\n{:.4}\n",
                self.rest_ref_w, self.samples, self.display_slope
            );
            for (b, r) in &self.fit {
                text.push_str(&format!("{:.1} {:.3}\n", b, r));
            }
            let _ = fs::write(path, text);
        }
    }

    /// Refresh-rate delta (relative to 60 Hz baseline).
    fn refresh_delta_w(refresh_hz: f64) -> f64 {
        let hz = refresh_hz.clamp(48.0, 240.0);
        ((hz - 60.0) / 105.0).clamp(0.0, 1.5) * 1.15
    }

    /// Load-coupled VRM conversion + cooling fan + DRAM delta relative to reference silicon load.
    fn load_coupled_delta_w(silicon_w: f64) -> f64 {
        let vrm_dram = (silicon_w - REF_SILICON_W) * 0.075;
        let fan_extra = if silicon_w > 24.0 {
            ((silicon_w - 24.0) * 0.045).min(2.4)
        } else {
            0.0
        };
        (vrm_dram + fan_extra).clamp(-0.6, 5.8)
    }

    fn display_model(&self, brightness: f64, refresh_hz: f64) -> f64 {
        DISPLAY_FLOOR_W
            + self.display_slope * brightness.clamp(0.0, 100.0) / 100.0
            + Self::refresh_delta_w(refresh_hz)
    }

    fn fit_slope(&self) -> f64 {
        if self.fit.len() < 8 {
            return self.display_slope;
        }
        let n = self.fit.len() as f64;
        let mean_b = self.fit.iter().map(|(b, _)| b).sum::<f64>() / n;
        let mean_r = self.fit.iter().map(|(_, r)| r).sum::<f64>() / n;
        let cov = self
            .fit
            .iter()
            .map(|(b, r)| (b - mean_b) * (r - mean_r))
            .sum::<f64>();
        let var = self.fit.iter().map(|(b, _)| (b - mean_b).powi(2)).sum::<f64>();
        if var < 200.0 {
            return self.display_slope;
        }
        let measured = (100.0 * cov / var).clamp(1.5, 7.0);
        (0.65 * self.display_slope + 0.35 * measured).clamp(1.5, 7.0)
    }

    pub fn compute(&mut self, s: &PowerSnapshot) -> PowerEstimate {
        if s.mode == self.last_mode {
            self.mode_stable_ticks = self.mode_stable_ticks.saturating_add(1);
        } else {
            self.last_mode = s.mode;
            self.mode_stable_ticks = 0;
        }
        let pkg_jump = (s.package_w - self.last_package_w).abs();
        self.last_package_w = s.package_w;

        let brightness = s.brightness_percent.clamp(0.0, 100.0);
        let refresh_hz = if s.refresh_hz >= 40.0 {
            s.refresh_hz
        } else {
            REF_REFRESH_HZ
        };
        let dgpu_active = s.dgpu_active;
        let dgpu_measured = dgpu_active && s.dgpu_measured_w >= 0.0;
        let dgpu_w = if dgpu_active {
            if dgpu_measured {
                s.dgpu_measured_w.max(0.0)
            } else {
                DGPU_IDLE_FALLBACK_W
            }
        } else {
            0.0
        };

        let silicon_w = s.package_w.max(0.0) + dgpu_w;
        let refresh_offset = Self::refresh_delta_w(refresh_hz) - Self::refresh_delta_w(REF_REFRESH_HZ);
        let load_offset = Self::load_coupled_delta_w(silicon_w);

        // Spike-resistant battery self-calibration: wait 3 ticks after mode change and skip sharp
        // package power transients so EC/EMI 1-second phase skew never biases the baseline.
        let can_calibrate = s.mode == PowerMode::Discharging
            && self.mode_stable_ticks >= 3
            && pkg_jump < 8.0
            && s.battery_available
            && s.chip_available
            && s.discharge_w > 4.0
            && s.package_w > 0.5
            && (!dgpu_active || dgpu_measured);
        if can_calibrate {
            let observed_rest = s.discharge_w - s.package_w - dgpu_w;
            if (2.0..=35.0).contains(&observed_rest) {
                let normalized_rest = (observed_rest - refresh_offset - load_offset).clamp(2.0, 32.0);
                self.fit.push((brightness, normalized_rest));
                if self.fit.len() > MAX_FIT_SAMPLES {
                    self.fit.remove(0);
                }
                self.display_slope = self.fit_slope();
                let sample_ref = normalized_rest
                    - self.display_slope * (brightness - REF_BRIGHTNESS) / 100.0;
                let sample_ref = sample_ref.clamp(4.0, 22.0);
                let alpha = adaptive_alpha(s.discharge_w, EWMA_TAU_S);
                if self.samples == 0 {
                    self.rest_ref_w = sample_ref;
                } else {
                    self.rest_ref_w += alpha * (sample_ref - self.rest_ref_w);
                }
                self.samples = self.samples.saturating_add(1);
                self.save();
            }
        }

        let calibrated = self.samples >= 4;
        let rest_unc = if self.samples >= 20 {
            1.1
        } else if calibrated {
            1.6
        } else {
            2.2
        };
        let display_model = self.display_model(brightness, refresh_hz);
        let rest_model = (self.rest_ref_w
            + self.display_slope * (brightness - REF_BRIGHTNESS) / 100.0
            + refresh_offset
            + load_offset
            + dgpu_w)
            .max(2.0);

        let mut e = PowerEstimate::default();
        e.brightness = brightness;
        e.refresh_hz = refresh_hz;
        e.dgpu_active = dgpu_active;
        e.dgpu_measured = dgpu_measured;
        e.calibrated = calibrated;
        e.display_slope = self.display_slope;

        match s.mode {
            PowerMode::Charging | PowerMode::PluggedIdle => {
                let charge = s.charge_w.max(0.0);
                let efficiency = smooth_charge_efficiency(charge, s.charger);
                let charge_branch = if charge > 0.05 {
                    charge / efficiency
                } else {
                    0.0
                };
                let charge_loss = (charge_branch - charge).max(0.0);
                e.rest_w = rest_model;
                e.display_w = display_model.min(e.rest_w);
                e.dgpu_w = dgpu_w;
                e.platform_w = (e.rest_w - e.display_w - dgpu_w).max(0.3);
                e.system_load_w = s.package_w.max(0.0) + e.rest_w;
                e.charge_branch_w = charge_branch;
                e.charge_loss_w = charge_loss;
                e.charge_efficiency = efficiency;
                e.adapter_output_w = e.system_load_w + charge_branch;
                e.uncertainty_w = (rest_unc * rest_unc
                    + (0.022 * charge).powi(2)
                    + if dgpu_active && !dgpu_measured { 1.5 } else { 0.0 })
                    .sqrt();
            }
            PowerMode::Discharging | PowerMode::Hybrid => {
                let measured_rest = (s.discharge_w - s.package_w.max(0.0)).max(0.0);
                let model_platform = (rest_model - display_model - dgpu_w).max(0.4);
                let model_sum = (display_model + dgpu_w + model_platform).max(0.1);
                let scale = if measured_rest > 0.05 {
                    measured_rest / model_sum
                } else {
                    0.0
                };
                e.rest_w = measured_rest;
                e.display_w = display_model * scale;
                e.dgpu_w = dgpu_w * scale;
                e.platform_w = (measured_rest - e.display_w - e.dgpu_w).max(0.0);
                e.system_load_w = s.discharge_w;
                e.uncertainty_w = 0.0;
            }
            PowerMode::Unknown => {}
        }
        e
    }
}

/// Smooth continuous battery charging efficiency model:
/// Accounts for buck-boost controller quiescent loss (~0.42 W at low trickle charge),
/// slight I²R droop above 55 W, and ~0.8% extra buck-boost overhead on 20V USB-C PD.
pub fn smooth_charge_efficiency(charge_w: f64, charger: ChargerKind) -> f64 {
    if charge_w <= 0.05 {
        return 0.94;
    }
    let pd_penalty = if charger.is_pd() { 0.008 } else { 0.0 };
    let quiescent_loss = 0.42;
    let resistive_loss = 0.00028 * charge_w * charge_w;
    let base_switching = 0.036 * charge_w;
    let eff = charge_w / (charge_w + quiescent_loss + base_switching + resistive_loss);
    (eff - pd_penalty).clamp(0.84, 0.958)
}

fn adaptive_alpha(watts: f64, tau: f64) -> f64 {
    (1.0 - (-(watts / 25.0 / tau).exp())).clamp(0.02, 0.25)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn charge_efficiency_is_smooth_and_bounded() {
        let low = smooth_charge_efficiency(3.0, ChargerKind::Barrel);
        let mid = smooth_charge_efficiency(35.0, ChargerKind::Barrel);
        let high = smooth_charge_efficiency(80.0, ChargerKind::Barrel);
        let mid_pd = smooth_charge_efficiency(35.0, ChargerKind::UsbPd);
        assert!(low < mid);
        assert!(mid > high);
        assert!(mid_pd < mid);
        assert!((0.84..=0.96).contains(&low));
        assert!((0.84..=0.96).contains(&mid));
    }
}
