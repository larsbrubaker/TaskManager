//! Headless tests of the window chrome (PLAN §2) through agg-gui's input path: the sidebar
//! rows switch pages and the title follows, the footer's Settings button opens Settings,
//! the sun / moon button flips Light / Dark (and Match System follows the OS), the title
//! row's toggle hides and shows the sidebar; each change rebuilds only the parts that show
//! it; plus the page table itself (unique ids and icons) and `TASKMANAGER_PAGE` ids.

mod common;

use std::collections::HashSet;

use agg_gui::current_visuals;
use common::Harness;
use taskmanager_core::state::{StatusLevel, StatusLine};
use taskmanager_core::ui::chrome::title_row::{SIDEBAR_HIDE_TIP, SIDEBAR_SHOW_TIP};
use taskmanager_core::ui::chrome::{
    nav_row_id, page_content_id, PAGE_TITLE_ID, SETTINGS_BUTTON_ID, SIDEBAR_ID, SIDEBAR_TOGGLE_ID,
    SIDEBAR_WIDTH, STATUS_TEXT_ID, THEME_BUTTON_ID,
};
use taskmanager_core::{AppState, Page, ProcessorBrand, ThemeChoice};

#[test]
fn clicking_each_sidebar_row_selects_its_page_and_title() {
    let mut h = Harness::new();
    // Last to first, so every click is a change (Summary is the start page).
    for page in Page::SIDEBAR.iter().rev() {
        h.click(&nav_row_id(page.id()));
        assert_eq!(h.state.page(), *page);
        assert_eq!(
            h.label_text(PAGE_TITLE_ID),
            page.title(ProcessorBrand::Generic)
        );
        assert!(h.visible(&page_content_id(page.id())), "{page:?} content");
    }
}

#[test]
fn settings_button_opens_settings() {
    let mut h = Harness::new();
    h.click(SETTINGS_BUTTON_ID);
    assert_eq!(h.state.page(), Page::Settings);
    assert_eq!(h.label_text(PAGE_TITLE_ID), "Settings");
    assert!(h.visible(&page_content_id("settings")));
}

#[test]
fn processor_row_is_named_after_the_reported_chip() {
    let state = AppState::new();
    state.set_processor_brand(ProcessorBrand::AppleSilicon);
    let mut h = Harness::with_state(state);
    h.click(&nav_row_id(Page::Processor.id()));
    assert_eq!(h.label_text(PAGE_TITLE_ID), "Apple Silicon");
}

#[test]
fn theme_button_flips_light_and_dark() {
    let state = AppState::new();
    state.set_theme(ThemeChoice::Light);
    let mut h = Harness::with_state(state);
    assert!(!current_visuals().is_dark());
    assert_eq!(h.property(THEME_BUTTON_ID, "label"), "Dark mode");
    h.click(THEME_BUTTON_ID);
    assert_eq!(h.state.theme(), ThemeChoice::Dark);
    assert!(current_visuals().is_dark());
    // The chrome was rebuilt for the new look: the button offers the way back.
    assert_eq!(h.property(THEME_BUTTON_ID, "label"), "Light mode");
    assert_eq!(
        h.tooltip(THEME_BUTTON_ID).as_deref(),
        Some("Switch to the light theme")
    );
    h.click(THEME_BUTTON_ID);
    assert_eq!(h.state.theme(), ThemeChoice::Light);
    assert!(!current_visuals().is_dark());
    assert_eq!(h.property(THEME_BUTTON_ID, "label"), "Dark mode");
    assert_eq!(
        h.tooltip(THEME_BUTTON_ID).as_deref(),
        Some("Switch to the dark theme")
    );
}

#[test]
fn match_system_rebuilds_the_chrome_when_the_os_turns_dark() {
    let state = AppState::new();
    state.set_system_dark(Some(false));
    let mut h = Harness::with_state(state);
    assert_eq!(h.state.theme(), ThemeChoice::System);
    assert!(!current_visuals().is_dark());
    h.mark(&page_content_id("summary"));
    h.state.set_system_dark(Some(true));
    h.frame();
    assert!(current_visuals().is_dark());
    assert!(
        !h.is_marked(&page_content_id("summary")),
        "the chrome was rebuilt for the dark look"
    );
    assert_eq!(h.property(THEME_BUTTON_ID, "label"), "Light mode");
}

#[test]
fn a_status_change_rebuilds_only_the_status_bar() {
    let mut h = Harness::new();
    let page = page_content_id("summary");
    let row = nav_row_id("summary");
    for id in [page.as_str(), PAGE_TITLE_ID, row.as_str(), STATUS_TEXT_ID] {
        h.mark(id);
    }
    h.state.set_status(StatusLine {
        level: StatusLevel::Healthy,
        text: "All sensors read".into(),
    });
    h.frame();
    assert_eq!(h.label_text(STATUS_TEXT_ID), "All sensors read");
    assert!(!h.is_marked(STATUS_TEXT_ID), "status bar rebuilt");
    assert!(h.is_marked(&page), "page host kept");
    assert!(h.is_marked(PAGE_TITLE_ID), "title row kept");
    assert!(h.is_marked(&row), "sidebar rows kept");
}

#[test]
fn the_sidebar_toggle_rebuilds_only_its_own_button() {
    let mut h = Harness::new();
    let page = page_content_id("summary");
    let row = nav_row_id("summary");
    for id in [page.as_str(), PAGE_TITLE_ID, row.as_str(), STATUS_TEXT_ID] {
        h.mark(id);
    }
    assert_eq!(
        h.tooltip(SIDEBAR_TOGGLE_ID).as_deref(),
        Some(SIDEBAR_HIDE_TIP)
    );
    h.click(SIDEBAR_TOGGLE_ID);
    assert!(!h.state.sidebar_visible());
    assert_eq!(
        h.tooltip(SIDEBAR_TOGGLE_ID).as_deref(),
        Some(SIDEBAR_SHOW_TIP),
        "the tooltip follows without rebuilding the page"
    );
    for id in [page.as_str(), PAGE_TITLE_ID, STATUS_TEXT_ID] {
        assert!(h.is_marked(id), "{id} kept while hiding");
    }
    h.click(SIDEBAR_TOGGLE_ID);
    assert_eq!(
        h.tooltip(SIDEBAR_TOGGLE_ID).as_deref(),
        Some(SIDEBAR_HIDE_TIP)
    );
    for id in [page.as_str(), PAGE_TITLE_ID, row.as_str(), STATUS_TEXT_ID] {
        assert!(h.is_marked(id), "{id} kept after showing again");
    }
}

#[test]
fn a_page_change_rebuilds_the_page_host_title_and_rows_but_not_the_status_bar() {
    let mut h = Harness::new();
    let page = page_content_id("summary");
    let row = nav_row_id("summary");
    for id in [page.as_str(), PAGE_TITLE_ID, row.as_str(), STATUS_TEXT_ID] {
        h.mark(id);
    }
    // The brand names a page, so it counts as a page change (and keeps the page's ids).
    h.state.set_processor_brand(ProcessorBrand::AppleSilicon);
    h.frame();
    assert!(!h.is_marked(&page), "page host rebuilt");
    assert!(!h.is_marked(PAGE_TITLE_ID), "title row rebuilt");
    assert!(!h.is_marked(&row), "sidebar rows rebuilt");
    assert!(h.is_marked(STATUS_TEXT_ID), "status bar kept");

    h.mark(&page);
    h.click(&nav_row_id(Page::Users.id()));
    assert!(h.visible(&page_content_id(Page::Users.id())));
    assert!(h.is_marked(STATUS_TEXT_ID), "status bar kept");
    h.click(&nav_row_id(Page::Summary.id()));
    assert!(!h.is_marked(&page), "a fresh page host for Summary");
}

#[test]
fn sidebar_toggle_hides_and_shows_the_sidebar() {
    let mut h = Harness::new();
    h.state
        .edit_settings(|s| s.motion = taskmanager_core::settings::Motion::Off);
    h.frame();
    assert!(h.visible(SIDEBAR_ID));
    h.click(SIDEBAR_TOGGLE_ID);
    assert!(!h.state.sidebar_visible());
    assert!(!h.visible(SIDEBAR_ID), "sidebar hidden");
    // The content takes the whole width.
    assert!(h.rect(PAGE_TITLE_ID).x < SIDEBAR_WIDTH / 2.0);
    h.click(SIDEBAR_TOGGLE_ID);
    assert!(h.state.sidebar_visible());
    assert!(h.visible(SIDEBAR_ID), "sidebar shown again");
    assert!(h.rect(PAGE_TITLE_ID).x > SIDEBAR_WIDTH);
}

#[test]
fn every_page_has_a_unique_id_and_icon() {
    let ids: HashSet<&str> = Page::ALL.iter().map(|p| p.id()).collect();
    let icons: HashSet<char> = Page::ALL.iter().map(|p| p.icon()).collect();
    assert_eq!(ids.len(), Page::ALL.len(), "duplicate page id");
    assert_eq!(icons.len(), Page::ALL.len(), "duplicate page icon");
    for id in &ids {
        assert!(
            id.chars().all(|c| c.is_ascii_lowercase() || c == '-'),
            "id {id:?} is not kebab-case"
        );
    }
}

#[test]
fn page_ids_parse_back_to_their_pages() {
    for page in Page::ALL {
        assert_eq!(Page::from_id(page.id()), Some(page));
    }
    assert_eq!(Page::from_id("Startup-Apps"), Some(Page::StartupApps));
    assert_eq!(Page::from_id(" services "), Some(Page::Services));
    assert_eq!(Page::from_id("pro"), None);
    assert_eq!(Page::from_id(""), None);
    assert!(Page::id_list().starts_with("summary, performance"));
}

#[test]
fn sidebar_slides_with_the_page_and_reverses_across_a_theme_change() {
    use agg_gui::clock;
    use std::time::Duration;
    let _clock = clock::scoped_virtual(None);
    let mut h = Harness::new();
    let page = page_content_id("summary");
    h.mark(&page);
    let start = h.rect(PAGE_TITLE_ID).x;
    h.click(SIDEBAR_TOGGLE_ID);
    assert_eq!(h.rect(PAGE_TITLE_ID).x, start);
    clock::advance(Duration::from_millis(100));
    h.frame();
    let mid = h.rect(&page).x;
    assert!(mid > 0. && mid < SIDEBAR_WIDTH);
    assert!(h.is_marked(&page));
    let rail = h.rect(SIDEBAR_ID);
    assert_eq!(rail.width, SIDEBAR_WIDTH);
    assert_eq!(rail.x + rail.width, mid);
    h.state.set_theme(ThemeChoice::Dark);
    h.frame();
    assert_eq!(h.rect(&page).x, mid);
    h.click(SIDEBAR_TOGGLE_ID);
    assert_eq!(h.rect(&page).x, mid);
    clock::advance(Duration::from_millis(65));
    h.frame();
    assert!(h.rect(&page).x > mid && h.rect(&page).x < SIDEBAR_WIDTH);
    clock::advance(Duration::from_millis(250));
    h.frame();
    assert_eq!(h.rect(PAGE_TITLE_ID).x, start);
    h.click(SIDEBAR_TOGGLE_ID);
    clock::advance(Duration::from_millis(300));
    h.frame();
    assert!(!h.visible(SIDEBAR_ID));
    assert_eq!(h.rect(&page).x, 0.);
    h.click(SIDEBAR_TOGGLE_ID);
    clock::advance(Duration::from_millis(80));
    h.frame();
    assert!(h.rect(&page).x > 0. && h.rect(&page).x < SIDEBAR_WIDTH);
    h.state
        .edit_settings(|s| s.motion = taskmanager_core::settings::Motion::Off);
    h.frame();
    assert_eq!(h.rect(&page).x, SIDEBAR_WIDTH);
}

#[test]
fn sidebar_tooltip_stays_with_the_button_after_it_moves() {
    use agg_gui::{
        clock,
        widgets::tooltip::{controller, tooltip_timings},
    };
    use std::time::Duration;
    let _time = clock::scoped_virtual(None);
    let mut h = Harness::new();
    h.click(SIDEBAR_TOGGLE_ID);
    for _ in 0..16 {
        clock::advance(Duration::from_millis(17));
        h.frame();
    }
    clock::advance(tooltip_timings().initial_delay);
    h.frame();
    assert_eq!(controller::visible_text(), None);
    let r = h.rect(SIDEBAR_TOGGLE_ID);
    h.app.on_mouse_move(600., 300.);
    h.frame();
    h.app
        .on_mouse_move(r.x + r.width / 2., h.size.height - r.y - r.height / 2.);
    h.frame();
    clock::advance(tooltip_timings().initial_delay);
    h.frame();
    assert_eq!(
        controller::visible_text().as_deref(),
        Some(SIDEBAR_SHOW_TIP)
    );
}

fn unclipped(h: &Harness, id: &str) -> String {
    let label = agg_gui::widget::find_widget_by_id(h.app.root(), id)
        .unwrap()
        .as_any()
        .unwrap()
        .downcast_ref::<agg_gui::Label>()
        .unwrap();
    assert_eq!(
        label.shown_text(),
        label.text_str(),
        "{id} clipped at {:?}",
        h.size
    );
    label.text_str().to_string()
}

fn status_line(h: &Harness) -> String {
    assert_eq!(h.tooltip(STATUS_TEXT_ID).unwrap(), h.state.status().text);
    unclipped(h, STATUS_TEXT_ID)
}

#[test]
fn status_line_fits_while_recording_and_recovers_on_resize_without_a_sample() {
    use agg_gui::{clock, ui_thread, Size};
    use std::time::Duration;
    use taskmanager_core::language::Language;
    let _time = clock::scoped_virtual(None);
    for language in [Language::English, Language::Spanish] {
        ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
        let state = AppState::new();
        state.start_interactive_demo();
        state.set_page(Page::Settings);
        state.edit_settings(|p| p.language = language);
        let mut h = Harness::with_state(state.clone());
        let full = state.status().text;
        assert_eq!(status_line(&h), full);
        h.size = Size::new(800., 600.);
        h.frame();
        unclipped(&h, "motion-hint");
        let compact = status_line(&h);
        assert!(compact.contains("192.168.1.42") && compact.contains("proces"));
        assert!(compact.ends_with("#61"), "{compact}");
        let button = h.rect("status-record");
        assert!(h.rect(STATUS_TEXT_ID).x + h.rect(STATUS_TEXT_ID).width < button.x);
        h.click(SIDEBAR_TOGGLE_ID);
        for _ in 0..16 {
            clock::advance(Duration::from_millis(16));
            h.frame();
            status_line(&h);
        }
        assert_eq!(status_line(&h), full);
        h.click(SIDEBAR_TOGGLE_ID);
        clock::advance(Duration::from_millis(300));
        h.frame();
        assert_eq!(status_line(&h), compact);
        assert_eq!(h.rect("status-record"), button);
        h.click("status-record");
        // Finish the first sampling interval after both sidebar slides.
        clock::advance(Duration::from_millis(1000 - 16 * 16 - 300));
        state.tick_demo();
        h.frame();
        let recorded = status_line(&h);
        assert!(
            recorded.contains("192.168.1.42") && recorded.ends_with("#62"),
            "{recorded}"
        );
        assert_eq!(h.label_text("status-time"), "00:00:01.00");
        if let Some(dir) = std::env::var_os("TASKMANAGER_FOOTER_PREVIEW") {
            let mut fb = agg_gui::Framebuffer::new(800, 600);
            h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
            std::fs::write(
                std::path::Path::new(&dir).join(format!("footer-{language:?}.png")),
                agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 800, 600).unwrap(),
            )
            .unwrap();
        }
        h.click("status-stop");
        assert!(state.replaying());
        h.mark("status-scrub");
        h.size.width = 1100.;
        h.frame();
        assert!(h.is_marked("status-scrub"));
        h.click("status-live");
        assert_eq!(status_line(&h), state.status().text);
    }
}

#[test]
fn status_line_preserves_warning_count_and_generation_with_a_long_address() {
    use taskmanager_core::{MachineInfo, ProviderHealth, Reading, Snapshot};
    agg_gui::ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _time = agg_gui::clock::scoped_virtual(None);
    let state = AppState::new();
    let ip = "2001:0db8:1234:5678:abcd:ffff:0000:0123";
    state.start_native(
        MachineInfo {
            primary_ip: Reading::Value(ip.into()),
            ..Default::default()
        }
        .into(),
    );
    let mut sample = Snapshot::new(agg_gui::clock::now());
    sample.generation = 1234567;
    sample.process_count = Reading::Value(1024);
    sample.health = ProviderHealth::Degraded("Disk counters unavailable".into());
    state.ingest(sample.clone().into());
    let mut h = Harness::with_state(state.clone());
    h.size = agg_gui::Size::new(800., 600.);
    h.frame();
    let status = status_line(&h);
    assert!(
        status.contains("Disk counters unavailable") && status.ends_with("#1234567"),
        "{status}"
    );
    assert!(status.contains("1024 processes"));
    assert!(h.tooltip(STATUS_TEXT_ID).unwrap().contains(ip));
    sample.generation += 1;
    sample.health = ProviderHealth::Degraded("A detailed provider failure ".repeat(8));
    state.ingest(sample.into());
    h.frame();
    let status = status_line(&h);
    assert!(
        status.contains("degraded") && status.ends_with("#1234568"),
        "{status}"
    );
    assert!(status.contains("1024 processes"));
    state.sampler_stopped();
    h.frame();
    assert_eq!(status_line(&h), "Sampling stopped");
}

#[test]
fn footer_labels_keep_padding_when_switching_themes_in_settings() {
    use taskmanager_core::language::Language;
    let _time = agg_gui::clock::scoped_virtual(None);
    let mut h = Harness::new();
    h.state.open_settings();
    for language in [Language::English, Language::Spanish] {
        h.state.edit_settings(|p| p.language = language);
        let mut divider = None;
        for theme in [ThemeChoice::Dark, ThemeChoice::Light] {
            h.state.set_theme(theme);
            h.frame();
            let x = h.rect(THEME_BUTTON_ID).x;
            assert_eq!(*divider.get_or_insert(x), x);
            for id in [SETTINGS_BUTTON_ID, THEME_BUTTON_ID] {
                let button = agg_gui::widget::find_widget_by_id(h.app.root(), id).unwrap();
                let label = button.children()[0].bounds();
                let padding = button.bounds().width - label.x - label.width;
                assert!(
                    padding >= 8.,
                    "{language:?} {theme:?} {id} padding {padding}"
                );
            }
        }
    }
}

#[test]
fn sidebar_catches_up_when_layout_is_delayed() {
    use agg_gui::clock;
    use std::time::Duration;
    let _time = clock::scoped_virtual(None);
    let mut h = Harness::new();
    let page = page_content_id("summary");
    h.state.toggle_sidebar();
    clock::advance(Duration::from_millis(120));
    h.state.set_sidebar_visible(false);
    h.frame();
    let mid = h.rect(&page).x;
    assert!(mid > 0. && mid < SIDEBAR_WIDTH);
    h.state.toggle_sidebar();
    clock::advance(Duration::from_millis(200));
    h.frame();
    assert_eq!(h.rect(&page).x, SIDEBAR_WIDTH);
    // Compare to a slide with no delay before the first layout.
    h.state.toggle_sidebar();
    h.frame();
    clock::advance(Duration::from_millis(120));
    h.frame();
    assert_eq!(h.rect(&page).x, mid);
}
