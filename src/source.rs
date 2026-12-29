//! Charger source labeling.
//!
//! Windows desktop does not expose a public user-mode API for whether the
//! current supply is a barrel AC adapter or USB-C Power Delivery (UCSI's
//! user-mode test interface is disabled by default). Rather than falsely
//! calling every AC supply "PD", Power Lens defaults to the neutral label
//! "外接电源 / 原装适配器" and shows "USB-C PD" only when explicitly selected
//! by the user (or when a positive PD signal is available in future).

use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChargerKind {
    Auto,
    Barrel,
    UsbPd,
}

impl ChargerKind {
    pub fn is_pd(self) -> bool {
        self == ChargerKind::UsbPd
    }

    pub fn label(self) -> &'static str {
        match self {
            ChargerKind::UsbPd => "USB-C PD 适配器",
            ChargerKind::Barrel => "原装电源适配器",
            ChargerKind::Auto => "外接电源适配器",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            ChargerKind::UsbPd => "PD",
            ChargerKind::Barrel => "原装适配器",
            ChargerKind::Auto => "外接电源",
        }
    }
}

pub struct ChargerSource {
    kind: Mutex<ChargerKind>,
    path: Option<PathBuf>,
}

impl ChargerSource {
    pub fn new() -> Self {
        let mut kind = ChargerKind::Auto;
        let path = std::env::var_os("LOCALAPPDATA").map(|local| {
            let dir = PathBuf::from(local).join("PowerLens");
            let path = dir.join("charger_mode.txt");
            if let Ok(text) = fs::read_to_string(&path) {
                kind = match text.trim().to_ascii_lowercase().as_str() {
                    "pd" | "usbpd" | "usb-c-pd" => ChargerKind::UsbPd,
                    "barrel" | "ac" | "adapter" => ChargerKind::Barrel,
                    _ => ChargerKind::Auto,
                };
            }
            let _ = fs::create_dir_all(&dir);
            path
        });
        Self { kind: Mutex::new(kind), path }
    }

    pub fn get(&self) -> ChargerKind {
        *self.kind.lock().unwrap()
    }

    pub fn set(&self, kind: ChargerKind) {
        *self.kind.lock().unwrap() = kind;
        if let Some(path) = &self.path {
            let value = match kind {
                ChargerKind::UsbPd => "usb-c-pd",
                ChargerKind::Barrel => "barrel",
                ChargerKind::Auto => "auto",
            };
            let _ = fs::write(path, value);
        }
    }
}
