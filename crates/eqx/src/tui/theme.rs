use ratatui::style::Color;
use ratatui::widgets::BorderType;
use serde::{Deserialize, Serialize};

use eqx_dsp::FilterType;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ThemeKind {
    #[default]
    StudioDark,
    Catppuccin,
    TokyoNight,
    Nord,
    HighContrast,
    Plain,
}

impl ThemeKind {
    pub const ALL: [ThemeKind; 6] = [
        ThemeKind::StudioDark,
        ThemeKind::Catppuccin,
        ThemeKind::TokyoNight,
        ThemeKind::Nord,
        ThemeKind::HighContrast,
        ThemeKind::Plain,
    ];

    pub fn name(self) -> &'static str {
        match self {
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
    theme: ThemeKind,
}

pub fn load_theme() -> Theme {
    let path = crate::proto::config_dir().join("ui.json");
    let kind = std::fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str::<UiPrefs>(&t).ok())
        .map(|p| p.theme)
        .unwrap_or_default();
    Theme::from_kind(kind)
}

pub fn save_theme(kind: ThemeKind) {
    let dir = crate::proto::config_dir();
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(t) = serde_json::to_string_pretty(&UiPrefs { theme: kind }) {
        let _ = std::fs::write(dir.join("ui.json"), t);
    }
}
