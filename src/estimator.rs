//! Calibrated power-destination estimator.
//!
//! Measured anchors: battery charge/discharge power (whole-machine DC input on
//! battery), processor package / CPU / iGPU / NPU energy counters, and NVML
//! discrete-GPU power. The remaining platform + display baseline is learned
//! from real battery-discharge observations and persisted locally.

use std::fs;
use std::path::PathBuf;

use crate::sampler::{PowerMode, PowerSnapshot};

const REF_BRIGHTNESS: f64 = 56.0;
const DEFAULT_REST_REF_W: f64 = 10.8;
const DEFAULT_DISPLAY_SLOPE: f64 = 4.0;
const DISPLAY_FLOOR_W: f64 = 2.2;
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
            uncertainty_w: 2.4,
            calibrated: false,
            brightness: REF_BRIGHTNESS,
            display_slope: DEFAULT_DISPLAY_SLOPE,
        }
    }
}

pub struct PowerEstimator {
    rest_ref_w: f64,
    display_slope: f64,
    samples: u32,
    fit: Vec<(f64, f64)>, // (brightness_percent, observed_rest_without_dgpu)
    state_path: Option<PathBuf>,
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
                    if (4.0..=22.0).contains(&v) { rest_ref_w = v; }
                }
                if let Some(n) = lines.next().and_then(|s| s.trim().parse::<u32>().ok()) {
                    samples = n;
                }
                if let Some(v) = lines.next().and_then(|s| s.trim().parse::<f64>().ok()) {
                    if (1.0..=8.0).contains(&v) { display_slope = v; }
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
        Self { rest_ref_w, display_slope, samples, fit, state_path }
    }

    fn save(&self) {
        if let Some(path) = &self.state_path {
            let mut text = format!("{:.4}\n{}\n{:.4}\n", self.rest_ref_w, self.samples, self.display_slope);
            for (b, r) in &self.fit {
                text.push_str(&format!("{:.1} {:.3}\n", b, r));
            }
            let _ = fs::write(path, text);
        }
    }

    fn display_model(&self, brightness: f64) -> f64 {
        DISPLAY_FLOOR_W + self.display_slope * brightness.clamp(0.0, 100.0) / 100.0
    }

    fn fit_slope(&self) -> f64 {
        if self.fit.len() < 8 { return self.display_slope; }
        let n = self.fit.len() as f64;
        let mean_b = self.fit.iter().map(|(b, _)| b).sum::<f64>() / n;
        let mean_r = self.fit.iter().map(|(_, r)| r).sum::<f64>() / n;
        let cov = self.fit.iter().map(|(b, r)| (b - mean_b) * (r - mean_r)).sum::<f64>();
        let var = self.fit.iter().map(|(b, _)| (b - mean_b).powi(2)).sum::<f64>();
        if var < 200.0 { return self.display_slope; }
        // d(rest)/d(brightness/100) = 100 * cov / var; prior keeps the estimate stable.
        let measured = (100.0 * cov / var).clamp(1.5, 7.0);
        (0.65 * self.display_slope + 0.35 * measured).clamp(1.5, 7.0)
    }

    pub fn compute(&mut self, s: &PowerSnapshot) -> PowerEstimate {
        let brightness = s.brightness_percent.clamp(0.0, 100.0);
        let dgpu_active = s.dgpu_active;
        let dgpu_measured = dgpu_active && s.dgpu_measured_w >= 0.0;
        let dgpu_w = if dgpu_active {
            if dgpu_measured { s.dgpu_measured_w.max(0.0) } else { DGPU_IDLE_FALLBACK_W }
        } else { 0.0 };

        // Calibrate from real battery-discharge observations even when the dGPU is active,
        // provided its power was measured so we can subtract it cleanly.
        let can_calibrate = s.mode == PowerMode::Discharging
            && s.battery_available && s.chip_available
            && s.discharge_w > 4.0 && s.package_w > 0.5
            && (!dgpu_active || dgpu_measured);
        if can_calibrate {
            let observed_rest = s.discharge_w - s.package_w - dgpu_w;
            if (2.0..=35.0).contains(&observed_rest) {
                self.fit.push((brightness, observed_rest));
                if self.fit.len() > MAX_FIT_SAMPLES { self.fit.remove(0); }
                self.display_slope = self.fit_slope();
                let sample_ref = observed_rest - self.display_slope * (brightness - REF_BRIGHTNESS) / 100.0;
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
        let rest_unc = if self.samples >= 20 { 1.2 } else if calibrated { 1.8 } else { 2.4 };
        let display_model = self.display_model(brightness);
        let rest_model = (self.rest_ref_w + self.display_slope * (brightness - REF_BRIGHTNESS) / 100.0 + dgpu_w).max(2.0);

        let mut e = PowerEstimate::default();
        e.brightness = brightness;
        e.dgpu_active = dgpu_active;
        e.dgpu_measured = dgpu_measured;
        e.calibrated = calibrated;
        e.display_slope = self.display_slope;

        match s.mode {
            PowerMode::Charging | PowerMode::PluggedIdle => {
                let charge = s.charge_w.max(0.0);
                // Piecewise battery charging efficiency (higher mid-range efficiency).
                let efficiency = if charge > 50.0 { 0.950 } else if charge > 30.0 { 0.955 } else { 0.940 };
                let charge_branch = if charge > 0.05 { charge / efficiency } else { 0.0 };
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
                e.uncertainty_w = (rest_unc * rest_unc + (0.025 * charge).powi(2)
                    + if dgpu_active && !dgpu_measured { 1.5 } else { 0.0 }).sqrt();
            }
            PowerMode::Discharging | PowerMode::Hybrid => {
                let measured_rest = (s.discharge_w - s.package_w.max(0.0)).max(0.0);
                let model_sum = (display_model + dgpu_w + (rest_model - display_model).max(0.3)).max(0.1);
                let scale = if measured_rest > 0.05 { measured_rest / model_sum } else { 0.0 };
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

fn adaptive_alpha(watts: f64, tau: f64) -> f64 {
    // Treat W as a proxy for observation volume; low-power idle calibrates more slowly.
    (1.0 - (-(watts / 25.0 / tau).exp())).clamp(0.02, 0.25)
}
