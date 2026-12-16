//! Portable preference schema. Shells supply storage, the core owns defaults
//! and validates every enum when loading a saved profile.
use crate::{format::TemperatureUnit, ThemeChoice};
use serde::{Deserialize, Serialize};

/// The native close handler and the Settings caption share this decision.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CloseAction {
    Exit,
    Hide,
    Minimize,
}
pub fn closing(hide: bool, can_restore: bool) -> CloseAction {
    match (hide, can_restore) {
        (false, _) => CloseAction::Exit,
        (true, true) => CloseAction::Hide,
        (true, false) => CloseAction::Minimize,
    }
}

/// Live sampling and animation run on independent clocks. The interval
/// changes the spacing of new readings, including those saved in a trace.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SampleInterval {
    Half,
    #[default]
    One,
    Two,
    Three,
    Four,
    Five,
}

impl SampleInterval {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Half => "500 ms",
            Self::One => "1 s",
            Self::Two => "2 s",
            Self::Three => "3 s",
            Self::Four => "4 s",
            Self::Five => "5 s",
        }
    }

    pub fn duration(self) -> std::time::Duration {
        std::time::Duration::from_millis(match self {
            Self::Half => 500,
            Self::One => 1000,
            Self::Two => 2000,
            Self::Three => 3000,
            Self::Four => 4000,
            Self::Five => 5000,
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum MeterIcon {
    #[default]
    Off,
    Cpu,
    Memory,
    /// Keep the original serialized CPU + memory preference.
    Both,
    Gpu,
    CpuGpu,
    GpuMemory,
    All,
}

pub trait SettingsStore {
    /// Platform preferences for a new profile or when storage cannot be read.
    /// Loading these defaults never writes a profile.
    fn defaults(&self) -> Settings {
        Settings::default()
    }
    fn load(&self) -> Result<Option<String>, String>;
    fn save(&self, json: &str) -> Result<(), String>;
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Motion {
    Off,
    Fps30,
    #[default]
    Fps60,
    Fps120,
}
impl Motion {
    pub fn fps(self) -> u32 {
        match self {
            Self::Off => 0,
            Self::Fps30 => 30,
            Self::Fps60 => 60,
            Self::Fps120 => 120,
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Span {
    #[default]
    Normal,
    Double,
    Quad,
}
impl Span {
    pub fn factor(self) -> usize {
        match self {
            Self::Normal => 1,
            Self::Double => 2,
            Self::Quad => 4,
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum DisplayFont {
    #[default]
    NotoSans,
    CascadiaCode,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Spacing {
    #[default]
    Fit,
    Px2,
    Px4,
    Px8,
    Px12,
    Px16,
    Uniform,
}
impl Spacing {
    pub fn pixels(self) -> Option<usize> {
        match self {
            Self::Fit | Self::Uniform => None,
            Self::Px2 => Some(2),
            Self::Px4 => Some(4),
            Self::Px8 => Some(8),
            Self::Px12 => Some(12),
            Self::Px16 => Some(16),
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub language: crate::language::Language,
    pub theme: ThemeChoice,
    pub temperature: TemperatureUnit,
    pub motion: Motion,
    /// Older profiles store only a rate. Preserve those explicit choices.
    pub follow_system_motion: bool,
    pub interval: SampleInterval,
    pub smooth: bool,
    pub dashed: bool,
    pub colored: bool,
    pub compress: bool,
    pub span: Span,
    pub spacing: Spacing,
    pub display_font: DisplayFont,
    pub show_self: bool,
    pub per_core: bool,
    pub floating_settings: bool,
    pub always_on_top: bool,
    pub global_shortcut: bool,
    pub check_at_launch: bool,
    pub live_icon: MeterIcon,
    pub tray: MeterIcon,
    pub hide_on_close: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            language: Default::default(),
            theme: ThemeChoice::System,
            temperature: TemperatureUnit::Celsius,
            motion: Motion::default(),
            follow_system_motion: false,
            interval: SampleInterval::default(),
            smooth: true,
            dashed: false,
            colored: true,
            compress: false,
            span: Span::Normal,
            spacing: Spacing::Fit,
            display_font: DisplayFont::NotoSans,
            show_self: true,
            per_core: false,
            floating_settings: false,
            always_on_top: false,
            global_shortcut: false,
            check_at_launch: false,
            live_icon: MeterIcon::Off,
            tray: MeterIcon::Off,
            hide_on_close: false,
        }
    }
}
impl Settings {
    pub fn system_defaults(reduced: bool) -> Self {
        Self {
            follow_system_motion: true,
            motion: if reduced {
                Motion::Off
            } else {
                Motion::default()
            },
            ..Self::default()
        }
    }

    /// Overlays need a second visual cue when all lines use the same ink.
    pub(crate) fn dashed_overlay(self) -> bool {
        self.dashed || !self.colored
    }

    pub(crate) fn visible(self, history: &crate::History) -> Vec<crate::Reading<f32>> {
        history.compressed(self.columns(), self.regions())
    }
    pub(crate) fn regions(self) -> usize {
        if self.compress {
            4
        } else {
            1
        }
    }
    pub fn columns(self) -> usize {
        60 * self.span.factor()
    }
    pub fn history_label(self) -> String {
        if self.language == crate::language::Language::Spanish {
            let n = self.columns();
            return match (self.spacing.pixels(), self.compress) {
                (Some(px), true) => format!("Hasta {n} columnas comprimidas · {px} px"),
                (Some(px), false) => format!("Hasta {n} muestras · {px} px"),
                (None, true) => format!("{n} columnas · comprimidas"),
                (None, false) => format!("{n} muestras"),
            };
        }
        if let Some(px) = self.spacing.pixels() {
            let unit = if self.compress {
                "compressed columns"
            } else {
                "samples"
            };
            return format!("Up to {} {unit} · {px} px", self.columns());
        }
        if self.compress {
            format!("{} columns · compressed", self.columns())
        } else {
            format!("{} samples", self.columns())
        }
    }
    pub fn degrees(self, c: f32) -> f32 {
        match self.temperature {
            TemperatureUnit::Celsius => c,
            TemperatureUnit::Fahrenheit => c * 1.8 + 32.,
        }
    }
}
