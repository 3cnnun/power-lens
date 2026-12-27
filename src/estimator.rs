//! Calibrated power-destination estimator for the ASUS TX Air FA401KM.
//!
//! Measured anchors:
//! - battery discharge power is whole-machine DC input on battery;
//! - subtracting measured APU power gives an observed "rest of system" value.
//! That observation calibrates the non-APU baseline used while charging, when
//! Windows exposes no whole-machine input telemetry. Display brightness is read
//! from WmiMonitorBrightness and only its deviation from the calibration
//! brightness is modelled. Charger conversion loss uses a conservative 94%
//! efficiency for the battery branch.

use std::fs;
use std::path::PathBuf;

use crate::sampler::{PowerMode, PowerSnapshot};

const REF_BRIGHTNESS: f64 = 56.0;
const DEFAULT_REST_REF_W: f64 = 10.8;
const DISPLAY_FLOOR_W: f64 = 2.2;
const DISPLAY_SLOPE_W_PER_100: f64 = 4.0;
const CHARGER_EFFICIENCY: f64 = 0.94;
const DGPU_IDLE_FALLBACK_W: f64 = 3.5;
const EWMA_ALPHA: f64 = 0.06;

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
    pub uncertainty_w: f64,
    pub calibrated: bool,
    pub brightness: f64,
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
            uncertainty_w: 2.4,
            calibrated: false,
            brightness: REF_BRIGHTNESS,
        }
    }
}

pub struct PowerEstimator {
    rest_ref_w: f64,
    samples: u32,
    state_path: Option<PathBuf>,
}

impl PowerEstimator {
    pub fn new() -> Self {
        let mut state_path = None;
        let mut rest_ref_w = DEFAULT_REST_REF_W;
        let mut samples = 0u32;
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            let dir = PathBuf::from(local).join("PowerLens");
            let path = dir.join("estimator_state.txt");
            if let Ok(text) = fs::read_to_string(&path) {
                let mut lines = text.lines();
                if let Some(value) = lines.next().and_then(|s| s.trim().parse::<f64>().ok()) {
                    if (4.0..=22.0).contains(&value) {
                        rest_ref_w = value;
                    }
                }
                if let Some(count) = lines.next().and_then(|s| s.trim().parse::<u32>().ok()) {
                    samples = count;
                }
            }
            let _ = fs::create_dir_all(&dir);
            state_path = Some(path);
        }
        Self { rest_ref_w, samples, state_path }
    }

    fn save(&self) {
        if let Some(path) = &self.state_path {
            let _ = fs::write(path, format!("{:.4}\n{}\n", self.rest_ref_w, self.samples));
        }
    }

    fn display_model(brightness: f64) -> f64 {
        DISPLAY_FLOOR_W + DISPLAY_SLOPE_W_PER_100 * brightness.clamp(0.0, 100.0) / 100.0
    }

    pub fn compute(&mut self, s: &PowerSnapshot) -> PowerEstimate {
        let brightness = s.brightness_percent.clamp(0.0, 100.0);
        let dgpu_active = s.dgpu_active;
        let dgpu_measured = dgpu_active && s.dgpu_measured_w >= 0.0;
        let dgpu_w = if dgpu_active {
            if dgpu_measured { s.dgpu_measured_w.max(0.0) } else { DGPU_IDLE_FALLBACK_W }
        } else { 0.0 };

        // Self-calibrate the non-APU baseline from real whole-machine battery discharge.
        if s.mode == PowerMode::Discharging && s.battery_available && s.chip_available && !dgpu_active
            && s.discharge_w > 4.0 && s.package_w > 0.5
        {
            let observed_rest = s.discharge_w - s.package_w;
            if (2.0..=30.0).contains(&observed_rest) {
                let sample_ref = observed_rest - DISPLAY_SLOPE_W_PER_100 * (brightness - REF_BRIGHTNESS) / 100.0;
                if self.samples == 0 {
                    self.rest_ref_w = sample_ref.clamp(4.0, 22.0);
                } else {
                    self.rest_ref_w += EWMA_ALPHA * (sample_ref.clamp(4.0, 22.0) - self.rest_ref_w);
                }
                self.samples = self.samples.saturating_add(1);
                self.save();
            }
        }

        let calibrated = self.samples >= 4;
        let rest_unc = if self.samples >= 20 { 1.2 } else if calibrated { 1.8 } else { 2.4 };
        let display_model = Self::display_model(brightness);
        let rest_model = (self.rest_ref_w + DISPLAY_SLOPE_W_PER_100 * (brightness - REF_BRIGHTNESS) / 100.0 + dgpu_w).max(2.0);

        let mut e = PowerEstimate::default();
        e.brightness = brightness;
        e.dgpu_active = dgpu_active;
        e.dgpu_measured = dgpu_measured;
        e.calibrated = calibrated;

        match s.mode {
            PowerMode::Charging | PowerMode::PluggedIdle => {
                let charge = s.charge_w.max(0.0);
                let charge_branch = if charge > 0.05 { charge / CHARGER_EFFICIENCY } else { 0.0 };
                let charge_loss = (charge_branch - charge).max(0.0);
                e.rest_w = rest_model;
                e.display_w = display_model.min(e.rest_w);
                e.dgpu_w = dgpu_w;
                e.platform_w = (e.rest_w - e.display_w - dgpu_w).max(0.3);
                e.system_load_w = s.package_w.max(0.0) + e.rest_w;
                e.charge_branch_w = charge_branch;
                e.charge_loss_w = charge_loss;
                e.adapter_output_w = e.system_load_w + charge_branch;
                e.uncertainty_w = (rest_unc * rest_unc + (0.025 * charge).powi(2) + if dgpu_active && !dgpu_measured { 1.5 } else { 0.0 }).sqrt();
            }
            PowerMode::Discharging | PowerMode::Hybrid => {
                // On battery the total rest is a measured difference; split it using model weights.
                let measured_rest = (s.discharge_w - s.package_w.max(0.0)).max(0.0);
                let model_sum = (display_model + dgpu_w + (rest_model - display_model).max(0.3)).max(0.1);
                let scale = if measured_rest > 0.05 { measured_rest / model_sum } else { 0.0 };
                e.rest_w = measured_rest;
                e.display_w = display_model * scale;
                e.dgpu_w = dgpu_w * scale;
                e.platform_w = (measured_rest - e.display_w - e.dgpu_w).max(0.0);
                e.system_load_w = s.discharge_w;
                e.charge_branch_w = 0.0;
                e.charge_loss_w = 0.0;
                e.adapter_output_w = 0.0;
                e.uncertainty_w = 0.0;
            }
            PowerMode::Unknown => {}
        }
        e
    }
}
