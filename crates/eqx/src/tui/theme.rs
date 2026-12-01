use ratatui::style::Color;
use ratatui::widgets::BorderType;
use serde::{Deserialize, Serialize};

use eqx_dsp::FilterType;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ThemeKind {
    #[default]
    Eqx,
    StudioDark,
    Catppuccin,
    TokyoNight,
    Nord,
    HighContrast,
    Plain,
}

impl ThemeKind {
    pub const ALL: [ThemeKind; 7] = [
        ThemeKind::Eqx,
        ThemeKind::StudioDark,
        ThemeKind::Catppuccin,
        ThemeKind::TokyoNight,
        ThemeKind::Nord,
        ThemeKind::HighContrast,
        ThemeKind::Plain,
    ];

    pub fn name(self) -> &'static str {
        match self {
            ThemeKind::Eqx => "eqx",
            ThemeKind::StudioDark => "Studio Dark",
            ThemeKind::Catppuccin => "Catppuccin",
            ThemeKind::TokyoNight => "Tokyo Night",
            ThemeKind::Nord => "Nord",
            ThemeKind::HighContrast => "High Contrast",
            ThemeKind::Plain => "Plain",
        }
    }

    pub fn next(self) -> Self {
        let i = Self::ALL.iter().position(|t| *t == self).unwrap_or(0);
        Self::ALL[(i + 1) % Self::ALL.len()]
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub kind: ThemeKind,
    pub fg: Color,
    pub muted: Color,
    pub accent: Color,
    pub border_active: Color,
    pub border_idle: Color,
    pub curve: Color,
    pub band_highlight: Color,
    pub fft: Color,
    pub meter_low: Color,
    pub meter_mid: Color,
    pub meter_high: Color,
    pub gr: Color,
    pub clip: Color,
    pub warn: Color,
    pub sel_bg: Color,
    pub sel_fg: Color,
    pub border_type: BorderType,
}

impl Theme {
    pub fn from_kind(kind: ThemeKind) -> Self {
        match kind {
            ThemeKind::Eqx => Self::eqx(load_accent()),
            ThemeKind::StudioDark => Self {
                kind,
                fg: Color::Rgb(228, 232, 240),
                muted: Color::Rgb(118, 128, 148),
                accent: Color::Rgb(56, 189, 248),
                border_active: Color::Rgb(56, 189, 248),
                border_idle: Color::Rgb(65, 73, 92),
                curve: Color::Rgb(34, 211, 238),
                band_highlight: Color::Rgb(250, 204, 21),
                fft: Color::Rgb(147, 51, 234),
                meter_low: Color::Rgb(34, 197, 94),
                meter_mid: Color::Rgb(234, 179, 8),
                meter_high: Color::Rgb(239, 68, 68),
                gr: Color::Rgb(249, 115, 22),
                clip: Color::Rgb(239, 68, 68),
                warn: Color::Rgb(250, 204, 21),
                sel_bg: Color::Rgb(30, 64, 115),
                sel_fg: Color::Rgb(248, 250, 252),
                border_type: BorderType::Rounded,
            },
            ThemeKind::Catppuccin => Self {
                kind,
                fg: Color::Rgb(205, 214, 244),
                muted: Color::Rgb(127, 132, 156),
                accent: Color::Rgb(137, 180, 250),
                border_active: Color::Rgb(137, 180, 250),
                border_idle: Color::Rgb(88, 91, 112),
                curve: Color::Rgb(148, 226, 213),
                band_highlight: Color::Rgb(249, 226, 175),
                fft: Color::Rgb(203, 166, 247),
                meter_low: Color::Rgb(166, 227, 161),
                meter_mid: Color::Rgb(249, 226, 175),
                meter_high: Color::Rgb(243, 139, 168),
                gr: Color::Rgb(250, 179, 135),
                clip: Color::Rgb(243, 139, 168),
                warn: Color::Rgb(249, 226, 175),
                sel_bg: Color::Rgb(69, 71, 90),
                sel_fg: Color::Rgb(205, 214, 244),
                border_type: BorderType::Rounded,
            },
            ThemeKind::TokyoNight => Self {
                kind,
                fg: Color::Rgb(192, 202, 245),
                muted: Color::Rgb(86, 95, 137),
                accent: Color::Rgb(122, 162, 247),
                border_active: Color::Rgb(125, 207, 255),
                border_idle: Color::Rgb(59, 66, 97),
                curve: Color::Rgb(115, 218, 202),
                band_highlight: Color::Rgb(224, 175, 104),
                fft: Color::Rgb(187, 154, 247),
                meter_low: Color::Rgb(158, 206, 106),
                meter_mid: Color::Rgb(224, 175, 104),
                meter_high: Color::Rgb(247, 118, 142),
                gr: Color::Rgb(255, 158, 100),
                clip: Color::Rgb(247, 118, 142),
                warn: Color::Rgb(224, 175, 104),
                sel_bg: Color::Rgb(41, 46, 66),
                sel_fg: Color::Rgb(192, 202, 245),
                border_type: BorderType::Rounded,
            },
            ThemeKind::Nord => Self {
                kind,
                fg: Color::Rgb(236, 239, 244),
                muted: Color::Rgb(129, 161, 193),
                accent: Color::Rgb(136, 192, 208),
                border_active: Color::Rgb(136, 192, 208),
                border_idle: Color::Rgb(76, 86, 106),
                curve: Color::Rgb(143, 188, 187),
                band_highlight: Color::Rgb(235, 203, 139),
                fft: Color::Rgb(180, 142, 173),
                meter_low: Color::Rgb(163, 190, 140),
                meter_mid: Color::Rgb(235, 203, 139),
                meter_high: Color::Rgb(191, 97, 106),
                gr: Color::Rgb(208, 135, 112),
                clip: Color::Rgb(191, 97, 106),
                warn: Color::Rgb(235, 203, 139),
                sel_bg: Color::Rgb(59, 66, 82),
                sel_fg: Color::Rgb(236, 239, 244),
                border_type: BorderType::Rounded,
            },
            ThemeKind::HighContrast => Self {
                kind,
                fg: Color::White,
                muted: Color::Gray,
                accent: Color::Cyan,
                border_active: Color::Yellow,
                border_idle: Color::DarkGray,
                curve: Color::LightCyan,
                band_highlight: Color::LightYellow,
                fft: Color::LightMagenta,
                meter_low: Color::LightGreen,
                meter_mid: Color::Yellow,
                meter_high: Color::LightRed,
                gr: Color::LightRed,
                clip: Color::Red,
                warn: Color::Yellow,
                sel_bg: Color::Blue,
                sel_fg: Color::White,
                border_type: BorderType::Plain,
            },
            ThemeKind::Plain => Self {
                kind,
                fg: Color::Reset,
                muted: Color::DarkGray,
                accent: Color::White,
                border_active: Color::White,
                border_idle: Color::DarkGray,
                curve: Color::White,
                band_highlight: Color::White,
                fft: Color::DarkGray,
                meter_low: Color::White,
                meter_mid: Color::White,
                meter_high: Color::White,
                gr: Color::Gray,
                clip: Color::White,
                warn: Color::White,
                sel_bg: Color::DarkGray,
                sel_fg: Color::White,
                border_type: BorderType::Plain,
            },
        }
    }

    pub fn eqx(accent: Color) -> Self {
        let ink = Color::Rgb(245, 242, 235);
        Self {
            kind: ThemeKind::Eqx,
            fg: ink,
            muted: Color::Rgb(140, 138, 133),
            accent,
            border_active: accent,
            border_idle: Color::Rgb(61, 61, 66),
            curve: accent,
            band_highlight: ink,
            fft: Color::Rgb(88, 88, 94),
            meter_low: Color::Rgb(189, 186, 179),
            meter_mid: accent,
            meter_high: Color::Rgb(255, 69, 58),
            gr: accent,
            clip: Color::Rgb(255, 69, 58),
            warn: Color::Rgb(255, 179, 64),
            sel_bg: Color::Rgb(38, 38, 43),
            sel_fg: ink,
            border_type: BorderType::Plain,
        }
    }

    pub fn filter_color(&self, kind: FilterType) -> Color {
        if self.kind == ThemeKind::Plain {
            return Color::Reset;
        }
        match kind {
            FilterType::Peak => self.curve,
            FilterType::LowShelf | FilterType::HighShelf => self.accent,
            FilterType::LowPass | FilterType::HighPass => self.warn,
            FilterType::BandPass | FilterType::Notch => self.gr,
            FilterType::AllPass | FilterType::TiltShelf => self.fft,
        }
    }
}

#[derive(Serialize, Deserialize, Default)]
struct UiPrefs {
    #[serde(default)]
    theme: ThemeKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    accent: Option<String>,
    #[serde(flatten)]
    rest: toml::Table,
}

fn prefs_path() -> std::path::PathBuf {
    crate::proto::config_dir().join("ui.toml")
}

fn load_prefs() -> UiPrefs {
    if let Ok(t) = std::fs::read_to_string(prefs_path()) {
        return toml::from_str(&t).unwrap_or_default();
    }
    if cfg!(test) {
        return UiPrefs::default();
    }
    let legacy = crate::proto::config_dir().join("ui.json");
    let Some(theme) = std::fs::read_to_string(&legacy)
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| serde_json::from_value::<ThemeKind>(v.get("theme")?.clone()).ok())
    else {
        return UiPrefs::default();
    };
    let p = UiPrefs { theme, ..Default::default() };
    save_prefs(&p);
    if prefs_path().exists() {
        let _ = std::fs::remove_file(legacy);
    }
    p
}

fn save_prefs(p: &UiPrefs) {
    let _ = std::fs::create_dir_all(crate::proto::config_dir());
    if let Ok(t) = toml::to_string(p) {
        let _ = std::fs::write(prefs_path(), t);
    }
}

pub const ACCENT_NAMES: [&str; 3] = ["orange", "blue", "system"];

pub fn parse_accent(s: &str) -> Option<Color> {
    match s.trim().to_ascii_lowercase().as_str() {
        "orange" | "" => Some(Color::Rgb(255, 107, 61)),
        "blue" => Some(Color::Rgb(47, 107, 255)),
        "system" => Some(system_accent()),
        hex => {
            let h = hex.strip_prefix('#')?;
            if h.len() != 6 {
                return None;
            }
            let v = u32::from_str_radix(h, 16).ok()?;
            Some(Color::Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8))
        }
    }
}

fn system_accent() -> Color {
    let out = std::process::Command::new("defaults").args(["read", "-g", "AppleAccentColor"]).output().ok();
    let v = out.filter(|o| o.status.success()).and_then(|o| String::from_utf8_lossy(&o.stdout).trim().parse::<i32>().ok());
    match v {
        Some(-1) => Color::Rgb(152, 152, 157),
        Some(0) => Color::Rgb(255, 69, 58),
        Some(1) => Color::Rgb(255, 159, 10),
        Some(2) => Color::Rgb(255, 214, 10),
        Some(3) => Color::Rgb(50, 215, 75),
        Some(5) => Color::Rgb(191, 90, 242),
        Some(6) => Color::Rgb(255, 55, 95),
        _ => Color::Rgb(10, 132, 255),
    }
}

pub fn load_accent() -> Color {
    load_prefs().accent.as_deref().and_then(parse_accent).unwrap_or(Color::Rgb(255, 107, 61))
}

pub fn save_accent(value: &str) {
    if cfg!(test) {
        return;
    }
    let mut p = load_prefs();
    p.accent = Some(value.trim().to_ascii_lowercase());
    save_prefs(&p);
}

pub fn load_theme() -> Theme {
    Theme::from_kind(load_prefs().theme)
}

pub fn save_theme(kind: ThemeKind) {
    if cfg!(test) {
        return;
    }
    let mut p = load_prefs();
    p.theme = kind;
    save_prefs(&p);
}

#[cfg(test)]
pub fn roundtrip_prefs(t: &str) -> String {
    toml::to_string(&toml::from_str::<UiPrefs>(t).unwrap()).unwrap()
}
