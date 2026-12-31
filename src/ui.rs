use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};

use naui_winui3::Microsoft::UI::Dispatching::{DispatcherQueue, DispatcherQueueTimer};
use naui_winui3::Microsoft::UI::Xaml::Controls::Primitives::ToggleButton;
use naui_winui3::Microsoft::UI::Xaml::Controls::{Border, Button, FontIcon, Grid, TextBlock, ToggleSwitch};
use naui_winui3::Microsoft::UI::Xaml::Media::SolidColorBrush;
use naui_winui3::Microsoft::UI::Xaml::{ElementTheme, FrameworkElement, RoutedEventHandler, UIElement, Visibility};
use windows::Foundation::{TimeSpan, TypedEventHandler};
use windows_core::{HSTRING, Interface};

use crate::sampler::{EcoPolicy, PowerMode, PowerSampler, PowerSnapshot};
use crate::theme::{
    argb, format_duration_hours, load_color_for, load_pref, load_tier_label, save_pref,
    FestiveKind, ThemeId, ThemePalette,
};

pub const SHELL_XAML: &str = include_str!("shell.xaml");
const WAVE_BARS: usize = 32;
const SNOW_COUNT: usize = 16;

/// Exact Bézier path helpers matching the 320×340 canvas in shell.xaml.
fn point_input(p: f32) -> (f32, f32) {
    (p * 84.0, 170.0)
}

fn point_charge(p: f32) -> (f32, f32) {
    if p >= 0.68 {
        return (224.0 + (p - 0.68) / 0.32 * 96.0, 54.0);
    }
    let t = p / 0.68;
    let q = 1.0 - t;
    let x = 84.0 * q * q * q + 3.0 * 156.0 * q * q * t + 3.0 * 132.0 * q * t * t + 224.0 * t * t * t;
    let y = 170.0 * q * q * q + 3.0 * 170.0 * q * q * t + 3.0 * 54.0 * q * t * t + 54.0 * t * t * t;
    (x, y)
}

fn point_package(p: f32) -> (f32, f32) {
    (84.0 + p * 236.0, 170.0)
}

fn point_rest(p: f32) -> (f32, f32) {
    if p >= 0.68 {
        return (224.0 + (p - 0.68) / 0.32 * 96.0, 276.0);
    }
    let t = p / 0.68;
    let q = 1.0 - t;
    let x = 84.0 * q * q * q + 3.0 * 156.0 * q * q * t + 3.0 * 132.0 * q * t * t + 224.0 * t * t * t;
    let y = 170.0 * q * q * q + 3.0 * 170.0 * q * q * t + 3.0 * 276.0 * q * t * t + 276.0 * t * t * t;
    (x, y)
}

/// Deterministic snowflake parameters (base_x, phase_y, fall_speed, sway_amp, sway_freq).
const SNOW_SPEC: [(f32, f32, f32, f32, f32); SNOW_COUNT] = [
    (48.0, 0.06, 26.0, 18.0, 0.65),
    (118.0, 0.42, 19.0, 14.0, 0.50),
    (190.0, 0.78, 24.0, 22.0, 0.58),
    (264.0, 0.21, 17.0, 12.0, 0.72),
    (342.0, 0.55, 29.0, 24.0, 0.46),
    (418.0, 0.88, 21.0, 15.0, 0.64),
    (496.0, 0.14, 18.0, 13.0, 0.70),
    (568.0, 0.63, 25.0, 20.0, 0.52),
    (640.0, 0.31, 22.0, 16.0, 0.61),
    (714.0, 0.74, 19.5, 14.0, 0.68),
    (786.0, 0.09, 27.5, 23.0, 0.48),
    (852.0, 0.49, 16.5, 11.0, 0.75),
    (920.0, 0.83, 23.0, 19.0, 0.56),
    (978.0, 0.27, 20.5, 15.0, 0.62),
    (1028.0, 0.66, 25.5, 21.0, 0.51),
    (1068.0, 0.38, 18.5, 13.0, 0.67),
];

#[derive(Default)]
struct FlowRates {
    input_w: f32,
    charge_w: f32,
    package_w: f32,
    rest_w: f32,
    discharging: bool,
    christmas_snow: bool,
}

struct CachedBrushes {
    // Dark Morandi waveform brushes
    d_teal_soft: SolidColorBrush,
    d_blue_soft: SolidColorBrush,
    d_amber_soft: SolidColorBrush,
    d_coral_soft: SolidColorBrush,
    d_teal_core: SolidColorBrush,
    d_blue_core: SolidColorBrush,
    d_amber_core: SolidColorBrush,
    d_coral_core: SolidColorBrush,
    d_muted_bar: SolidColorBrush,
    // Light Morandi waveform brushes
    l_teal_soft: SolidColorBrush,
    l_blue_soft: SolidColorBrush,
    l_amber_soft: SolidColorBrush,
    l_coral_soft: SolidColorBrush,
    l_teal_core: SolidColorBrush,
    l_blue_core: SolidColorBrush,
    l_amber_core: SolidColorBrush,
    l_coral_core: SolidColorBrush,
    l_muted_bar: SolidColorBrush,
}

impl CachedBrushes {
    fn new() -> windows_core::Result<Self> {
        Ok(Self {
            d_teal_soft: make_brush(0x5A75BFA8)?,
            d_blue_soft: make_brush(0x5A7EA9CA)?,
            d_amber_soft: make_brush(0x66DCA15D)?,
            d_coral_soft: make_brush(0x66D87E88)?,
            d_teal_core: make_brush(0xE075BFA8)?,
            d_blue_core: make_brush(0xE09EC0DC)?,
            d_amber_core: make_brush(0xE0E5B376)?,
            d_coral_core: make_brush(0xE0E0929B)?,
            d_muted_bar: make_brush(0x268899AA)?,

            l_teal_soft: make_brush(0x583E8E7B)?,
            l_blue_soft: make_brush(0x5847789E)?,
            l_amber_soft: make_brush(0x64C27E3A)?,
            l_coral_soft: make_brush(0x64C45C66)?,
            l_teal_core: make_brush(0xD83E8E7B)?,
            l_blue_core: make_brush(0xD847789E)?,
            l_amber_core: make_brush(0xD8C27E3A)?,
            l_coral_core: make_brush(0xD8C45C66)?,
            l_muted_bar: make_brush(0x30A0988C)?,
        })
    }

    fn total_for(&self, watts: f32, light: bool) -> &SolidColorBrush {
        if light {
            if watts < 15.0 { &self.l_teal_soft }
            else if watts < 35.0 { &self.l_blue_soft }
            else if watts < 60.0 { &self.l_amber_soft }
            else { &self.l_coral_soft }
        } else if watts < 15.0 { &self.d_teal_soft }
        else if watts < 35.0 { &self.d_blue_soft }
        else if watts < 60.0 { &self.d_amber_soft }
        else { &self.d_coral_soft }
    }

    fn pkg_for(&self, watts: f32, light: bool) -> &SolidColorBrush {
        if light {
            if watts < 15.0 { &self.l_teal_core }
            else if watts < 35.0 { &self.l_blue_core }
            else if watts < 60.0 { &self.l_amber_core }
            else { &self.l_coral_core }
        } else if watts < 15.0 { &self.d_teal_core }
        else if watts < 35.0 { &self.d_blue_core }
        else if watts < 60.0 { &self.d_amber_core }
        else { &self.d_coral_core }
    }

    fn muted(&self, light: bool) -> &SolidColorBrush {
        if light { &self.l_muted_bar } else { &self.d_muted_bar }
    }
}

pub fn make_brush(color: u32) -> windows_core::Result<SolidColorBrush> {
    let b = SolidColorBrush::new()?;
    b.SetColor(argb(color))?;
    Ok(b)
}

pub fn set_border_bg(border: &Border, color: u32) {
    if let Ok(b) = make_brush(color) {
        let _ = border.SetBackground(&b);
    }
}

pub fn set_border_stroke(border: &Border, color: u32) {
    if let Ok(b) = make_brush(color) {
        let _ = border.SetBorderBrush(&b);
    }
}

pub fn set_text_color(tb: &TextBlock, color: u32) {
    if let Ok(b) = make_brush(color) {
        let _ = tb.SetForeground(&b);
    }
}

pub fn set_icon_color(icon: &FontIcon, color: u32) {
    if let Ok(b) = make_brush(color) {
        let _ = icon.SetForeground(&b);
    }
}

pub fn set_button_style(btn: &Button, bg: u32, border: u32) {
    if let Ok(b) = make_brush(bg) {
        let _ = btn.SetBackground(&b);
    }
    if let Ok(b) = make_brush(border) {
        let _ = btn.SetBorderBrush(&b);
    }
}

pub fn set_button_border(btn: &Button, color: u32) {
    if let Ok(b) = make_brush(color) {
        let _ = btn.SetBorderBrush(&b);
    }
}

pub fn set_toggle_style(btn: &ToggleButton, bg: u32, border: u32) {
    if let Ok(b) = make_brush(bg) {
        let _ = btn.SetBackground(&b);
    }
    if let Ok(b) = make_brush(border) {
        let _ = btn.SetBorderBrush(&b);
    }
}

pub fn set_text(block: &TextBlock, text: &str) {
    let value = HSTRING::from(text);
    if block.Text().ok().as_ref() != Some(&value) {
        let _ = block.SetText(&value);
    }
}

struct ThemeTargets {
    root_grid: Grid,
    header_divider: Border,
    surface: Border,
    settings_drawer: Border,
    cards: Vec<Border>,
    subcards: Vec<Border>,
    tracks: Vec<Border>,
    dividers: Vec<Border>,
    toolbar_pills: Vec<Border>,
    pin_button: ToggleButton,
    settings_button: Button,
    close_settings_btn: Button,
    done_settings_btn: Button,
    eco_buttons: Vec<Button>,
    batt_shell: Border,
    batt_nub: Border,
    festive_top_line: Border,
    festive_badge: Border,
    festive_badge_text: TextBlock,
    christmas_decor: UIElement,
    spring_decor: UIElement,
    theme_buttons: Vec<(ThemeId, Button)>,
    primary_texts: Vec<TextBlock>,
    secondary_texts: Vec<TextBlock>,
    muted_texts: Vec<TextBlock>,
    toolbar_icons: Vec<FontIcon>,
    accent_primary_texts: Vec<TextBlock>,
    accent_battery_texts: Vec<TextBlock>,
    bus_card: Border,
    is_light_flag: Arc<AtomicBool>,
    is_christmas_flag: Arc<AtomicBool>,
}

impl ThemeTargets {
    fn apply(&self, id: ThemeId) {
        let p: ThemePalette = id.palette();
        self.is_light_flag.store(p.is_light, Ordering::Relaxed);
        self.is_christmas_flag
            .store(p.festive == FestiveKind::Christmas, Ordering::Relaxed);

        // Switch WinUI element theme cleanly so ToggleSwitch, ScrollViewer, and hover effects adapt natively!
        let _ = self.root_grid.SetRequestedTheme(if p.is_light {
            ElementTheme::Light
        } else {
            ElementTheme::Dark
        });

        if let Ok(b) = make_brush(p.window_bg) {
            let _ = self.root_grid.SetBackground(&b);
        }
        set_border_bg(&self.header_divider, p.divider);
        set_border_bg(&self.surface, p.surface_bg);
        set_border_stroke(&self.surface, p.surface_border);
        set_border_bg(&self.settings_drawer, p.drawer_bg);
        set_border_stroke(&self.settings_drawer, p.drawer_border);

        for card in &self.cards {
            set_border_bg(card, p.card_bg);
            set_border_stroke(card, p.card_border);
        }
        for sub in &self.subcards {
            set_border_bg(sub, p.subcard_bg);
            set_border_stroke(sub, p.surface_border);
        }
        set_border_bg(&self.bus_card, p.card_bg);
        set_border_stroke(&self.bus_card, p.card_border);

        for pill in &self.toolbar_pills {
            set_border_bg(pill, p.card_bg);
            set_border_stroke(pill, p.card_border);
        }
        for track in &self.tracks {
            set_border_bg(track, p.track_bg);
        }
        for div in &self.dividers {
            set_border_bg(div, p.divider);
        }

        set_toggle_style(&self.pin_button, p.card_bg, p.card_border);
        set_button_style(&self.settings_button, p.card_bg, p.card_border);
        set_button_style(&self.close_settings_btn, p.button_bg, p.button_border);
        set_button_style(
            &self.done_settings_btn,
            (p.accent_primary & 0x00FF_FFFF) | 0x2A00_0000,
            (p.accent_primary & 0x00FF_FFFF) | 0x6600_0000,
        );
        for btn in &self.eco_buttons {
            if let Ok(b) = make_brush(p.card_bg) {
                let _ = btn.SetBackground(&b);
            }
        }

        set_border_bg(&self.batt_shell, p.battery_shell_bg);
        set_border_stroke(&self.batt_shell, p.battery_shell_border);
        set_border_bg(&self.batt_nub, p.battery_shell_border);

        for tb in &self.primary_texts {
            set_text_color(tb, p.text_primary);
        }
        for tb in &self.secondary_texts {
            set_text_color(tb, p.text_secondary);
        }
        for tb in &self.muted_texts {
            set_text_color(tb, p.text_muted);
        }
        for ic in &self.toolbar_icons {
            set_icon_color(ic, p.text_primary);
        }
        for tb in &self.accent_primary_texts {
            set_text_color(tb, p.accent_primary);
        }
        for tb in &self.accent_battery_texts {
            set_text_color(tb, p.accent_battery);
        }

        // Festive layers
        match p.festive {
            FestiveKind::None => {
                let _ = self.christmas_decor.SetVisibility(Visibility::Collapsed);
                let _ = self.spring_decor.SetVisibility(Visibility::Collapsed);
                let _ = self.festive_top_line.SetVisibility(Visibility::Collapsed);
                let _ = self.festive_badge.SetVisibility(Visibility::Collapsed);
            }
            FestiveKind::Christmas => {
                let _ = self.christmas_decor.SetVisibility(Visibility::Visible);
                let _ = self.spring_decor.SetVisibility(Visibility::Collapsed);
                let _ = self.festive_top_line.SetVisibility(Visibility::Visible);
                set_border_bg(&self.festive_top_line, 0x99E2C181);
                let _ = self.festive_badge.SetVisibility(Visibility::Visible);
                set_border_bg(&self.festive_badge, 0x26E2C181);
                set_border_stroke(&self.festive_badge, 0x66E2C181);
                set_text(&self.festive_badge_text, "❄ 圣诞冬夜");
                set_text_color(&self.festive_badge_text, 0xFFE8CC94);
            }
            FestiveKind::SpringFestival => {
                let _ = self.christmas_decor.SetVisibility(Visibility::Collapsed);
                let _ = self.spring_decor.SetVisibility(Visibility::Visible);
                let _ = self.festive_top_line.SetVisibility(Visibility::Visible);
                set_border_bg(&self.festive_top_line, 0xBBE6C27A);
                let _ = self.festive_badge.SetVisibility(Visibility::Visible);
                set_border_bg(&self.festive_badge, 0x2AE6C27A);
                set_border_stroke(&self.festive_badge, 0x77E6C27A);
                set_text(&self.festive_badge_text, "🏮 新春赤金");
                set_text_color(&self.festive_badge_text, 0xFFEDD08F);
            }
        }

        // Highlight active theme card border cleanly
        for (btn_id, btn) in &self.theme_buttons {
            let bp = btn_id.palette();
            if *btn_id == id {
                set_button_border(btn, p.accent_gold);
            } else {
                set_button_border(btn, bp.card_border);
            }
        }
    }
}

pub struct UiHandles {
    last_mode: AtomicU8,
    last_load_color: AtomicU32,
    is_light: Arc<AtomicBool>,
    is_christmas: Arc<AtomicBool>,
    pub close_to_tray: Arc<AtomicBool>,
    pub settings: UIElement,
    motion: ToggleSwitch,
    particles: UIElement,
    snow_canvas: UIElement,
    animation: DispatcherQueueTimer,
    flow_rates: Arc<Mutex<FlowRates>>,
    brushes: CachedBrushes,

    pub drag_region: UIElement,
    pub pin_button: ToggleButton,
    pub status_dot: Border,
    pub status_text: TextBlock,
    pub charger_pill_text: TextBlock,

    // Source & battery visual card
    pub source_accent_bar: Border,
    pub source_title: TextBlock,
    pub load_tier_pill: Border,
    pub load_tier_text: TextBlock,
    pub source_value: TextBlock,
    pub load_gauge_track: Border,
    pub load_gauge_fill: Border,
    pub load_scale_mid_text: TextBlock,
    pub load_scale_max_text: TextBlock,
    pub endurance_icon: FontIcon,
    pub endurance_text: TextBlock,
    pub source_sub: TextBlock,

    pub batt_fill: Border,
    pub batt_bolt: UIElement,
    pub batt_pct_text: TextBlock,
    pub batt_wh_text: TextBlock,
    pub batt_rate_badge: TextBlock,
    pub batt_elec_text: TextBlock,

    // Center bus & proportional conduits
    pub bus_title: TextBlock,
    pub bus_value: TextBlock,
    pub bus_sub: TextBlock,
    glow_input: UIElement,
    glow_bat_in: UIElement,
    glow_charge: UIElement,
    glow_package: UIElement,
    glow_rest: UIElement,
    mid_input: UIElement,
    mid_bat_in: UIElement,
    mid_charge: UIElement,
    mid_package: UIElement,
    mid_rest: UIElement,
    heavy_input: UIElement,
    heavy_bat_in: UIElement,
    heavy_charge: UIElement,
    heavy_package: UIElement,
    heavy_rest: UIElement,

    // Destination cards
    pub dest1_title: TextBlock,
    pub dest1_share: TextBlock,
    pub dest1_value: TextBlock,
    pub meter1_track: Border,
    pub meter1: Border,
    pub dest1_sub: TextBlock,

    pub dest2_title: TextBlock,
    pub dest2_share: TextBlock,
    pub dest2_value: TextBlock,
    pub meter2_track: Border,
    pub seg_cpu: Border,
    pub seg_igpu: Border,
    pub seg_npu: Border,
    pub seg_soc: Border,
    pub dest2_sub: TextBlock,

    pub dest3_title: TextBlock,
    pub dest3_share: TextBlock,
    pub dest3_value: TextBlock,
    pub meter3_track: Border,
    pub seg_disp: Border,
    pub seg_plat: Border,
    pub seg_dgpu: Border,
    pub row_display_label: TextBlock,
    pub row_display: TextBlock,
    pub row_platform: TextBlock,
    pub row_dgpu_label: TextBlock,
    pub row_dgpu: TextBlock,

    // Waveform spectrum
    pub wave_stats_text: TextBlock,
    pub wave_scale_text: TextBlock,
    bar_tot: Vec<Border>,
    bar_pkg: Vec<Border>,

    // Footer & diagnostics
    pub footer_dot: Border,
    pub footer_live: TextBlock,
    pub footer_updated: TextBlock,
    pub footer_health: TextBlock,
    pub sensor_diag_text: TextBlock,
}

impl UiHandles {
    pub fn from_root(
        root: FrameworkElement,
        sampler: Arc<PowerSampler>,
        on_theme_change: Arc<dyn Fn(ThemeId) + Send + Sync>,
    ) -> windows_core::Result<Self> {
        macro_rules! find {
            ($name:literal, $ty:ty) => {
                root.FindName(&HSTRING::from($name))?.cast::<$ty>()?
            };
        }

        let settings = find!("Settings", UIElement);
        for (btn_name, vis) in [
            ("OpenSettings", Visibility::Visible),
            ("CloseSettings", Visibility::Collapsed),
            ("DoneSettings", Visibility::Collapsed),
            ("SettingsBackdrop", Visibility::Collapsed),
        ] {
            let page = settings.clone();
            root.FindName(&HSTRING::from(btn_name))?
                .cast::<Button>()?
                .Click(&RoutedEventHandler::new(move |_, _| page.SetVisibility(vis)))?;
        }

        let is_light = Arc::new(AtomicBool::new(false));
        let is_christmas = Arc::new(AtomicBool::new(false));

        let mut theme_buttons = Vec::new();
        for id in ThemeId::ALL {
            let btn = root.FindName(&HSTRING::from(id.button_name()))?.cast::<Button>()?;
            theme_buttons.push((id, btn));
        }

        let eco_btn_5s = find!("EcoBtn5s", Button);
        let eco_btn_sleep = find!("EcoBtnSleep", Button);
        let eco_btn_2s = find!("EcoBtn2s", Button);

        let theme_targets = Arc::new(ThemeTargets {
            root_grid: find!("RootGrid", Grid),
            header_divider: find!("HeaderDivider", Border),
            surface: find!("Surface", Border),
            settings_drawer: find!("SettingsDrawer", Border),
            cards: vec![
                find!("SourceCard", Border),
                find!("BatteryMiniCard", Border),
                find!("Dest1Card", Border),
                find!("Dest2Card", Border),
                find!("Dest3Card", Border),
            ],
            subcards: vec![
                find!("WaveCard", Border),
                find!("EnduranceBox", Border),
                find!("SensorDiagCard", Border),
                find!("MeterModeTag", Border),
            ],
            tracks: vec![
                find!("LoadGaugeTrack", Border),
                find!("Meter1Track", Border),
                find!("Meter2Track", Border),
                find!("Meter3Track", Border),
            ],
            dividers: vec![
                find!("StatusSep", Border),
                find!("DrawerDiv1", Border),
                find!("DrawerDiv2", Border),
            ],
            toolbar_pills: vec![
                find!("StatusPill", Border),
                find!("RefreshModePill", Border),
                find!("EcoPill", Border),
            ],
            pin_button: find!("PinButton", ToggleButton),
            settings_button: find!("OpenSettings", Button),
            close_settings_btn: find!("CloseSettings", Button),
            done_settings_btn: find!("DoneSettings", Button),
            eco_buttons: vec![eco_btn_5s.clone(), eco_btn_sleep.clone(), eco_btn_2s.clone()],
            batt_shell: find!("BattShell", Border),
            batt_nub: find!("BattNub", Border),
            festive_top_line: find!("FestiveTopLine", Border),
            festive_badge: find!("FestiveBadge", Border),
            festive_badge_text: find!("FestiveBadgeText", TextBlock),
            christmas_decor: find!("ChristmasDecor", UIElement),
            spring_decor: find!("SpringDecor", UIElement),
            theme_buttons: theme_buttons.clone(),
            primary_texts: vec![
                find!("AppTitleText", TextBlock),
                find!("StatusText", TextBlock),
                find!("SourceValue", TextBlock),
                find!("EnduranceText", TextBlock),
                find!("BattPctText", TextBlock),
                find!("BusValue", TextBlock),
                find!("Dest3Value", TextBlock),
                find!("RowDisplay", TextBlock),
                find!("RowPlatform", TextBlock),
                find!("RowDgpu", TextBlock),
                find!("WaveTitleText", TextBlock),
                find!("DrawerTitle", TextBlock),
                find!("EcoBtn5sTitle", TextBlock),
                find!("EcoBtnSleepTitle", TextBlock),
                find!("EcoBtn2sTitle", TextBlock),
                find!("SensorDiagText", TextBlock),
            ],
            secondary_texts: vec![
                find!("AppSubTitleText", TextBlock),
                find!("ChargerPillText", TextBlock),
                find!("RefreshModeText", TextBlock),
                find!("EcoPillText", TextBlock),
                find!("SourceTitle", TextBlock),
                find!("SourceSub", TextBlock),
                find!("BattWhText", TextBlock),
                find!("BattElecText", TextBlock),
                find!("BusTitle", TextBlock),
                find!("Dest1Title", TextBlock),
                find!("Dest1Sub", TextBlock),
                find!("Dest2Title", TextBlock),
                find!("Dest2Sub", TextBlock),
                find!("Dest3Title", TextBlock),
                find!("RowDisplayLabel", TextBlock),
                find!("RowPlatformLabel", TextBlock),
                find!("RowDgpuLabel", TextBlock),
                find!("WaveLegend1", TextBlock),
                find!("WaveLegend2", TextBlock),
                find!("WaveStatsText", TextBlock),
                find!("FooterLiveText", TextBlock),
                find!("FooterHealthText", TextBlock),
                find!("DrawerSub", TextBlock),
                find!("SecMorandi", TextBlock),
                find!("SecFestiveSub", TextBlock),
                find!("SecDisplay", TextBlock),
                find!("SecEco", TextBlock),
                find!("EcoBtn5sSub", TextBlock),
                find!("EcoBtnSleepSub", TextBlock),
                find!("EcoBtn2sSub", TextBlock),
                find!("SensorDiagTitle", TextBlock),
            ],
            muted_texts: vec![
                find!("MeterModeTagText", TextBlock),
                find!("ScaleZeroText", TextBlock),
                find!("LoadScaleMidText", TextBlock),
                find!("LoadScaleMaxText", TextBlock),
                find!("BusSub", TextBlock),
                find!("WaveScaleText", TextBlock),
                find!("FooterHintText", TextBlock),
                find!("FooterUpdatedText", TextBlock),
            ],
            toolbar_icons: vec![
                find!("PinIcon", FontIcon),
                find!("SettingsIcon", FontIcon),
                find!("CloseSettingsIcon", FontIcon),
            ],
            accent_primary_texts: vec![find!("Dest2Value", TextBlock)],
            accent_battery_texts: vec![find!("Dest1Value", TextBlock)],
            bus_card: find!("BusCard", Border),
            is_light_flag: Arc::clone(&is_light),
            is_christmas_flag: Arc::clone(&is_christmas),
        });

        let saved_theme = ThemeId::from_key(&load_pref("palette"));
        theme_targets.apply(saved_theme);

        for (id, btn) in theme_buttons {
            let targets = Arc::clone(&theme_targets);
            let cb = Arc::clone(&on_theme_change);
            btn.Click(&RoutedEventHandler::new(move |_, _| {
                targets.apply(id);
                save_pref("palette", id.key());
                cb(id);
                Ok(())
            }))?;
        }

        // Realtime Refresh Toggle (DEFAULT OFF -> charger steady-state mode!)
        let refresh_mode_dot = find!("RefreshModeDot", Border);
        let refresh_mode_text = find!("RefreshModeText", TextBlock);
        let meter_mode_tag_text = find!("MeterModeTagText", TextBlock);
        let realtime_toggle = find!("RealtimeRefresh", ToggleSwitch);
        let initial_rt = sampler.realtime_refresh();
        realtime_toggle.SetIsOn(initial_rt)?;

        let update_rt_badge = {
            let dot = refresh_mode_dot.clone();
            let txt = refresh_mode_text.clone();
            let tag = meter_mode_tag_text.clone();
            Arc::new(move |rt: bool| {
                if rt {
                    set_border_bg(&dot, 0xFFDCA15D);
                    set_text(&txt, "实时 1s");
                    set_text(&tag, "实时");
                } else {
                    set_border_bg(&dot, 0xFF7DB59D);
                    set_text(&txt, "稳态显示");
                    set_text(&tag, "稳态");
                }
            })
        };
        update_rt_badge(initial_rt);
        {
            let toggle = realtime_toggle.clone();
            let samp = Arc::clone(&sampler);
            let badge = Arc::clone(&update_rt_badge);
            realtime_toggle.Toggled(&RoutedEventHandler::new(move |_, _| {
                let on = toggle.IsOn()?;
                samp.set_realtime_refresh(on);
                save_pref("realtime_refresh", if on { "on" } else { "off" });
                badge(on);
                Ok(())
            }))?;
        }

        // Motion & Snow toggle
        let motion = find!("Motion", ToggleSwitch);
        motion.SetIsOn(load_pref("motion").trim() != "off")?;
        {
            let toggle = motion.clone();
            motion.Toggled(&RoutedEventHandler::new(move |_, _| {
                save_pref("motion", if toggle.IsOn()? { "on" } else { "off" });
                Ok(())
            }))?;
        }

        // Close-to-tray toggle (default ON)
        let close_toggle = find!("CloseToTray", ToggleSwitch);
        let close_default = load_pref("close_to_tray").trim() != "off";
        close_toggle.SetIsOn(close_default)?;
        let close_to_tray = Arc::new(AtomicBool::new(close_default));
        {
            let toggle = close_toggle.clone();
            let flag = Arc::clone(&close_to_tray);
            close_toggle.Toggled(&RoutedEventHandler::new(move |_, _| {
                let on = toggle.IsOn()?;
                flag.store(on, Ordering::Relaxed);
                save_pref("close_to_tray", if on { "on" } else { "off" });
                Ok(())
            }))?;
        }

        // Eco policy selector buttons
        let eco_pill_text = find!("EcoPillText", TextBlock);
        let eco_buttons = [
            (EcoPolicy::Eco5s, eco_btn_5s, "极省电"),
            (EcoPolicy::DeepSleep, eco_btn_sleep, "深度休眠"),
            (EcoPolicy::Continuous2s, eco_btn_2s, "持续波形"),
        ];
        let update_eco_visuals = {
            let btns = eco_buttons.clone();
            let pill = eco_pill_text.clone();
            Arc::new(move |active: EcoPolicy| {
                for (pol, btn, short) in &btns {
                    if *pol == active {
                        set_button_border(btn, 0xFF7DB59D);
                        set_text(&pill, short);
                    } else {
                        set_button_border(btn, 0xFF374250);
                    }
                }
            })
        };
        update_eco_visuals(sampler.eco_policy());
        for (pol, btn, _) in eco_buttons {
            let samp = Arc::clone(&sampler);
            let vis = Arc::clone(&update_eco_visuals);
            btn.Click(&RoutedEventHandler::new(move |_, _| {
                samp.set_eco_policy(pol);
                save_pref("eco_mode", pol.key());
                vis(pol);
                Ok(())
            }))?;
        }

        // Unified smooth animation timer for flow beads + Christmas falling snowflake particles!
        let animation = DispatcherQueue::GetForCurrentThread()?.CreateTimer()?;
        animation.SetInterval(TimeSpan { Duration: 450_000 })?; // ~22 FPS, strictly paused when hidden
        let p_in = [find!("PIn0", UIElement), find!("PIn1", UIElement)];
        let p_bat = [
            find!("PBat0", UIElement),
            find!("PBat1", UIElement),
            find!("PBat2", UIElement),
        ];
        let p_pkg = [
            find!("PPkg0", UIElement),
            find!("PPkg1", UIElement),
            find!("PPkg2", UIElement),
        ];
        let p_rest = [find!("PRest0", UIElement), find!("PRest1", UIElement)];
        let mut snow_els = Vec::with_capacity(SNOW_COUNT);
        for i in 0..SNOW_COUNT {
            snow_els.push(root.FindName(&HSTRING::from(format!("Snow{i}")))?.cast::<UIElement>()?);
        }

        let flow_rates = Arc::new(Mutex::new(FlowRates::default()));
        let anim_rates = Arc::clone(&flow_rates);
        let phases = Arc::new(Mutex::new(([0.0f32; 4], 0.0f32, std::time::Instant::now())));

        animation.Tick(&TypedEventHandler::new(move |_, _| {
            let (in_w, ch_w, pkg_w, rst_w, discharging, snow_on) = {
                let r = anim_rates.lock().unwrap();
                (r.input_w, r.charge_w, r.package_w, r.rest_w, r.discharging, r.christmas_snow)
            };
            let mut st = phases.lock().unwrap();
            let now = std::time::Instant::now();
            let dt = now.duration_since(st.2).as_secs_f32().min(0.12);
            st.2 = now;
            st.1 += dt;
            let elapsed_t = st.1;

            let speed = |w: f32| -> f32 { 0.16 + (w / 60.0).clamp(0.0, 1.0) * 0.65 };
            st.0[0] = (st.0[0] + dt * speed(in_w) * 1.3).fract();
            st.0[1] = (st.0[1] + dt * speed(ch_w)).fract();
            st.0[2] = (st.0[2] + dt * speed(pkg_w)).fract();
            st.0[3] = (st.0[3] + dt * speed(rst_w)).fract();

            let place = |el: &UIElement, visible: bool, x: f32, y: f32, r: f32| {
                let _ = el.SetVisibility(if visible { Visibility::Visible } else { Visibility::Collapsed });
                if visible {
                    if let Ok(mut v) = el.Translation() {
                        v.X = x - r;
                        v.Y = y - r;
                        let _ = el.SetTranslation(v);
                    }
                }
            };

            let show_in = in_w > 0.3;
            for (i, el) in p_in.iter().enumerate() {
                let (x, y) = point_input((st.0[0] + i as f32 * 0.5).fract());
                place(el, show_in, x, y, 2.6);
            }
            let show_bat = ch_w > 0.3 && !discharging;
            for (i, el) in p_bat.iter().enumerate() {
                let (x, y) = point_charge((st.0[1] + i as f32 / 3.0).fract());
                place(el, show_bat, x, y, 2.6);
            }
            let show_pkg = pkg_w > 0.3;
            for (i, el) in p_pkg.iter().enumerate() {
                let (x, y) = point_package((st.0[2] + i as f32 / 3.0).fract());
                place(el, show_pkg, x, y, 2.6);
            }
            let show_rest = rst_w > 0.3;
            for (i, el) in p_rest.iter().enumerate() {
                let (x, y) = point_rest((st.0[3] + i as f32 * 0.5).fract());
                place(el, show_rest, x, y, 2.4);
            }

            // Gentle drifting Christmas snowflakes (strictly behind opaque cards!)
            if snow_on {
                for (i, el) in snow_els.iter().enumerate() {
                    let (base_x, phase_y, fall_speed, amp, freq) = SNOW_SPEC[i];
                    let y = ((phase_y * 580.0 + elapsed_t * fall_speed) % 580.0) - 10.0;
                    let x = base_x + (elapsed_t * freq + phase_y * 6.28).sin() * amp;
                    if let Ok(mut v) = el.Translation() {
                        v.X = x;
                        v.Y = y;
                        let _ = el.SetTranslation(v);
                    }
                }
            }
            Ok(())
        }))?;

        let mut bar_tot = Vec::with_capacity(WAVE_BARS);
        let mut bar_pkg = Vec::with_capacity(WAVE_BARS);
        for i in 0..WAVE_BARS {
            bar_tot.push(root.FindName(&HSTRING::from(format!("BarTot{i}")))?.cast::<Border>()?);
            bar_pkg.push(root.FindName(&HSTRING::from(format!("BarPkg{i}")))?.cast::<Border>()?);
        }

        Ok(Self {
            last_mode: AtomicU8::new(255),
            last_load_color: AtomicU32::new(0),
            is_light,
            is_christmas,
            close_to_tray,
            settings,
            motion,
            particles: find!("Particles", UIElement),
            snow_canvas: find!("SnowCanvas", UIElement),
            animation,
            flow_rates,
            brushes: CachedBrushes::new()?,
            drag_region: find!("DragRegion", UIElement),
            pin_button: find!("PinButton", ToggleButton),
            status_dot: find!("StatusDot", Border),
            status_text: find!("StatusText", TextBlock),
            charger_pill_text: find!("ChargerPillText", TextBlock),
            source_accent_bar: find!("SourceAccentBar", Border),
            source_title: find!("SourceTitle", TextBlock),
            load_tier_pill: find!("LoadTierPill", Border),
            load_tier_text: find!("LoadTierText", TextBlock),
            source_value: find!("SourceValue", TextBlock),
            load_gauge_track: find!("LoadGaugeTrack", Border),
            load_gauge_fill: find!("LoadGaugeFill", Border),
            load_scale_mid_text: find!("LoadScaleMidText", TextBlock),
            load_scale_max_text: find!("LoadScaleMaxText", TextBlock),
            endurance_icon: find!("EnduranceIcon", FontIcon),
            endurance_text: find!("EnduranceText", TextBlock),
            source_sub: find!("SourceSub", TextBlock),
            batt_fill: find!("BattFill", Border),
            batt_bolt: find!("BattBolt", UIElement),
            batt_pct_text: find!("BattPctText", TextBlock),
            batt_wh_text: find!("BattWhText", TextBlock),
            batt_rate_badge: find!("BattRateBadge", TextBlock),
            batt_elec_text: find!("BattElecText", TextBlock),
            bus_title: find!("BusTitle", TextBlock),
            bus_value: find!("BusValue", TextBlock),
            bus_sub: find!("BusSub", TextBlock),
            glow_input: find!("GlowInput", UIElement),
            glow_bat_in: find!("GlowBatIn", UIElement),
            glow_charge: find!("GlowCharge", UIElement),
            glow_package: find!("GlowPackage", UIElement),
            glow_rest: find!("GlowRest", UIElement),
            mid_input: find!("MidInput", UIElement),
            mid_bat_in: find!("MidBatIn", UIElement),
            mid_charge: find!("MidCharge", UIElement),
            mid_package: find!("MidPackage", UIElement),
            mid_rest: find!("MidRest", UIElement),
            heavy_input: find!("HeavyInput", UIElement),
            heavy_bat_in: find!("HeavyBatIn", UIElement),
            heavy_charge: find!("HeavyCharge", UIElement),
            heavy_package: find!("HeavyPackage", UIElement),
            heavy_rest: find!("HeavyRest", UIElement),
            dest1_title: find!("Dest1Title", TextBlock),
            dest1_share: find!("Dest1Share", TextBlock),
            dest1_value: find!("Dest1Value", TextBlock),
            meter1_track: find!("Meter1Track", Border),
            meter1: find!("Meter1", Border),
            dest1_sub: find!("Dest1Sub", TextBlock),
            dest2_title: find!("Dest2Title", TextBlock),
            dest2_share: find!("Dest2Share", TextBlock),
            dest2_value: find!("Dest2Value", TextBlock),
            meter2_track: find!("Meter2Track", Border),
            seg_cpu: find!("SegCpu", Border),
            seg_igpu: find!("SegIgpu", Border),
            seg_npu: find!("SegNpu", Border),
            seg_soc: find!("SegSoc", Border),
            dest2_sub: find!("Dest2Sub", TextBlock),
            dest3_title: find!("Dest3Title", TextBlock),
            dest3_share: find!("Dest3Share", TextBlock),
            dest3_value: find!("Dest3Value", TextBlock),
            meter3_track: find!("Meter3Track", Border),
            seg_disp: find!("SegDisp", Border),
            seg_plat: find!("SegPlat", Border),
            seg_dgpu: find!("SegDgpu", Border),
            row_display_label: find!("RowDisplayLabel", TextBlock),
            row_display: find!("RowDisplay", TextBlock),
            row_platform: find!("RowPlatform", TextBlock),
            row_dgpu_label: find!("RowDgpuLabel", TextBlock),
            row_dgpu: find!("RowDgpu", TextBlock),
            wave_stats_text: find!("WaveStatsText", TextBlock),
            wave_scale_text: find!("WaveScaleText", TextBlock),
            bar_tot,
            bar_pkg,
            footer_dot: find!("FooterDot", Border),
            footer_live: find!("FooterLiveText", TextBlock),
            footer_updated: find!("FooterUpdatedText", TextBlock),
            footer_health: find!("FooterHealthText", TextBlock),
            sensor_diag_text: find!("SensorDiagText", TextBlock),
        })
    }

    pub fn stop_motion(&self) {
        if self.animation.IsRunning().unwrap_or(false) {
            let _ = self.animation.Stop();
        }
        let _ = self.particles.SetVisibility(Visibility::Collapsed);
        let _ = self.snow_canvas.SetVisibility(Visibility::Collapsed);
    }

    pub fn update(&self, s: &PowerSnapshot, live: bool) {
        let est = &s.estimate;
        let light = self.is_light.load(Ordering::Relaxed);
        let christmas = self.is_christmas.load(Ordering::Relaxed);
        let mode_id = mode_index(s.mode);
        let m_color = mode_color(s.mode);
        let pkg = s.platform.label();

        if self.last_mode.swap(mode_id, Ordering::Relaxed) != mode_id {
            set_border_bg(&self.status_dot, m_color);
            set_border_bg(&self.footer_dot, m_color);
            set_border_bg(&self.source_accent_bar, m_color);
            set_text(&self.status_text, mode_label(s.mode));
        }

        let discharging = matches!(s.mode, PowerMode::Discharging | PowerMode::Hybrid);
        let charger_tag = if s.mode == PowerMode::Discharging {
            "电池直供"
        } else {
            s.charger.short_label()
        };
        set_text(&self.charger_pill_text, charger_tag);

        let system_load_w = if discharging {
            s.discharge_w
        } else {
            est.system_load_w
        };
        let input_w = if discharging {
            s.discharge_w
        } else {
            est.adapter_output_w
        };
        let charge_w = if s.mode == PowerMode::Charging {
            s.charge_w.max(0.0)
        } else {
            0.0
        };
        let rest_w = est.rest_w.max(0.0);

        let l_color = load_color_for(system_load_w, light);
        if self.last_load_color.swap(l_color, Ordering::Relaxed) != l_color {
            set_border_bg(&self.load_tier_pill, (l_color & 0x00FF_FFFF) | 0x2000_0000);
            set_text_color(&self.load_tier_text, l_color);
            set_border_bg(&self.load_gauge_fill, l_color);
        }
        set_text(&self.load_tier_text, load_tier_label(system_load_w));

        let gauge_max = if input_w > 95.0 { 140.0 } else { 100.0 };
        set_text(&self.load_scale_mid_text, &format!("{:.0}W", gauge_max * 0.5));
        set_text(&self.load_scale_max_text, &format!("{:.0}W", gauge_max));
        let gauge_track_w = self.load_gauge_track.ActualWidth().unwrap_or(240.0).max(120.0);
        let _ = self
            .load_gauge_fill
            .SetWidth(((input_w / gauge_max).clamp(0.0, 1.0) * gauge_track_w).max(3.0));

        // Intuitive endurance / charge-time callout
        let (endurance_glyph, endurance_msg) = match s.mode {
            PowerMode::Discharging | PowerMode::Hybrid => {
                if s.discharge_w > 0.5 && s.remaining_wh > 0.1 {
                    ("\u{E823}", format!("预计续航约 {}", format_duration_hours(s.remaining_wh / s.discharge_w)))
                } else {
                    ("\u{E823}", "正在计算当前功耗续航…".to_string())
                }
            }
            PowerMode::Charging => {
                let to_full = (s.full_wh - s.remaining_wh).max(0.0);
                if s.charge_w > 1.0 && to_full > 0.2 {
                    let hrs = (to_full / s.charge_w) * 1.12;
                    ("\u{E945}", format!("预计 {} 充满 · 效率 {:.0}%", format_duration_hours(hrs), est.charge_efficiency * 100.0))
                } else {
                    ("\u{E945}", "接近满电 · 涓流维护充电".to_string())
                }
            }
            PowerMode::PluggedIdle => {
                if system_load_w > 0.5 && s.remaining_wh > 0.1 {
                    ("\u{E823}", format!("若断电按当前负载约撑 {}", format_duration_hours(s.remaining_wh / system_load_w)))
                } else {
                    ("\u{E945}", "外接电源供电 · 电池保持满电".to_string())
                }
            }
            PowerMode::Unknown => ("\u{E823}", "正在读取实时电量计…".to_string()),
        };
        let _ = self.endurance_icon.SetGlyph(&HSTRING::from(endurance_glyph));
        set_text(&self.endurance_text, &endurance_msg);

        // Source hero card
        let source_label = if discharging {
            "电源来源 · 内置电池"
        } else {
            s.charger.label()
        };
        set_text(&self.source_title, source_label);
        if discharging {
            set_text(&self.source_value, &format!("−{:.1} W", s.discharge_w));
            set_text(
                &self.source_sub,
                if s.mode == PowerMode::Hybrid {
                    "适配器供电不足，电池正在补电 · 实测"
                } else {
                    "整机电池实时输出 · 实测真值"
                },
            );
            set_text(&self.bus_title, "整机输出功耗");
            set_text(&self.bus_value, &format!("{:.1} W", s.discharge_w));
            set_text(&self.bus_sub, "电池实测总负载");
        } else {
            set_text(&self.source_value, &format!("≈{:.1} W", est.adapter_output_w));
            set_text(
                &self.source_sub,
                &format!("{}输出估算 · 转换损耗 ≈{:.2} W", s.charger.short_label(), est.charge_loss_w),
            );
            set_text(&self.bus_title, "主机综合负载");
            set_text(&self.bus_value, &format!("≈{:.1} W", est.system_load_w));
            set_text(&self.bus_sub, "处理器实测 + 其余硬件");
        }

        // Visual battery capsule
        let pct = s.battery_percent.clamp(0.0, 100.0);
        let fill_w = (pct / 100.0 * 39.0).clamp(2.0, 39.0);
        let _ = self.batt_fill.SetWidth(fill_w);
        let batt_color = if s.mode == PowerMode::Charging {
            if light { 0xFF4C8A70 } else { 0xFF7DB59D }
        } else if pct < 15.0 {
            0xFFD87E88
        } else if pct < 30.0 {
            0xFFDCA15D
        } else if light {
            0xFF4C8A70
        } else {
            0xFF7DB59D
        };
        set_border_bg(&self.batt_fill, batt_color);
        let _ = self.batt_bolt.SetVisibility(if s.mode == PowerMode::Charging {
            Visibility::Visible
        } else {
            Visibility::Collapsed
        });
        set_text(&self.batt_pct_text, &format!("{:.1}%", pct));
        set_text(&self.batt_wh_text, &format!("{:.1} / {:.1} Wh", s.remaining_wh, s.full_wh));
        let rate_str = match s.mode {
            PowerMode::Charging => format!("+{:.1} W", s.charge_w),
            PowerMode::Discharging | PowerMode::Hybrid => format!("−{:.1} W", s.discharge_w),
            PowerMode::PluggedIdle => "已充满".to_string(),
            PowerMode::Unknown => "--".to_string(),
        };
        set_text(&self.batt_rate_badge, &rate_str);
        set_text_color(
            &self.batt_rate_badge,
            if discharging {
                if light { 0xFFC27E3A } else { 0xFFDCA15D }
            } else if light {
                0xFF4C8A70
            } else {
                0xFF7DB59D
            },
        );
        set_text(
            &self.batt_elec_text,
            &format!("{:.2} V · {:.2} A · 健康 {:.1}%", s.voltage_v, s.battery_current_a, s.health_percent),
        );

        // Proportional matte flow conduits
        let total = (charge_w + s.package_w + rest_w).max(0.1);
        let set_conduit = |glow: &UIElement, mid: &UIElement, heavy: &UIElement, watts: f64, ref_w: f64| {
            let active = watts > 0.15;
            let norm = (watts / ref_w).clamp(0.0, 1.0);
            let _ = mid.SetOpacity(if active { 0.45 + 0.55 * norm } else { 0.0 });
            let _ = heavy.SetOpacity(if active { ((watts - 5.0) / (ref_w * 0.85)).clamp(0.0, 0.90) } else { 0.0 });
            let _ = glow.SetOpacity(if active { 0.15 + 0.45 * norm } else { 0.0 });
        };

        if discharging {
            set_conduit(&self.glow_input, &self.mid_input, &self.heavy_input, 0.0, 60.0);
            set_conduit(&self.glow_bat_in, &self.mid_bat_in, &self.heavy_bat_in, s.discharge_w, 60.0);
        } else {
            set_conduit(&self.glow_bat_in, &self.mid_bat_in, &self.heavy_bat_in, 0.0, 60.0);
            set_conduit(&self.glow_input, &self.mid_input, &self.heavy_input, est.adapter_output_w, 65.0);
        }
        set_conduit(&self.glow_charge, &self.mid_charge, &self.heavy_charge, charge_w, 50.0);
        set_conduit(&self.glow_package, &self.mid_package, &self.heavy_package, s.package_w, 45.0);
        set_conduit(&self.glow_rest, &self.mid_rest, &self.heavy_rest, rest_w, 35.0);

        {
            let mut r = self.flow_rates.lock().unwrap();
            r.input_w = input_w as f32;
            r.charge_w = charge_w as f32;
            r.package_w = s.package_w as f32;
            r.rest_w = rest_w as f32;
            r.discharging = discharging;
            r.christmas_snow = christmas;
        }

        let motion_on = self.motion.IsOn().unwrap_or(false)
            && self.settings.Visibility().ok() == Some(Visibility::Collapsed);
        let want_particles = live && motion_on && input_w > 0.3;
        let want_snow = motion_on && christmas;

        let _ = self.particles.SetVisibility(if want_particles {
            Visibility::Visible
        } else {
            Visibility::Collapsed
        });
        let _ = self.snow_canvas.SetVisibility(if want_snow {
            Visibility::Visible
        } else {
            Visibility::Collapsed
        });

        if want_particles || want_snow {
            if !self.animation.IsRunning().unwrap_or(false) {
                let _ = self.animation.Start();
            }
        } else if self.animation.IsRunning().unwrap_or(false) {
            let _ = self.animation.Stop();
        }

        // Destination 1: Battery
        let share1 = (charge_w / total).clamp(0.0, 1.0);
        let m1_w = self.meter1_track.ActualWidth().unwrap_or(280.0).max(120.0);
        set_text(&self.dest1_share, &format!("{:.0}%", share1 * 100.0));
        let _ = self.meter1.SetWidth(share1 * m1_w);
        if discharging {
            set_text(&self.dest1_title, "电池供电状态");
            set_text(&self.dest1_value, "放电中");
            set_text(&self.dest1_sub, &format!("当前输出 −{:.1} W · 剩余 {:.1} Wh", s.discharge_w, s.remaining_wh));
        } else if s.mode == PowerMode::Charging {
            set_text(&self.dest1_title, "电池充电（实测）");
            set_text(&self.dest1_value, &format!("+{:.1} W", s.charge_w));
            set_text(
                &self.dest1_sub,
                &format!("估算充电效率 {:.1}% · 转换损耗 ≈{:.2} W", est.charge_efficiency * 100.0, est.charge_loss_w),
            );
        } else {
            set_text(&self.dest1_title, "电池充电（实测）");
            set_text(&self.dest1_value, "+0.0 W");
            set_text(&self.dest1_sub, "电池已充满或处于保护阈值，停止充电");
        }

        // Destination 2: Processor Package + 4-segment CPU / iGPU / NPU / SoC bar
        let share2 = (s.package_w / total).clamp(0.0, 1.0);
        let m2_w = self.meter2_track.ActualWidth().unwrap_or(280.0).max(120.0);
        set_text(&self.dest2_title, &format!("{pkg}（实测）"));
        set_text(&self.dest2_share, &format!("{:.0}%", share2 * 100.0));
        set_text(&self.dest2_value, &format!("{:.1} W", s.package_w));
        let chip_bar_w = (share2 * m2_w).max(if s.package_w > 0.1 { 6.0 } else { 0.0 });
        let chip_sum = (s.cpu_w + s.gpu_w + s.npu_w + s.soc_w).max(0.001);
        let (cpu_w, gpu_w, npu_w, soc_w) = if chip_sum > 0.05 {
            (
                chip_bar_w * (s.cpu_w / chip_sum),
                chip_bar_w * (s.gpu_w / chip_sum),
                chip_bar_w * (s.npu_w / chip_sum),
                chip_bar_w * (s.soc_w / chip_sum),
            )
        } else {
            (chip_bar_w, 0.0, 0.0, 0.0)
        };
        let _ = self.seg_cpu.SetWidth(cpu_w.max(0.0));
        let _ = self.seg_igpu.SetWidth(gpu_w.max(0.0));
        let _ = self.seg_npu.SetWidth(npu_w.max(0.0));
        let _ = self.seg_soc.SetWidth(soc_w.max(0.0));
        set_text(
            &self.dest2_sub,
            &format!(
                "CPU {:.1} · 核显 {:.1} · NPU {:.1} · SoC {:.1} W",
                s.cpu_w, s.gpu_w, s.npu_w, s.soc_w
            ),
        );

        // Destination 3: Rest of hardware (Display with live Hz / Platform+VRM+Fan / dGPU)
        let share3 = (rest_w / total).clamp(0.0, 1.0);
        let m3_w = self.meter3_track.ActualWidth().unwrap_or(280.0).max(120.0);
        set_text(
            &self.dest3_title,
            if discharging { "其余硬件（差值实测）" } else { "其余硬件（估算）" },
        );
        set_text(&self.dest3_share, &format!("{:.0}%", share3 * 100.0));
        set_text(&self.dest3_value, &format!("≈{:.1} W", rest_w));
        let rest_bar_w = (share3 * m3_w).max(if rest_w > 0.1 { 6.0 } else { 0.0 });
        let rest_sum = (est.display_w + est.platform_w + est.dgpu_w).max(0.001);
        let _ = self.seg_disp.SetWidth((rest_bar_w * (est.display_w / rest_sum)).max(0.0));
        let _ = self.seg_plat.SetWidth((rest_bar_w * (est.platform_w / rest_sum)).max(0.0));
        let _ = self.seg_dgpu.SetWidth((rest_bar_w * (est.dgpu_w / rest_sum)).max(0.0));

        set_text(
            &self.row_display_label,
            &format!("显示面板（{:.0}% · {:.0}Hz）", est.brightness, est.refresh_hz),
        );
        set_text(&self.row_display, &format!("≈{:.1} W", est.display_w));
        set_text(&self.row_platform, &format!("≈{:.1} W", est.platform_w));
        let dgpu_label = if s.dgpu_active {
            format!("NVIDIA 独显（负载 {}%）", s.dgpu_util)
        } else {
            "NVIDIA 独显（深度休眠）".to_string()
        };
        set_text(&self.row_dgpu_label, &dgpu_label);
        let dgpu_val = if est.dgpu_measured {
            format!("实测 {:.1} W", est.dgpu_w)
        } else {
            format!("≈{:.1} W", est.dgpu_w)
        };
        set_text(&self.row_dgpu, &dgpu_val);

        self.update_waveform(s, light);

        // Footer & diagnostics
        let mode_hint = if s.is_steady_mode {
            "稳态防抖显示（充电器模式）"
        } else {
            "实时 1 秒刷新"
        };
        set_text(
            &self.footer_live,
            if live {
                mode_hint
            } else if !s.error.is_empty() {
                &s.error
            } else {
                "正在连接传感器…"
            },
        );
        set_text(&self.footer_updated, &format!("更新于 {}", crate::chrono_local_hhmmss()));
        let health = if s.health_percent > 0.0 {
            format!("电池健康 {:.1}% · 满充/设计 {:.1}/{:.1} Wh", s.health_percent, s.full_wh, s.design_wh)
        } else {
            "电池容量信息不可用".to_string()
        };
        set_text(&self.footer_health, &with_cycles(health, s.cycle_count));

        let diag = format!(
            "电池: {} · 芯片: {} · 独显: {}\n供电识别: {}（{}）· 刷新率 {:.0}Hz · 模型: {}",
            if s.has_battery_ioctl { "IOCTL 原生" } else { "WMI 回退" },
            if s.has_emi { "EMI V2" } else { "WMI" },
            if s.has_nvml { "NVML 直连" } else { "无" },
            s.charger.short_label(),
            s.charger_signal,
            est.refresh_hz,
            if est.calibrated { "已自校准" } else { "物理模型" },
        );
        set_text(&self.sensor_diag_text, &diag);
    }

    fn update_waveform(&self, s: &PowerSnapshot, light: bool) {
        let hist = &s.history;
        let max_val = hist.iter().map(|p| p.total_w).fold(0.0f32, f32::max);
        let scale = if max_val > 90.0 {
            130.0
        } else if max_val > 60.0 {
            95.0
        } else if max_val > 38.0 {
            65.0
        } else {
            42.0
        };

        set_text(
            &self.wave_stats_text,
            &format!("峰值 {:.1} W  ·  均值 {:.1} W", s.peak_w, s.avg_w),
        );
        set_text(&self.wave_scale_text, &format!("量程 {:.0} W", scale));

        let n = hist.len();
        let start = n.saturating_sub(WAVE_BARS);
        let slice = &hist[start..];
        let pad = WAVE_BARS.saturating_sub(slice.len());

        for i in 0..WAVE_BARS {
            if i < pad {
                let _ = self.bar_tot[i].SetHeight(2.0);
                let _ = self.bar_tot[i].SetBackground(self.brushes.muted(light));
                let _ = self.bar_pkg[i].SetHeight(0.0);
            } else {
                let pt = slice[i - pad];
                let tot_h_f32 = ((pt.total_w / scale).clamp(0.0, 1.0) * 50.0).max(3.0);
                let pkg_h_f32 = ((pt.package_w / scale).clamp(0.0, 1.0) * 50.0).min(tot_h_f32);
                let _ = self.bar_tot[i].SetHeight(tot_h_f32 as f64);
                let _ = self.bar_tot[i].SetBackground(self.brushes.total_for(pt.total_w, light));
                let _ = self.bar_pkg[i].SetHeight(pkg_h_f32 as f64);
                let _ = self.bar_pkg[i].SetBackground(self.brushes.pkg_for(pt.total_w, light));
            }
        }
    }
}

fn mode_index(mode: PowerMode) -> u8 {
    match mode {
        PowerMode::Charging => 1,
        PowerMode::Discharging => 2,
        PowerMode::Hybrid => 3,
        PowerMode::PluggedIdle => 4,
        PowerMode::Unknown => 0,
    }
}

pub fn mode_color(mode: PowerMode) -> u32 {
    match mode {
        PowerMode::Charging => 0xFF7DB59D,
        PowerMode::Discharging => 0xFFDCA15D,
        PowerMode::Hybrid => 0xFFD87E88,
        PowerMode::PluggedIdle => 0xFF83A8C7,
        PowerMode::Unknown => 0xFF7A8796,
    }
}

pub fn mode_label(mode: PowerMode) -> &'static str {
    match mode {
        PowerMode::Charging => "外接电源 · 充电中",
        PowerMode::Discharging => "电池供电中",
        PowerMode::Hybrid => "外接电源 · 电池补电",
        PowerMode::PluggedIdle => "外接电源 · 未充电",
        PowerMode::Unknown => "正在读取电量计",
    }
}

fn with_cycles(health: String, count: u32) -> String {
    if (1..u32::MAX).contains(&count) {
        format!("{health} · 循环 {count} 次")
    } else {
        health
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skip_unavailable_cycles() {
        assert_eq!(with_cycles("健康".into(), 0), "健康");
        assert_eq!(with_cycles("健康".into(), u32::MAX), "健康");
        assert_eq!(with_cycles("健康".into(), 42), "健康 · 循环 42 次");
    }

    #[test]
    fn all_flow_paths_stay_in_canvas() {
        for i in 0..=100 {
            let p = i as f32 / 100.0;
            let (xi, yi) = point_input(p);
            assert!((0.0..=84.1).contains(&xi) && (169.9..=170.1).contains(&yi));
            let (xc, yc) = point_charge(p);
            assert!((83.9..=320.1).contains(&xc) && (53.9..=170.1).contains(&yc));
            let (xp, yp) = point_package(p);
            assert!((83.9..=320.1).contains(&xp) && (169.9..=170.1).contains(&yp));
            let (xr, yr) = point_rest(p);
            assert!((83.9..=320.1).contains(&xr) && (169.9..=276.1).contains(&yr));
        }
    }
}
