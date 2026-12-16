//! Application state shared by the widget tree, the shells and the tests.
//!
//! The UI runs on one thread (the browser main thread on wasm), so state lives in one `Rc`:
//! widgets hold clones of [`AppState`] and read it when they are (re)built, and tests drive
//! the same state directly. One counter per kind of change tells the widget tree what to
//! rebuild, so a change rebuilds only the parts that show it:
//!
//! - [`AppState::page_version`]: the page or the processor brand (which names a page)
//!   changed; the page host, the title row and the sidebar rows watch it.
//! - [`AppState::sidebar_version`]: the sidebar was shown or hidden; only the title row's
//!   toggle (its tooltip says which way it goes) watches it. The sidebar itself is shown or
//!   hidden by sliding the panel according to the flag, without any rebuild.
//! - [`AppState::status_version`]: the status line changed; the status bar watches it.
//! - [`AppState::theme_version`]: a look was installed; the whole window row, built with
//!   theme colours, watches it.
//!
//! Every change also asks agg-gui for a frame, since the shells repaint only on demand.
//!
//! The monitor owns live readings and history. Other state includes the current
//! [`Page`], whether the sidebar is shown, the
//! [`ProcessorBrand`] the platform reported (it names the Processor page) and the status
//! line. The theme (choice, OS appearance, installing the look) is in `state/theme.rs`.

mod browse;
pub(crate) use browse::{Browse, DiskScope};
pub(crate) mod diagnostics;
mod monitor;
mod preferences;
pub(crate) use preferences::SettingsLocation;
pub mod recorder;
pub mod system;
mod theme;
mod trace_index;
pub mod updates;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use crate::page::{Page, ProcessorBrand};
use crate::APP_TITLE;

/// How the status bar's dot is coloured.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StatusLevel {
    /// Nothing to report on (a dim dot).
    #[default]
    Neutral,
    /// Everything that should be measured is being measured (green).
    Healthy,
    /// Some readings are unavailable (orange).
    Degraded,
}

/// The status bar's left side: a dot and a line of text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatusLine {
    pub level: StatusLevel,
    pub text: String,
}

/// See the module docs.
#[derive(Clone)]
pub struct AppState {
    inner: Rc<Inner>,
}

/// Remember the chosen CPU presentation across launches.
#[derive(Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub(crate) enum CpuMode {
    Overall,
    Classes,
    #[default]
    Logical,
    Numa,
}

struct Inner {
    system: system::System,
    recorder: recorder::Recorder,
    updates: updates::Updates,
    benchmark_reset: Cell<u64>,
    download_job: Cell<Option<crate::platform::benchmark::StartDownload>>,
    gpu_job: Cell<Option<crate::platform::benchmark::StartGpu>>,
    disk_job: Cell<Option<crate::platform::benchmark::StartDisk>>,
    cpu_job: Cell<Option<crate::platform::benchmark::StartCpu>>,
    preferences: preferences::Preferences,
    diagnostics: RefCell<diagnostics::Diagnostics>,
    page: Cell<Page>,
    before_settings: Cell<Page>,
    browse: RefCell<Rc<Browse>>,
    page_changed_at: Cell<web_time::Instant>,
    process: Cell<Option<crate::ProcessKey>>,
    services: RefCell<Option<std::sync::Arc<dyn crate::PlatformServices>>>,
    device: RefCell<crate::SeriesId>,
    device_version: Cell<u64>,
    thermal_fit: Cell<bool>,
    cpu_mode: Cell<CpuMode>,
    rank_wakeups: Rc<Cell<bool>>,
    rank_idle: Rc<Cell<bool>>,
    rank_context: Rc<Cell<bool>>,
    rank_faults: Rc<Cell<bool>>,
    brand: Cell<ProcessorBrand>,
    /// The target visibility is independent of the current animation frame.
    sidebar_visible: Cell<bool>,
    sidebar_changed_at: Cell<web_time::Instant>,
    monitor: RefCell<Option<monitor::Monitor>>,
    status: RefCell<StatusLine>,
    page_version: Cell<u64>,
    sidebar_version: Cell<u64>,
    status_version: Cell<u64>,
    theme: theme::ThemeState,
}

impl Default for AppState {
    fn default() -> Self {
        Self::new()
    }
}

impl AppState {
    pub(crate) fn reset_benchmark(&self) {
        Self::changed(&self.inner.benchmark_reset);
    }
    pub(crate) fn benchmark_reset_version(&self) -> u64 {
        self.inner.benchmark_reset.get()
    }
    pub fn set_download_job(&self, job: crate::platform::benchmark::StartDownload) {
        self.inner.download_job.set(Some(job));
    }
    pub(crate) fn download_job(&self) -> Option<crate::platform::benchmark::StartDownload> {
        self.inner.download_job.get()
    }
    pub fn set_gpu_job(&self, job: crate::platform::benchmark::StartGpu) {
        self.inner.gpu_job.set(Some(job));
    }
    pub(crate) fn gpu_job(&self) -> Option<crate::platform::benchmark::StartGpu> {
        self.inner.gpu_job.get()
    }
    pub fn set_disk_job(&self, job: crate::platform::benchmark::StartDisk) {
        self.inner.disk_job.set(Some(job));
    }
    pub(crate) fn disk_job(&self) -> Option<crate::platform::benchmark::StartDisk> {
        self.inner.disk_job.get()
    }
    pub fn set_cpu_job(&self, job: crate::platform::benchmark::StartCpu) {
        self.inner.cpu_job.set(Some(job));
    }
    pub(crate) fn cpu_job(&self) -> Option<crate::platform::benchmark::StartCpu> {
        self.inner.cpu_job.get()
    }
    /// Summary, sidebar shown, Match System, generic processor; status "TaskManager
    /// <version>" with a neutral dot.
    pub fn new() -> Self {
        Self {
            inner: Rc::new(Inner {
                system: Default::default(),
                benchmark_reset: Cell::new(0),
                download_job: Cell::new(None),
                gpu_job: Cell::new(None),
                disk_job: Cell::new(None),
                cpu_job: Cell::new(None),
                recorder: Default::default(),
                updates: Default::default(),
                preferences: Default::default(),
                diagnostics: RefCell::default(),
                page: Cell::new(Page::default()),
                before_settings: Cell::new(Page::default()),
                browse: RefCell::default(),
                page_changed_at: Cell::new(agg_gui::clock::now()),
                process: Cell::new(None),
                services: RefCell::new(None),
                device: RefCell::new(crate::SeriesId::CpuTotal),
                device_version: Cell::new(0),
                thermal_fit: Cell::new(true),
                cpu_mode: Cell::default(),
                rank_wakeups: Rc::default(),
                rank_idle: Rc::default(),
                rank_context: Rc::default(),
                rank_faults: Rc::default(),
                brand: Cell::new(ProcessorBrand::default()),
                sidebar_visible: Cell::new(true),
                sidebar_changed_at: Cell::new(agg_gui::clock::now()),
                monitor: RefCell::new(None),
                status: RefCell::new(StatusLine {
                    level: StatusLevel::Neutral,
                    text: format!("{APP_TITLE} {}", env!("CARGO_PKG_VERSION")),
                }),
                page_version: Cell::new(0),
                sidebar_version: Cell::new(0),
                status_version: Cell::new(0),
                theme: theme::ThemeState::default(),
            }),
        }
    }

    /// Page selection time, independent of the first layout or paint.
    pub(crate) fn page_changed_at(&self) -> web_time::Instant {
        self.inner.page_changed_at.get()
    }

    /// Bumped when the page or the processor brand changes.
    pub fn page_version(&self) -> u64 {
        self.inner.page_version.get()
    }

    /// Bumped when the sidebar is shown or hidden.
    pub fn sidebar_version(&self) -> u64 {
        self.inner.sidebar_version.get()
    }

    /// Bumped when the status line changes.
    pub fn status_version(&self) -> u64 {
        self.inner.status_version.get()
    }

    /// Record a visible change: bump `version` and ask for a frame.
    fn changed(version: &Cell<u64>) {
        version.set(version.get().wrapping_add(1));
        agg_gui::animation::request_draw();
    }

    /// Select by stable series id, even if machines enumerate devices in a different order.
    pub fn show_performance(&self, id: crate::SeriesId) {
        if *self.inner.device.borrow() != id {
            if self.page() == Page::Performance {
                self.browse().performance.device_changed();
            }
            *self.inner.device.borrow_mut() = id;
            Self::changed(&self.inner.device_version);
            if self.page() == Page::Performance {
                self.save_destination();
            }
        }
        self.set_page(Page::Performance);
    }

    pub fn device(&self) -> crate::SeriesId {
        self.inner.device.borrow().clone()
    }

    pub(crate) fn thermal_fit(&self) -> bool {
        self.inner.thermal_fit.get()
    }

    pub(crate) fn toggle_thermal_fit(&self) {
        self.inner.thermal_fit.set(!self.thermal_fit());
        Self::changed(&self.inner.device_version);
    }

    pub(crate) fn rank_wakeups(&self) -> Rc<Cell<bool>> {
        self.inner.rank_wakeups.clone()
    }

    pub(crate) fn rank_idle(&self) -> Rc<Cell<bool>> {
        self.inner.rank_idle.clone()
    }

    pub(crate) fn rank_context(&self) -> Rc<Cell<bool>> {
        self.inner.rank_context.clone()
    }

    pub(crate) fn rank_faults(&self) -> Rc<Cell<bool>> {
        self.inner.rank_faults.clone()
    }

    pub(crate) fn cpu_mode(&self) -> CpuMode {
        self.inner.cpu_mode.get()
    }

    pub(crate) fn set_cpu_mode(&self, mode: CpuMode) {
        if self.inner.cpu_mode.replace(mode) != mode {
            self.save_preferences();
        }
    }

    pub(crate) fn device_version(&self) -> u64 {
        self.inner.device_version.get()
    }

    pub fn show_process(&self, key: crate::ProcessKey) {
        self.inner.process.set(Some(key));
        self.set_page(Page::Processes);
    }

    pub fn selected_process(&self) -> Option<crate::ProcessKey> {
        self.inner.process.get()
    }

    pub(crate) fn select_process(&self, key: Option<crate::ProcessKey>) {
        self.inner.process.set(key);
        agg_gui::animation::request_draw();
    }

    pub fn set_services(&self, services: std::sync::Arc<dyn crate::PlatformServices>) {
        *self.inner.services.borrow_mut() = Some(services);
    }

    pub(crate) fn services(&self) -> Option<std::sync::Arc<dyn crate::PlatformServices>> {
        if self.replaying() {
            return None;
        }
        self.inner.services.borrow().clone()
    }

    /// The page shown.
    pub fn page(&self) -> Page {
        self.inner.page.get()
    }

    /// Show `page`.
    pub fn set_page(&self, page: Page) {
        if self.page() != page {
            if self.page() == Page::Users || page == Page::Users {
                self.inner.process.set(None);
            }
            if page == Page::Settings {
                self.inner.before_settings.set(self.page());
            } else if self.page() != Page::Settings || page != self.inner.before_settings.get() {
                self.reset_browse();
            }
            self.inner.page.set(page);
            self.save_destination();
            self.inner.page_changed_at.set(agg_gui::clock::now());
            Self::changed(&self.inner.page_version);
        }
    }

    /// What kind of CPU the platform reported.
    pub fn processor_brand(&self) -> ProcessorBrand {
        self.inner.brand.get()
    }

    /// The platform reports its CPU (names the Processor page).
    pub fn set_processor_brand(&self, brand: ProcessorBrand) {
        if self.processor_brand() != brand {
            self.inner.brand.set(brand);
            Self::changed(&self.inner.page_version);
        }
    }

    /// The current page's title.
    pub fn page_title(&self) -> &'static str {
        self.settings()
            .language
            .text(self.page().title(self.processor_brand()))
    }

    pub(crate) fn sidebar_changed_at(&self) -> web_time::Instant {
        self.inner.sidebar_changed_at.get()
    }

    /// Whether the sidebar is shown.
    pub fn sidebar_visible(&self) -> bool {
        self.inner.sidebar_visible.get()
    }

    /// Show or hide the sidebar.
    pub fn set_sidebar_visible(&self, visible: bool) {
        if self.sidebar_visible() != visible {
            self.inner.sidebar_visible.set(visible);
            self.inner.sidebar_changed_at.set(agg_gui::clock::now());
            Self::changed(&self.inner.sidebar_version);
        }
    }

    /// Hide a shown sidebar, show a hidden one (the title row's toggle).
    pub fn toggle_sidebar(&self) {
        self.set_sidebar_visible(!self.sidebar_visible());
    }

    /// The status bar's dot and text.
    pub fn status(&self) -> StatusLine {
        self.inner.status.borrow().clone()
    }

    /// Replace the status bar's dot and text.
    pub fn set_status(&self, status: StatusLine) {
        if *self.inner.status.borrow() != status {
            *self.inner.status.borrow_mut() = status;
            Self::changed(&self.inner.status_version);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::ThemeChoice;

    #[test]
    fn starts_on_summary_with_the_sidebar_and_a_neutral_status() {
        let state = AppState::new();
        assert_eq!(state.page(), Page::Summary);
        assert!(state.sidebar_visible());
        assert_eq!(state.theme(), ThemeChoice::System);
        let status = state.status();
        assert_eq!(status.level, StatusLevel::Neutral);
        assert_eq!(
            status.text,
            format!("TaskManager {}", env!("CARGO_PKG_VERSION"))
        );
    }

    /// The four counters, in a tuple to compare before and after a change.
    fn versions(state: &AppState) -> (u64, u64, u64, u64) {
        (
            state.page_version(),
            state.sidebar_version(),
            state.status_version(),
            state.theme_version(),
        )
    }

    #[test]
    fn each_change_bumps_only_its_own_version_and_no_ops_bump_none() {
        let state = AppState::new();
        let (p, sb, st, t) = versions(&state);
        state.set_page(Page::Summary);
        assert_eq!(versions(&state), (p, sb, st, t), "same page is no change");

        state.set_page(Page::Users);
        assert_eq!(versions(&state), (p + 1, sb, st, t), "page");
        state.set_processor_brand(ProcessorBrand::AppleSilicon);
        assert_eq!(versions(&state), (p + 2, sb, st, t), "brand");

        state.toggle_sidebar();
        assert!(!state.sidebar_visible());
        assert_eq!(versions(&state), (p + 2, sb + 1, st, t), "sidebar");
        state.set_sidebar_visible(false);
        assert_eq!(versions(&state), (p + 2, sb + 1, st, t), "already hidden");

        let status = StatusLine {
            level: StatusLevel::Healthy,
            text: "ok".into(),
        };
        state.set_status(status.clone());
        assert_eq!(versions(&state), (p + 2, sb + 1, st + 1, t), "status");
        state.set_status(status);
        assert_eq!(versions(&state), (p + 2, sb + 1, st + 1, t), "same status");
    }

    #[test]
    fn processor_title_follows_the_reported_brand() {
        let state = AppState::new();
        state.set_page(Page::Processor);
        assert_eq!(state.page_title(), "Processor");
        state.set_processor_brand(ProcessorBrand::AppleSilicon);
        assert_eq!(state.page_title(), "Apple Silicon");
    }
}
