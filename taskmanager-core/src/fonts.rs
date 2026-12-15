//! Theme and fonts, installed once at startup by every shell (and by the headless tests) so
//! native, web and tests render with the same setup, plus the font sizes and the Font
//! Awesome code points the widgets use.
//!
//! The UI face is agg-gui's bundled Noto Sans with its standard fallback chain, which puts
//! Font Awesome 4.7 behind it: an icon is just its code point drawn as ordinary text. The
//! code points the app uses are named in [`fa`]. The look installed here is agg-gui's Light
//! visuals, a neutral starting point: `build_app` then installs the look the user's Light /
//! Dark / Match System choice resolves to (`theme.rs`, `state/theme.rs`).

use std::sync::Arc;

use agg_gui::fonts::{standard_ui_font, FONT_AWESOME_4_7};
use agg_gui::text::Font;
use agg_gui::theme::{set_visuals, Visuals};
use agg_gui::{font_settings, set_device_scale};

/// Point size of a page title ("Summary", "Performance", …) in the title row.
pub const TITLE_FONT_SIZE: f64 = 32.0;

/// Point size of a sidebar row's label (and the footer's Settings label).
pub const SIDEBAR_FONT_SIZE: f64 = 14.0;

/// Point size of a sidebar row's icon.
pub const SIDEBAR_ICON_SIZE: f64 = 14.0;

/// Point size of the sidebar's small-caps group divider ("MORE").
pub const DIVIDER_FONT_SIZE: f64 = 10.5;

/// Point size of the status bar's text.
pub const STATUS_FONT_SIZE: f64 = 13.0;

/// Point size of the word in the sidebar logo.
pub const LOGO_FONT_SIZE: f64 = 21.0;

/// Font Awesome 4.7 code points used by the app (checked against the bundled face in the
/// tests below).
pub mod fa {
    /// fa-tachometer (alias fa-dashboard) — Summary.
    pub const TACHOMETER: char = '\u{f0e4}';
    /// fa-heartbeat — Performance.
    pub const HEARTBEAT: char = '\u{f21e}';
    /// fa-list-alt — Processes.
    pub const LIST_ALT: char = '\u{f022}';
    /// fa-info-circle — System Info, and the notice banner.
    pub const INFO_CIRCLE: char = '\u{f05a}';
    /// fa-power-off — Startup apps.
    pub const POWER_OFF: char = '\u{f011}';
    /// fa-users — Users.
    pub const USERS: char = '\u{f0c0}';
    /// fa-cogs — Services.
    pub const COGS: char = '\u{f085}';
    /// fa-line-chart — Power & Freq.
    pub const LINE_CHART: char = '\u{f201}';
    /// fa-microchip — Processor.
    pub const MICROCHIP: char = '\u{f2db}';
    /// fa-paper-plane — Flight Recorder.
    pub const PAPER_PLANE: char = '\u{f1d8}';
    /// fa-globe — Connections.
    pub const GLOBE: char = '\u{f0ac}';
    /// fa-th-large — Installed Apps.
    pub const TH_LARGE: char = '\u{f009}';
    /// fa-cube — Drivers.
    pub const CUBE: char = '\u{f1b2}';
    /// fa-pie-chart — Disk Space.
    pub const PIE_CHART: char = '\u{f200}';
    /// fa-clock-o — Benchmarks.
    pub const CLOCK_O: char = '\u{f017}';
    /// fa-cog — Settings.
    pub const COG: char = '\u{f013}';
    /// fa-paint-brush — Colors.
    pub const PAINT_BRUSH: char = '\u{f1fc}';
    /// fa-columns — show / hide the sidebar.
    pub const COLUMNS: char = '\u{f0db}';
    /// fa-sun-o — switch to the light theme.
    pub const SUN_O: char = '\u{f185}';
    /// fa-moon-o — switch to the dark theme.
    pub const MOON_O: char = '\u{f186}';
    /// fa-circle — the status bar's status dot.
    pub const CIRCLE: char = '\u{f111}';

    pub const PLUG: char = '\u{f1e6}';
    pub const BATTERY_FULL: char = '\u{f240}';
    pub const BOLT: char = '\u{f0e7}';
    pub const THERMOMETER_HALF: char = '\u{f2c9}';
    pub const DESKTOP: char = '\u{f108}';
    pub const TELEVISION: char = '\u{f26c}';
    pub const CUBES: char = '\u{f1b3}';
    pub const HDD_O: char = '\u{f0a0}';
    pub const LAPTOP: char = '\u{f109}';

    pub const DOWNLOAD: char = '\u{f019}';
    pub const CALENDAR: char = '\u{f073}';
    pub const COMMENTS: char = '\u{f086}';
    pub const CODE: char = '\u{f121}';
    pub const CHECK: char = '\u{f00c}';
    pub const ARROW_DOWN: char = '\u{f063}';
    pub const ARROW_UP: char = '\u{f062}';
    pub const STEP_BACKWARD: char = '\u{f048}';
    pub const STEP_FORWARD: char = '\u{f051}';
    /// Every code point above, for the coverage test.
    pub const FILES_O: char = '\u{f0c5}';
    pub const FOLDER_OPEN: char = '\u{f07c}';
    pub const STOP: char = '\u{f04d}';
    pub const TIMES_CIRCLE: char = '\u{f057}';
    pub const SHIELD: char = '\u{f132}';
    pub const EXCHANGE: char = '\u{f0ec}';
    pub const ALL: [char; 45] = [
        SHIELD,
        EXCHANGE,
        FILES_O,
        FOLDER_OPEN,
        STOP,
        TIMES_CIRCLE,
        STEP_BACKWARD,
        STEP_FORWARD,
        ARROW_DOWN,
        ARROW_UP,
        CALENDAR,
        COMMENTS,
        CODE,
        CHECK,
        TACHOMETER,
        HEARTBEAT,
        LIST_ALT,
        INFO_CIRCLE,
        POWER_OFF,
        USERS,
        COGS,
        LINE_CHART,
        MICROCHIP,
        PAPER_PLANE,
        GLOBE,
        TH_LARGE,
        CUBE,
        PIE_CHART,
        CLOCK_O,
        COG,
        PAINT_BRUSH,
        COLUMNS,
        SUN_O,
        MOON_O,
        CIRCLE,
        PLUG,
        BATTERY_FULL,
        BOLT,
        THERMOMETER_HALF,
        DESKTOP,
        TELEVISION,
        CUBES,
        HDD_O,
        LAPTOP,
        DOWNLOAD,
    ];
}

/// The faces the widgets draw with.
#[derive(Clone)]
pub struct Fonts {
    /// Noto Sans with Font Awesome as fallback; used for all text and inline icons.
    pub ui: Arc<Font>,
    /// Font Awesome alone, for `Button::with_icon`.
    pub icons: Arc<Font>,
    pub(crate) mono: Arc<Font>,
    pub(crate) shared_text_cache: bool,
    pub(crate) language: crate::language::Language,
}
impl Fonts {
    /// Let a renderer with its own text mask cache reuse labels across
    /// page rebuilds. Software views keep a bitmap per label by default.
    pub fn with_shared_text_cache(mut self) -> Self {
        self.shared_text_cache = true;
        self
    }

    pub(crate) fn tr<'a>(&self, text: &'a str) -> &'a str {
        self.language.text(text)
    }
    pub(crate) fn localized(&self, state: &crate::AppState) -> Self {
        Self {
            language: state.settings().language,
            ..self.clone()
        }
    }
    pub(crate) fn display(&self, style: crate::settings::Settings) -> Arc<Font> {
        match style.display_font {
            crate::settings::DisplayFont::NotoSans => self.ui.clone(),
            crate::settings::DisplayFont::CascadiaCode => self.mono.clone(),
        }
    }
}

/// Install the Light look and the UI font for a display at `device_scale`, returning the
/// fonts the widget tree is built with.
pub fn install_theme_and_fonts(device_scale: f64) -> Result<Fonts, &'static str> {
    set_device_scale(device_scale);
    set_visuals(Visuals::light());
    let ui = Arc::new(standard_ui_font());
    let icons = Arc::new(Font::from_slice(FONT_AWESOME_4_7)?);
    font_settings::set_system_font(Some(Arc::clone(&ui)));
    let mono = Arc::new(
        Font::from_slice(include_bytes!("../assets/CascadiaCode.ttf"))?.with_fallback(ui.clone()),
    );
    Ok(Fonts {
        ui,
        icons,
        mono,
        shared_text_cache: false,
        language: Default::default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fonts_cover_the_text_and_icons_the_app_draws() {
        let fonts = install_theme_and_fonts(1.0).expect("bundled fonts load");
        for ch in "TaskManager 0123456789.:% °C °F B KB/sec MB GB TB d h min s — ·".chars() {
            assert!(fonts.ui.has_glyph(ch), "UI font is missing {ch:?}");
        }
        for icon in fa::ALL {
            assert!(
                fonts.icons.has_glyph(icon),
                "Font Awesome is missing U+{:04X}",
                icon as u32
            );
            assert!(fonts.ui.has_glyph(icon), "UI fallback chain misses an icon");
        }
    }

    #[test]
    fn icon_code_points_are_distinct() {
        for (i, a) in fa::ALL.iter().enumerate() {
            for b in &fa::ALL[i + 1..] {
                assert_ne!(a, b, "duplicate icon U+{:04X}", *a as u32);
            }
        }
    }
}
