//! Multi-signal charger type detection (USB-C PD vs original AC adapter).
//!
//! Priority:
//! 1. Windows WinRT `PowerManager::PowerSupplyStatus()` (microseconds, zero IPC):
//!    - `Inadequate` immediately identifies constrained/USB-C PD charging (the same
//!      signal that triggers Windows' "slow charger / PD" notification).
//! 2. Throttled Taskbar Battery UIA tooltip fallback (only queried when AC is online
//!    and `PowerSupplyStatus` isn't already `Inadequate`), catching localized slow-charger
//!    or USB-C hints on OEM firmware.

use windows::System::Power::{PowerManager, PowerSupplyStatus};
use windows::Win32::System::Com::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::FindWindowW;
use windows_core::{w, PCWSTR};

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
            ChargerKind::UsbPd => "USB-C PD 充电器",
            ChargerKind::Barrel => "原装电源适配器",
            ChargerKind::Auto => "外接电源适配器",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            ChargerKind::UsbPd => "USB-C PD",
            ChargerKind::Barrel => "原装电源",
            ChargerKind::Auto => "外接电源",
        }
    }
}

fn classify(online: bool, status: Option<PowerSupplyStatus>, hint: &str) -> ChargerKind {
    if !online {
        return ChargerKind::Auto;
    }
    let hint = hint.to_ascii_lowercase();
    if status == Some(PowerSupplyStatus::Inadequate)
        || [
            "慢速充电",
            "充电缓慢",
            "缓慢充电",
            "慢速充電",
            "充電緩慢",
            "弱充电",
            "低功率充电",
            "usb-c",
            "slow usb charger",
            "充电速度慢",
            "slow charger",
            "charging slowly",
            "slow charging",
        ]
        .iter()
        .any(|word| hint.contains(word))
    {
        ChargerKind::UsbPd
    } else if status == Some(PowerSupplyStatus::Adequate) {
        ChargerKind::Barrel
    } else {
        ChargerKind::Auto
    }
}

// Cache only the shell's battery icon and last result to avoid 1 Hz UIA IPC.
#[derive(Default)]
pub struct ChargerSource {
    icon: Option<IUIAutomationElement>,
    retry: u8,
    uia_cooldown: u8,
    last_online: bool,
    last_kind: Option<ChargerKind>,
    last_signal: &'static str,
}

impl ChargerSource {
    unsafe fn find_icon() -> windows_core::Result<Option<IUIAutomationElement>> {
        let automation: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
        let taskbar = automation.ElementFromHandle(FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null())?)?;
        let condition = automation.CreatePropertyCondition(
            UIA_AutomationIdPropertyId,
            &windows::Win32::System::Variant::VARIANT::from("SystemTrayIcon"),
        )?;
        let icons = taskbar.FindAll(TreeScope_Descendants, &condition)?;
        for i in 0..icons.Length()? {
            let icon = icons.GetElement(i)?;
            let name = icon.CurrentName()?.to_string().to_ascii_lowercase();
            if name.contains("电池") || name.contains("battery") || name.starts_with("电源 ") {
                return Ok(Some(icon));
            }
        }
        Ok(None)
    }

    /// Force immediate re-check (e.g. on `WM_POWERBROADCAST` AC plug/unplug).
    pub fn invalidate(&mut self) {
        self.uia_cooldown = 0;
    }

    pub fn signal_label(&self) -> &'static str {
        if self.last_signal.is_empty() {
            "自动检测"
        } else {
            self.last_signal
        }
    }

    pub fn detect(&mut self, online: bool) -> ChargerKind {
        if !online {
            self.retry = 0;
            self.uia_cooldown = 0;
            self.last_online = false;
            self.last_kind = Some(ChargerKind::Auto);
            self.last_signal = "电池供电";
            return ChargerKind::Auto;
        }

        // Fast zero-IPC WinRT check every active tick so PD plug-in is recognized immediately!
        let status = PowerManager::PowerSupplyStatus().ok();
        if status == Some(PowerSupplyStatus::Inadequate) {
            self.last_online = true;
            self.last_kind = Some(ChargerKind::UsbPd);
            self.last_signal = "WinRT 弱供电/PD 信号";
            return ChargerKind::UsbPd;
        }

        // If AC was already online and we're in cooldown, reuse the cached UIA result while
        // still honoring any immediate WinRT PowerSupplyStatus transition above.
        if self.last_online && self.uia_cooldown > 0 {
            self.uia_cooldown -= 1;
            if let Some(kind) = self.last_kind {
                return kind;
            }
        }

        self.last_online = true;
        self.uia_cooldown = 15;

        if self.icon.is_none() && self.retry == 0 {
            self.icon = unsafe { Self::find_icon() }.ok().flatten();
            self.retry = 4;
        }
        self.retry = self.retry.saturating_sub(1);
        let hint = self.icon.as_ref().and_then(|i| unsafe { i.CurrentName().ok() });
        if hint.is_none() {
            self.icon = None;
        }
        let hint_str = hint.unwrap_or_default().to_string();
        let kind = classify(online, status, &hint_str);
        self.last_signal = match kind {
            ChargerKind::UsbPd => "系统托盘 PD/慢充提示",
            ChargerKind::Barrel => "WinRT 供电充足",
            ChargerKind::Auto => "外接供电",
        };
        self.last_kind = Some(kind);
        kind
    }

    pub fn cached(&self, online: bool) -> ChargerKind {
        if !online {
            ChargerKind::Auto
        } else {
            // Fast WinRT check is safe even in background if status is Inadequate.
            if PowerManager::PowerSupplyStatus().ok() == Some(PowerSupplyStatus::Inadequate) {
                return ChargerKind::UsbPd;
            }
            self.last_kind.unwrap_or(ChargerKind::Auto)
        }
    }
}

#[test]
fn source_transitions() {
    let ok = Some(PowerSupplyStatus::Adequate);
    assert_eq!(classify(true, ok, "慢速充电器"), ChargerKind::UsbPd);
    assert_eq!(classify(true, Some(PowerSupplyStatus::Inadequate), ""), ChargerKind::UsbPd);
    assert_eq!(classify(false, ok, "Slow charger"), ChargerKind::Auto);
    assert_eq!(classify(true, ok, "已充满"), ChargerKind::Barrel);
    assert_eq!(classify(true, None, ""), ChargerKind::Auto);
}
