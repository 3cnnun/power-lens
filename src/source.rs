//! Windows reports supply adequacy, not the physical connector.
use windows::System::Power::{PowerManager, PowerSupplyStatus};
use windows::Win32::UI::Accessibility::*;
use windows::Win32::System::Com::*;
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


fn classify(online: bool, status: Option<PowerSupplyStatus>, hint: &str) -> ChargerKind {
    if !online { return ChargerKind::Auto; }
    let hint = hint.to_ascii_lowercase();
    if status == Some(PowerSupplyStatus::Inadequate)
        || ["慢速充电", "充电缓慢", "缓慢充电", "慢速充電", "充電緩慢", "slow usb charger", "充电速度慢", "slow charger", "charging slowly", "slow charging"]
            .iter().any(|word| hint.contains(word)) {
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
    poll_cooldown: u8,
    last_online: bool,
    last_kind: Option<ChargerKind>,
}

impl ChargerSource {
    unsafe fn find_icon() -> windows_core::Result<Option<IUIAutomationElement>> {
        let automation: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
        let taskbar = automation.ElementFromHandle(FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null())?)?;
        let condition = automation.CreatePropertyCondition(UIA_AutomationIdPropertyId,
            &windows::Win32::System::Variant::VARIANT::from("SystemTrayIcon"))?;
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

    pub fn detect(&mut self, online: bool) -> ChargerKind {
        if !online {
            self.retry = 0;
            self.poll_cooldown = 0;
            self.last_online = false;
            self.last_kind = Some(ChargerKind::Auto);
            return ChargerKind::Auto;
        }
        // Only run cross-process UIA query on plug-in transitions or every 15 ticks.
        if self.last_online && self.poll_cooldown > 0 {
            self.poll_cooldown -= 1;
            if let Some(kind) = self.last_kind {
                return kind;
            }
        }
        self.last_online = true;
        self.poll_cooldown = 15;
        let status = PowerManager::PowerSupplyStatus().ok();
        if self.icon.is_none() && self.retry == 0 {
            self.icon = unsafe { Self::find_icon() }.ok().flatten();
            self.retry = 4;
        }
        self.retry = self.retry.saturating_sub(1);
        let hint = self.icon.as_ref().and_then(|i| unsafe { i.CurrentName().ok() });
        if hint.is_none() { self.icon = None; }
        let kind = classify(online, status, &hint.unwrap_or_default().to_string());
        self.last_kind = Some(kind);
        kind
    }

    pub fn cached(&self, online: bool) -> ChargerKind {
        if !online {
            ChargerKind::Auto
        } else {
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
