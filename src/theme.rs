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
    MorandiMist,
    MorandiOat,
    MorandiSage,
    MorandiRose,
    MorandiClay,
    MacGraphite,
    Christmas,
    SpringFestival,
}

impl ThemeId {
    pub const ALL: [ThemeId; 8] = [
        ThemeId::MorandiMist,
        ThemeId::MorandiOat,
        ThemeId::MorandiSage,
        ThemeId::MorandiRose,
        ThemeId::MorandiClay,
        ThemeId::MacGraphite,
        ThemeId::Christmas,
        ThemeId::SpringFestival,
    ];

    pub fn key(self) -> &'static str {
        match self {
            ThemeId::MorandiMist => "morandi_mist",
            ThemeId::MorandiOat => "morandi_oat",
            ThemeId::MorandiSage => "morandi_sage",
            ThemeId::MorandiRose => "morandi_rose",
            ThemeId::MorandiClay => "morandi_clay",
            ThemeId::MacGraphite => "mac_graphite",
            ThemeId::Christmas => "christmas",
            ThemeId::SpringFestival => "spring",
        }
    }

    pub fn from_key(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "morandi_oat" | "oat" => ThemeId::MorandiOat,
            "morandi_sage" | "sage" | "emerald" | "pine" => ThemeId::MorandiSage,
            "morandi_rose" | "rose" => ThemeId::MorandiRose,
            "morandi_clay" | "clay" => ThemeId::MorandiClay,
            "mac_graphite" | "graphite" | "slate" => ThemeId::MacGraphite,
            "christmas" => ThemeId::Christmas,
            "spring" | "cny" => ThemeId::SpringFestival,
            "morandi_mist" | "mist" | "obsidian" | "midnight" | "ocean" => ThemeId::MorandiMist,
            _ => ThemeId::MorandiMist,
        }
    }

    pub fn button_name(self) -> &'static str {
        match self {
            ThemeId::MorandiMist => "ThemeMist",
            ThemeId::MorandiOat => "ThemeOat",
            ThemeId::MorandiSage => "ThemeSage",
            ThemeId::MorandiRose => "ThemeRose",
            ThemeId::MorandiClay => "ThemeClay",
            ThemeId::MacGraphite => "ThemeGraphite",
            ThemeId::Christmas => "ThemeChristmas",
            ThemeId::SpringFestival => "ThemeSpring",
        }
    }

    pub fn palette(self) -> ThemePalette {
        match self {
            // 1. Morandi Mist Blue (Default matte dark macOS)
            ThemeId::MorandiMist => ThemePalette {
                id: self,
                is_light: false,
                festive: FestiveKind::None,
                festive_badge: "",
                window_bg: 0xFF1A1F26,
                surface_bg: 0xFF20262E,
                surface_border: 0xFF313A46,
                card_bg: 0xFF272E38,
                card_border: 0xFF374250,
                subcard_bg: 0xFF1D232B,
                track_bg: 0xFF343E4B,
                drawer_bg: 0xFF1E242C,
                drawer_border: 0xFF384352,
                flyout_bg: 0xFF20262E,
                flyout_border: 0xFF384352,
                button_bg: 0xFF2E3642,
                button_hover_bg: 0xFF384250,
                button_border: 0xFF424E5E,
                divider: 0xFF303945,
                battery_shell_bg: 0xFF181D24,
                battery_shell_border: 0xFF6B7B8E,
                accent_primary: 0xFF83A8C7,
                accent_battery: 0xFF7DB59D,
                accent_rest: 0xFFA29EC4,
                accent_gold: 0xFF83A8C7,
                text_primary: 0xFFEDF1F5,
                text_secondary: 0xFFA2AEBC,
                text_muted: 0xFF7A8796,
            },
            // 2. Morandi Oat (Matte Warm Light macOS Sequoia style)
            ThemeId::MorandiOat => ThemePalette {
                id: self,
                is_light: true,
                festive: FestiveKind::None,
                festive_badge: "",
                window_bg: 0xFFEFECE6,
                surface_bg: 0xFFF7F5F0,
                surface_border: 0xFFDCD6CC,
                card_bg: 0xFFFFFFFF,
                card_border: 0xFFE2DDD4,
                subcard_bg: 0xFFF3F0EA,
                track_bg: 0xFFE5E0D7,
                drawer_bg: 0xFFF7F5F0,
                drawer_border: 0xFFD6CFC4,
                flyout_bg: 0xFFF7F5F0,
                flyout_border: 0xFFD3CCC0,
                button_bg: 0xFFECE8E0,
                button_hover_bg: 0xFFE2DDD3,
                button_border: 0xFFD3CCC0,
                divider: 0xFFE3DDD3,
                battery_shell_bg: 0xFFF2EFE9,
                battery_shell_border: 0xFF8A8378,
                accent_primary: 0xFF4F7694,
                accent_battery: 0xFF4C8A70,
                accent_rest: 0xFF83718C,
                accent_gold: 0xFF4F7694,
                text_primary: 0xFF252320,
                text_secondary: 0xFF666057,
                text_muted: 0xFF8C857A,
            },
            // 3. Morandi Sage (Muted Eucalyptus Dark)
            ThemeId::MorandiSage => ThemePalette {
                id: self,
                is_light: false,
                festive: FestiveKind::None,
                festive_badge: "",
                window_bg: 0xFF18201D,
                surface_bg: 0xFF1E2824,
                surface_border: 0xFF2F3F39,
                card_bg: 0xFF25312C,
                card_border: 0xFF364841,
                subcard_bg: 0xFF1B2420,
                track_bg: 0xFF31423B,
                drawer_bg: 0xFF1D2723,
                drawer_border: 0xFF374942,
                flyout_bg: 0xFF1E2824,
                flyout_border: 0xFF364841,
                button_bg: 0xFF2C3A34,
                button_hover_bg: 0xFF35453E,
                button_border: 0xFF41544C,
                divider: 0xFF2D3C36,
                battery_shell_bg: 0xFF161E1B,
                battery_shell_border: 0xFF6B857A,
                accent_primary: 0xFF87B5A2,
                accent_battery: 0xFF93BF9F,
                accent_rest: 0xFFC5B193,
                accent_gold: 0xFF87B5A2,
                text_primary: 0xFFEEF4F1,
                text_secondary: 0xFF9EB3AA,
                text_muted: 0xFF748B82,
            },
            // 4. Morandi Dusty Rose (Muted Mauve Charcoal)
            ThemeId::MorandiRose => ThemePalette {
                id: self,
                is_light: false,
                festive: FestiveKind::None,
                festive_badge: "",
                window_bg: 0xFF221C1F,
                surface_bg: 0xFF292226,
                surface_border: 0xFF3F343A,
                card_bg: 0xFF31282D,
                card_border: 0xFF493C43,
                subcard_bg: 0xFF251F22,
                track_bg: 0xFF42363D,
                drawer_bg: 0xFF272024,
                drawer_border: 0xFF4A3D44,
                flyout_bg: 0xFF292226,
                flyout_border: 0xFF483B42,
                button_bg: 0xFF392F35,
                button_hover_bg: 0xFF44383F,
                button_border: 0xFF53454D,
                divider: 0xFF3C3238,
                battery_shell_bg: 0xFF1E181B,
                battery_shell_border: 0xFF8E7A84,
                accent_primary: 0xFFCC97A2,
                accent_battery: 0xFF85B3A0,
                accent_rest: 0xFFB5A0C2,
                accent_gold: 0xFFCC97A2,
                text_primary: 0xFFF5EFF2,
                text_secondary: 0xFFBAA9B2,
                text_muted: 0xFF8E7D86,
            },
            // 5. Morandi Terracotta Clay (Warm Light Morandi)
            ThemeId::MorandiClay => ThemePalette {
                id: self,
                is_light: true,
                festive: FestiveKind::None,
                festive_badge: "",
                window_bg: 0xFFF1EAE3,
                surface_bg: 0xFFF8F3EE,
                surface_border: 0xFFDFD3C8,
                card_bg: 0xFFFFFDFB,
                card_border: 0xFFE5D9CE,
                subcard_bg: 0xFFF3ECE5,
                track_bg: 0xFFE6DAD0,
                drawer_bg: 0xFFF8F3EE,
                drawer_border: 0xFFD9CBBF,
                flyout_bg: 0xFFF8F3EE,
                flyout_border: 0xFFD7C8BB,
                button_bg: 0xFFEEE5DC,
                button_hover_bg: 0xFFE5DAD0,
                button_border: 0xFFD7C9BC,
                divider: 0xFFE4D8CE,
                battery_shell_bg: 0xFFF2EBE4,
                battery_shell_border: 0xFF8F7F74,
                accent_primary: 0xFFB3735C,
                accent_battery: 0xFF528773,
                accent_rest: 0xFF6B7F94,
                accent_gold: 0xFFB3735C,
                text_primary: 0xFF2B2420,
                text_secondary: 0xFF6E6158,
                text_muted: 0xFF93857B,
            },
            // 6. macOS Graphite (Authentic Apple Space Gray Matte)
            ThemeId::MacGraphite => ThemePalette {
                id: self,
                is_light: false,
                festive: FestiveKind::None,
                festive_badge: "",
                window_bg: 0xFF1C1C1E,
                surface_bg: 0xFF232326,
                surface_border: 0xFF353539,
                card_bg: 0xFF2C2C2F,
                card_border: 0xFF3E3E43,
                subcard_bg: 0xFF202023,
                track_bg: 0xFF3A3A3F,
                drawer_bg: 0xFF222225,
                drawer_border: 0xFF404045,
                flyout_bg: 0xFF232326,
                flyout_border: 0xFF3E3E43,
                button_bg: 0xFF333337,
                button_hover_bg: 0xFF3E3E43,
                button_border: 0xFF4A4A50,
                divider: 0xFF343438,
                battery_shell_bg: 0xFF19191B,
                battery_shell_border: 0xFF7A7A82,
                accent_primary: 0xFF6EA8D8,
                accent_battery: 0xFF73BA94,
                accent_rest: 0xFF9F96C9,
                accent_gold: 0xFF6EA8D8,
                text_primary: 0xFFF2F2F5,
                text_secondary: 0xFFA5A5AE,
                text_muted: 0xFF7C7C85,
            },
            // 7. Christmas Winter Night (Deep Matte Evergreen + Animated Falling Snowflakes)
            ThemeId::Christmas => ThemePalette {
                id: self,
                is_light: false,
                festive: FestiveKind::Christmas,
                festive_badge: "圣诞冬夜",
                window_bg: 0xFF111D18,
                surface_bg: 0xFF16261F,
                surface_border: 0xFF284337,
                card_bg: 0xFF1D3028,
                card_border: 0xFF315143,
                subcard_bg: 0xFF14221C,
                track_bg: 0xFF284236,
                drawer_bg: 0xFF16251E,
                drawer_border: 0xFF345748,
                flyout_bg: 0xFF172720,
                flyout_border: 0xFF325445,
                button_bg: 0xFF243B31,
                button_hover_bg: 0xFF2D483C,
                button_border: 0xFF3B5E4E,
                divider: 0xFF274035,
                battery_shell_bg: 0xFF0F1915,
                battery_shell_border: 0xFF6B9180,
                accent_primary: 0xFFE2C181,
                accent_battery: 0xFF76C797,
                accent_rest: 0xFFD47E88,
                accent_gold: 0xFFE2C181,
                text_primary: 0xFFF3F8F5,
                text_secondary: 0xFFA8C1B5,
                text_muted: 0xFF789688,
            },
            // 8. Spring Festival Lacquer & Gold (Deep Matte Crimson)
            ThemeId::SpringFestival => ThemePalette {
                id: self,
                is_light: false,
                festive: FestiveKind::SpringFestival,
                festive_badge: "新春赤金",
                window_bg: 0xFF1F0E10,
                surface_bg: 0xFF281316,
                surface_border: 0xFF4D2A2C,
                card_bg: 0xFF31181C,
                card_border: 0xFF5D3432,
                subcard_bg: 0xFF231013,
                track_bg: 0xFF482427,
                drawer_bg: 0xFF261215,
                drawer_border: 0xFF653A34,
                flyout_bg: 0xFF281316,
                flyout_border: 0xFF5F3632,
                button_bg: 0xFF3A1D21,
                button_hover_bg: 0xFF462328,
                button_border: 0xFF683B35,
                divider: 0xFF492729,
                battery_shell_bg: 0xFF1B0C0E,
                battery_shell_border: 0xFF9F7A70,
                accent_primary: 0xFFE6C27A,
                accent_battery: 0xFF78C2B0,
                accent_rest: 0xFFDA9175,
                accent_gold: 0xFFE6C27A,
                text_primary: 0xFFFFF6EE,
                text_secondary: 0xFFD4B5AA,
                text_muted: 0xFFA17E74,
            },
        }
    }
}

#[derive(Clone, Copy, Debug)]
#[allow(dead_code)]
pub struct ThemePalette {
    pub id: ThemeId,
    pub is_light: bool,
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
    pub button_bg: u32,
    pub button_hover_bg: u32,
    pub button_border: u32,
    pub divider: u32,
    pub battery_shell_bg: u32,
    pub battery_shell_border: u32,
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

/// Morandi-tuned thermal load color ramp (adapts cleanly for light vs dark surfaces).
pub fn load_color_for(watts: f64, is_light: bool) -> u32 {
    if is_light {
        if watts < 15.0 {
            0xFF3E8E7B // Muted sage-teal
        } else if watts < 35.0 {
            0xFF47789E // Muted fjord blue
        } else if watts < 60.0 {
            0xFFC27E3A // Warm ochre amber
        } else {
            0xFFC45C66 // Muted brick rose
        }
    } else if watts < 15.0 {
        0xFF75BFA8 // Soft sage-teal
    } else if watts < 35.0 {
        0xFF7EA9CA // Mist blue
    } else if watts < 60.0 {
        0xFFDCA15D // Soft warm amber
    } else {
        0xFFD87E88 // Muted dusty rose-coral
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
        assert_eq!(ThemeId::from_key("obsidian"), ThemeId::MorandiMist);
        assert_eq!(ThemeId::from_key("Ocean"), ThemeId::MorandiMist);
        assert_eq!(ThemeId::from_key("Pine"), ThemeId::MorandiSage);
        assert_eq!(ThemeId::from_key("Slate"), ThemeId::MacGraphite);
        assert_eq!(ThemeId::from_key("morandi_oat"), ThemeId::MorandiOat);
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
