//! # taskmanager-core
//!
//! The target-agnostic core of TaskManager, a task manager and system monitor (see
//! `docs/PLAN.md`). Both shells build the same app from here:
//!
//! - `taskmanager-native` opens a window, makes an [`AppState`] (start page, theme, OS
//!   appearance) and calls [`build_app`];
//! - `taskmanager-wasm` does the same on a browser canvas.
//!
//! Nothing here is platform-specific (no `cfg(target_os)`); OS code lives in the native
//! shell.
//!
//! Modules:
//! - [`fonts`] — theme + font installation, font sizes and the Font Awesome code points.
//! - [`format`] — human-readable bytes, rates, percentages, temperatures and durations.
//! - [`page`] — the destinations: ids, titles, sidebar labels and icons.
//! - [`platform`] — the platform seam: `TelemetryProvider` and `PlatformServices` traits.
//! - [`process`] — `ProcessKey`, the process table, grouping and the parent/child tree.
//! - [`reading`] — `Reading<T>`: a measured value, or why there is none.
//! - [`state`] — `AppState`: current page, theme, sidebar, status line.
//! - [`telemetry`] — `Snapshot`, `MachineInfo`, `History`, `HistoryStore`, `SampleProducer`,
//!   `TelemetryState` and `Sampler`.
//! - [`theme`] — Light / Dark / Match System and the channel colours.
//! - [`ui`] — the widget tree: the window chrome and the page host.

pub mod fonts;
pub mod format;
pub mod language;
pub mod page;
pub mod platform;
pub mod process;
pub mod reading;
pub mod settings;
pub mod state;
pub mod telemetry;
pub mod theme;
pub mod ui;

use agg_gui::App;

pub use fonts::{install_theme_and_fonts, Fonts};
pub use page::{Page, ProcessorBrand};
pub use platform::{ActionError, PlatformServices, ProviderHealth, TelemetryProvider};
pub use process::{Pid, ProcessKey, ProcessTable};
pub use reading::Reading;
pub use state::AppState;
pub use telemetry::{
    History, HistoryStore, MachineInfo, SampleProducer, Sampler, SeriesId, Snapshot, TelemetryState,
};
pub use theme::ThemeChoice;

/// The product name: window title, logo and status line.
pub const APP_TITLE: &str = "TaskManager";

/// Build the whole app over `state`. Call [`install_theme_and_fonts`] first; this then
/// installs the look `state`'s theme choice resolves to.
pub fn build_app(state: &AppState, fonts: &Fonts) -> App {
    build_app_with(state, fonts, Vec::new())
}

/// [`build_app`] with `overlays` stacked above the app: sheets a shell owns, such as the native
/// shell's crash-report prompt (the crash reporter is native-only, so the core does not
/// depend on it).
pub fn build_app_with(
    state: &AppState,
    fonts: &Fonts,
    overlays: Vec<Box<dyn agg_gui::Widget>>,
) -> App {
    state.apply_theme();
    let mut root = ui::build_root(state, fonts);
    if !overlays.is_empty() {
        let mut stack = agg_gui::Stack::new().add(root);
        for overlay in overlays {
            stack = stack.add(overlay);
        }
        root = Box::new(stack);
    }
    App::new(root)
}

/// Give layout, plots and linked readouts one UI timestamp per frame.
/// Restore the host clock before it checks deadlines, so a slow paint
/// can go straight to the next due frame without delaying input or sampling.
pub fn paint_frame(draw: impl FnOnce()) {
    let _frame = agg_gui::clock::scoped_virtual(None);
    draw();
}
