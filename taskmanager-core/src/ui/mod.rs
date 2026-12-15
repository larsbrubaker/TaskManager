//! The widget tree. Shared chrome and pages built with agg-gui and our instruments.
//!
//! [`build_root`] is the app's root: a `Stack` (overlays such as toasts and sheets join it
//! as they land) holding the window's one row: the [`chrome::sidebar`] on the left, shown
//! or hidden by sliding the full-width panel, and the content column: the
//! [`chrome::title_row`], the page host and the [`chrome::status_bar`] (PLAN §2).
//!
//! Everything the chrome builds with a theme colour rebuilds when the look changes (the row
//! is a `Rebuilder` on `AppState::theme_version`). Inside it each part rebuilds only on
//! the change it shows: the title row and page host on `AppState::page_version` (a page
//! change shows its title and content), the status bar on `AppState::status_version`.
//! Showing or hiding the sidebar rebuilds neither: the slide reads the flag and
//! only the title row's toggle button rebuilds (on `AppState::sidebar_version`).
//!
pub mod chrome;
pub mod instruments;
mod page_reveal;
pub mod pages;
mod shortcuts;

use agg_gui::{
    current_visuals, Container, FlexColumn, FlexRow, HAnchor, Rebuilder, Stack, VAnchor, Widget,
};

use crate::fonts::Fonts;
use crate::state::AppState;
use chrome::page_content_id;
use std::{cell::RefCell, rc::Rc};

/// Outlines only paint on inactive subtle buttons in agg-gui.
trait SecondaryButton {
    fn secondary(self) -> Self;
}

impl SecondaryButton for agg_gui::Button {
    fn secondary(self) -> Self {
        self.with_subtle().with_active_fn(|| false).with_outlined()
    }
}

/// Window-owned work survives a new theme or language. Navigation and
/// live/replay changes start a fresh visit even between consecutive frames.
#[derive(Default)]
struct PageVisit {
    version: u64,
    benchmarks: pages::benchmarks::Visit,
    inventory: Rc<pages::inventory::Visit>,
}

/// The app's root widget. `build_app` installs the look first.
pub fn build_root(state: &AppState, fonts: &Fonts) -> Box<dyn Widget> {
    let (key, row_state, row_fonts) = (state.clone(), state.clone(), fonts.clone());
    let settings = pages::settings::Navigation::default();
    let navigation = chrome::sidebar::Navigation::new(state);
    let playback = page_reveal::Playback::default();
    let visit = Rc::new(RefCell::new(PageVisit::default()));
    let row = Rebuilder::new(
        move || key.appearance_version(),
        move || {
            window_row(
                &row_state,
                &row_fonts.localized(&row_state),
                settings.clone(),
                navigation.clone(),
                &playback,
                visit.clone(),
            )
        },
    )
    .with_h_anchor(HAnchor::STRETCH)
    .with_v_anchor(VAnchor::STRETCH);
    Box::new(
        Stack::new()
            .with_h_anchor(HAnchor::STRETCH)
            .with_v_anchor(VAnchor::STRETCH)
            .add(Box::new(row))
            .add(pages::settings::window(state, fonts)),
    )
}

/// Sidebar | (title row / page host / status bar), for the current look.
fn window_row(
    state: &AppState,
    fonts: &Fonts,
    settings: pages::settings::Navigation,
    navigation: chrome::sidebar::Navigation,
    playback: &page_reveal::Playback,
    visit: Rc<RefCell<PageVisit>>,
) -> Box<dyn Widget> {
    let sidebar = navigation.build(state, fonts);
    let content = FlexColumn::new()
        .with_gap(0.0)
        .with_h_anchor(HAnchor::STRETCH)
        .with_v_anchor(VAnchor::STRETCH)
        .add(versioned(
            state,
            fonts,
            AppState::page_version,
            chrome::title_row::build,
        ))
        .add_flex(
            playback.wrap(
                state,
                versioned(
                    state,
                    fonts,
                    |s| {
                        use crate::Page;
                        let extra = match s.page() {
                            Page::Processor | Page::Recorder => s.settings_version(),
                            Page::Processes | Page::Users => {
                                u64::from(s.settings().show_self)
                                    + 2 * u64::from(s.settings().per_core)
                            }
                            _ => 0,
                        };
                        (s.page_version() << 32) | (extra & 0xffff_ffff)
                    },
                    move |s, f| page_host(s, f, settings.clone(), &visit),
                ),
            ),
            1.0,
        )
        .add(versioned(
            state,
            fonts,
            |s| {
                if s.replaying() {
                    // Keep the slider mounted while the user drags it.
                    let d = s.diagnostics();
                    (1 << 63) | (d.tape.len() as u64)
                } else {
                    let prefs = s.settings();
                    (s.status_version() << 5) | ((prefs.interval as u64) << 2) | prefs.motion as u64
                }
            },
            chrome::status_bar::build,
        ));
    Box::new(
        FlexRow::new()
            .with_gap(0.0)
            .with_h_anchor(HAnchor::STRETCH)
            .with_v_anchor(VAnchor::STRETCH)
            .add(sidebar)
            .add_flex(Box::new(content), 1.0),
    )
}

/// `build`, rebuilt whenever the counter `version` reads moves.
fn versioned(
    state: &AppState,
    fonts: &Fonts,
    version: fn(&AppState) -> u64,
    build: impl Fn(&AppState, &Fonts) -> Box<dyn Widget> + 'static,
) -> Box<dyn Widget> {
    let (key, state, fonts) = (state.clone(), state.clone(), fonts.clone());
    Box::new(
        // No vertical stretch: in the column that would make the bars grow too (the page
        // host is the column's one flex child).
        Rebuilder::new(move || version(&key), move || build(&state, &fonts))
            .with_h_anchor(HAnchor::STRETCH),
    )
}

/// The current page's content area, kept mounted during sampling.
fn page_host(
    state: &AppState,
    fonts: &Fonts,
    settings: pages::settings::Navigation,
    visit: &RefCell<PageVisit>,
) -> Box<dyn Widget> {
    let mut host = Container::new()
        .with_background(current_visuals().bg_color)
        .with_h_anchor(HAnchor::STRETCH)
        .with_v_anchor(VAnchor::STRETCH)
        .with_name(page_content_id(state.page().id()));
    use crate::Page;
    let mut visit = visit.borrow_mut();
    if visit.version != state.page_version() {
        *visit = PageVisit {
            version: state.page_version(),
            ..Default::default()
        };
    }
    host = match state.page() {
        Page::Summary => host.add(pages::summary::build(state, fonts)),
        Page::Performance => host.add(pages::performance::build(state, fonts)),
        Page::Processes | Page::Users => host.add(pages::processes::build(state, fonts)),
        Page::SystemInfo => host.add(pages::hardware::system(state, fonts)),
        Page::Processor => host.add(pages::hardware::processor(state, fonts)),
        Page::PowerFreq | Page::Recorder => host.add(pages::diagnostics::build(state, fonts)),
        Page::StartupApps
        | Page::Services
        | Page::Drivers
        | Page::InstalledApps
        | Page::Connections
        | Page::DiskSpace => host.add(visit.inventory.build(state, fonts)),
        Page::Benchmarks => host.add(visit.benchmarks.build(state, fonts)),
        Page::Settings => host.add(pages::settings::build(state, fonts, settings)),
    };
    Box::new(host)
}
