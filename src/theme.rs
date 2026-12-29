use std::path::PathBuf;
use windows::UI::Color;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FestiveKind {
    None,
    Christmas,
    SpringFestival,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeId {
    Obsidian,
    Midnight,
    Emerald,
    Graphite,
    Christmas,
    SpringFestival,
}

impl ThemeId {
    pub const ALL: [ThemeId; 6] = [
        ThemeId::Obsidian,
        ThemeId::Midnight,
        ThemeId::Emerald,
        ThemeId::Graphite,
        ThemeId::Christmas,
        ThemeId::SpringFestival,
    ];

    pub fn key(self) -> &'static str {
        match self {
            ThemeId::Obsidian => "obsidian",
            ThemeId::Midnight => "midnight",
            ThemeId::Emerald => "emerald",
            ThemeId::Graphite => "graphite",
            ThemeId::Christmas => "christmas",
            ThemeId::SpringFestival => "spring",
        }
    }

    pub fn from_key(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "midnight" | "ocean" => ThemeId::Midnight,
            "emerald" | "pine" => ThemeId::Emerald,
            "graphite" | "slate" => ThemeId::Graphite,
            "christmas" => ThemeId::Christmas,
            "spring" | "cny" => ThemeId::SpringFestival,
            _ => ThemeId::Obsidian,
        }
    }

    pub fn button_name(self) -> &'static str {
        match self {
            ThemeId::Obsidian => "ThemeObsidian",
            ThemeId::Midnight => "ThemeMidnight",
            ThemeId::Emerald => "ThemeEmerald",
            ThemeId::Graphite => "ThemeGraphite",
            ThemeId::Christmas => "ThemeChristmas",
            ThemeId::SpringFestival => "ThemeSpring",
        }
    }

    pub fn palette(self) -> ThemePalette {
        match self {
            ThemeId::Obsidian => ThemePalette {
                id: self,
                festive: FestiveKind::None,
                festive_badge: "",
                window_bg: 0xFF0B0F17,
                surface_bg: 0xFF101622,
                surface_border: 0xFF212D40,
                card_bg: 0xFF151D2C,
                card_border: 0xFF26344A,
                subcard_bg: 0xFF111825,
                track_bg: 0xFF222E42,
                drawer_bg: 0xFF111824,
                drawer_border: 0xFF2B3A52,
                flyout_bg: 0xFF121824,
                flyout_border: 0xFF2B3B52,
                accent_primary: 0xFF38BDF8,
                accent_battery: 0xFF34D399,
                accent_rest: 0xFF818CF8,
                accent_gold: 0xFF38BDF8,
                text_primary: 0xFFF1F5F9,
                text_secondary: 0xFF94A3B8,
                text_muted: 0xFF64748B,
            },
            ThemeId::Midnight => ThemePalette {
                id: self,
                festive: FestiveKind::None,
                festive_badge: "",
                window_bg: 0xFF091020,
                surface_bg: 0xFF0E1830,
                surface_border: 0xFF203356,
                card_bg: 0xFF14223E,
                card_border: 0xFF273E68,
                subcard_bg: 0xFF0F1B33,
                track_bg: 0xFF1F3254,
                drawer_bg: 0xFF0F1A32,
                drawer_border: 0xFF2C4572,
                flyout_bg: 0xFF101C34,
                flyout_border: 0xFF2B426E,
                accent_primary: 0xFF60A5FA,
                accent_battery: 0xFF34D399,
                accent_rest: 0xFFA78BFA,
                accent_gold: 0xFF60A5FA,
                text_primary: 0xFFF1F6FF,
                text_secondary: 0xFF9AB0CE,
                text_muted: 0xFF6B84A6,
            },
            ThemeId::Emerald => ThemePalette {
                id: self,
                festive: FestiveKind::None,
                festive_badge: "",
                window_bg: 0xFF081416,
                surface_bg: 0xFF0D1D20,
                surface_border: 0xFF1D3A3F,
                card_bg: 0xFF12272B,
                card_border: 0xFF24484E,
                subcard_bg: 0xFF0E1F23,
                track_bg: 0xFF1D393E,
                drawer_bg: 0xFF0D1E22,
                drawer_border: 0xFF274E55,
                flyout_bg: 0xFF0E2024,
                flyout_border: 0xFF274D54,
                accent_primary: 0xFF2DD4BF,
                accent_battery: 0xFF4ADE80,
                accent_rest: 0xFF60A5FA,
                accent_gold: 0xFF2DD4BF,
                text_primary: 0xFFF0FAF9,
                text_secondary: 0xFF92B6BA,
                text_muted: 0xFF61898E,
            },
            ThemeId::Graphite => ThemePalette {
                id: self,
                festive: FestiveKind::None,
                festive_badge: "",
                window_bg: 0xFF101013,
                surface_bg: 0xFF17171C,
                surface_border: 0xFF2B2B35,
                card_bg: 0xFF1E1E26,
                card_border: 0xFF343442,
                subcard_bg: 0xFF18181F,
                track_bg: 0xFF2E2E3A,
                drawer_bg: 0xFF18181E,
                drawer_border: 0xFF3A3A4A,
                flyout_bg: 0xFF191920,
                flyout_border: 0xFF383846,
                accent_primary: 0xFF7DD3FC,
                accent_battery: 0xFF34D399,
                accent_rest: 0xFFC4B5FD,
                accent_gold: 0xFF7DD3FC,
                text_primary: 0xFFF4F4F7,
                text_secondary: 0xFFA2A2B2,
                text_muted: 0xFF747486,
            },
            // High-contrast deep evergreen pine night with warm starlight gold & frosted snow accents.
            ThemeId::Christmas => ThemePalette {
                id: self,
                festive: FestiveKind::Christmas,
                festive_badge: "圣诞冬夜",
                window_bg: 0xFF07130F,
                surface_bg: 0xFF0C1D17,
                surface_border: 0xFF214235,
                card_bg: 0xFF12261F,
                card_border: 0xFF2B5242,
                subcard_bg: 0xFF0E2019,
                track_bg: 0xFF1E3C30,
                drawer_bg: 0xFF0E1F18,
                drawer_border: 0xFF325E4C,
                flyout_bg: 0xFF0E2019,
                flyout_border: 0xFF325C4A,
                accent_primary: 0xFFF4C97A,
                accent_battery: 0xFF4ADE80,
                accent_rest: 0xFFF27D89,
                accent_gold: 0xFFF4C97A,
                text_primary: 0xFFF6FBF8,
                text_secondary: 0xFFA9C7B9,
                text_muted: 0xFF739686,
            },
            // High-contrast deep imperial lacquer crimson with champagne gold & jade accents.
            ThemeId::SpringFestival => ThemePalette {
                id: self,
                festive: FestiveKind::SpringFestival,
                festive_badge: "新春赤金",
                window_bg: 0xFF16080B,
                surface_bg: 0xFF200C10,
                surface_border: 0xFF4F2B27,
                card_bg: 0xFF291116,
                card_border: 0xFF63392E,
                subcard_bg: 0xFF220E12,
                track_bg: 0xFF442124,
                drawer_bg: 0xFF200C10,
                drawer_border: 0xFF6E4032,
                flyout_bg: 0xFF220E12,
                flyout_border: 0xFF6C3F31,
                accent_primary: 0xFFF7CA72,
                accent_battery: 0xFF5EEAD4,
                accent_rest: 0xFFFB9A72,
                accent_gold: 0xFFF7CA72,
                text_primary: 0xFFFFF8F0,
                text_secondary: 0xFFD9B8AC,
                text_muted: 0xFFA47D72,
            },
        }
    }
}

#[derive(Clone, Copy, Debug)]
#[allow(dead_code)]
pub struct ThemePalette {
    pub id: ThemeId,
    pub festive: FestiveKind,
    pub festive_badge: &'static str,
    pub window_bg: u32,
    pub surface_bg: u32,
    pub surface_border: u32,
    pub card_bg: u32,
    pub card_border: u32,
    pub subcard_bg: u32,
    pub track_bg: u32,
    pub drawer_bg: u32,
    pub drawer_border: u32,
    pub flyout_bg: u32,
    pub flyout_border: u32,
    pub accent_primary: u32,
    pub accent_battery: u32,
    pub accent_rest: u32,
    pub accent_gold: u32,
    pub text_primary: u32,
    pub text_secondary: u32,
    pub text_muted: u32,
}

pub fn argb(value: u32) -> Color {
    Color {
        A: (value >> 24) as u8,
        R: (value >> 16) as u8,
        G: (value >> 8) as u8,
        B: value as u8,
    }
}

pub fn pref_path(key: &str) -> PathBuf {
    let dir = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("PowerLens");
    let _ = std::fs::create_dir_all(&dir);
    dir.join(key)
}

pub fn load_pref(key: &str) -> String {
    std::fs::read_to_string(pref_path(key)).unwrap_or_default()
}

pub fn save_pref(key: &str, value: &str) {
    let _ = std::fs::write(pref_path(key), value);
}

/// Thermal load color ramp based on whole-system wattage.
pub fn load_color(watts: f64) -> u32 {
    if watts < 15.0 {
        0xFF2DD4BF // Teal: ultra-low idle
    } else if watts < 35.0 {
        0xFF38BDF8 // Sky blue: light productivity
    } else if watts < 60.0 {
        0xFFF59E0B // Warm amber: performance load
    } else {
        0xFFFB7185 // Coral rose: heavy / peak load
    }
}

pub fn load_tier_label(watts: f64) -> &'static str {
    if watts < 15.0 {
        "极低待机"
    } else if watts < 35.0 {
        "轻度办公"
    } else if watts < 60.0 {
        "性能负载"
    } else {
        "高能满载"
    }
}

/// Format an intuitive human-readable runtime / time-to-full string.
pub fn format_duration_hours(hours: f64) -> String {
    if !hours.is_finite() || hours <= 0.01 {
        return "--".to_string();
    }
    let total_mins = (hours * 60.0).round() as u32;
    if total_mins >= 99 * 60 {
        return "> 99 小时".to_string();
    }
    let h = total_mins / 60;
    let m = total_mins % 60;
    if h == 0 {
        format!("{m} 分钟")
    } else if m == 0 {
        format!("{h} 小时")
    } else {
        format!("{h} 小时 {m:02} 分")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_roundtrip_and_legacy_keys() {
        for id in ThemeId::ALL {
            assert_eq!(ThemeId::from_key(id.key()), id);
        }
        assert_eq!(ThemeId::from_key("Ocean"), ThemeId::Midnight);
        assert_eq!(ThemeId::from_key("Pine"), ThemeId::Emerald);
        assert_eq!(ThemeId::from_key("Slate"), ThemeId::Graphite);
        assert_eq!(ThemeId::from_key("christmas"), ThemeId::Christmas);
        assert_eq!(ThemeId::from_key("spring"), ThemeId::SpringFestival);
    }

    #[test]
    fn format_endurance_readable() {
        assert_eq!(format_duration_hours(0.5), "30 分钟");
        assert_eq!(format_duration_hours(2.0), "2 小时");
        assert_eq!(format_duration_hours(4.3), "4 小时 18 分");
    }
}
