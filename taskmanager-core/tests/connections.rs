//! Socket filtering, live traffic and detail layout on the Connections page.
mod common;
use agg_gui::{clock, ui_thread, Size};
use common::Harness;
use std::time::Duration;
use taskmanager_core::{AppState, Page, ThemeChoice};

fn open() -> Harness {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let s = AppState::new();
    s.start_demo();
    s.set_theme(ThemeChoice::Dark);
    s.set_page(Page::Connections);
    let mut h = Harness::with_state(s);
    h.size = Size::new(1100., 700.);
    h.frame();
    h
}

#[test]
fn six_scopes_preserve_snapshot_totals_and_split_addresses() {
    let _time = clock::scoped_virtual(None);
    let mut h = open();
    for (i, count) in [(1, 3), (2, 1), (3, 1), (4, 1), (5, 1), (0, 6)] {
        h.click(&format!("connections-filter-{i}"));
        assert_eq!(
            h.label_text("inventory-count"),
            format!("{count} of 6 shown")
        );
        assert_eq!(h.label_text("socket-owners"), "5");
        assert_eq!(h.label_text("socket-public"), "1");
        if i == 2 {
            assert_eq!(h.label_text("socket-local"), "127.0.0.1:5080");
            assert_eq!(h.label_text("socket-remote"), "—");
        }
    }
    h.click("inventory-search");
    h.app.on_text_input("IPv6");
    h.frame();
    assert_eq!(h.label_text("inventory-count"), "1 of 6 shown");
    assert_eq!(h.label_text("socket-title"), "Web Browser");
    h.click("inventory-refresh");
    assert_eq!(h.label_text("socket-title"), "Web Browser");
}
#[test]
fn live_traffic_does_not_rebuild_selected_socket() {
    let _time = clock::scoped_virtual(None);
    let mut h = open();
    h.click("connections-filter-5");
    h.mark("socket-title");
    for _ in 0..3 {
        clock::advance(Duration::from_secs(1));
        h.state.tick_demo();
        h.frame();
    }
    assert!(h.is_marked("socket-title"));
    assert!(h.tooltip("system-traffic").unwrap().contains("/sec"));
    h.click("inventory-search");
    h.app.on_text_input("not a socket");
    h.frame();
    assert!(!h.visible("socket-title"));
    assert_eq!(h.label_text("inventory-count"), "0 of 6 shown");
}

#[test]
fn recording_preserves_socket_metadata_and_filters_without_live_refresh() {
    let _time = clock::scoped_virtual(None);
    let mut h = open();
    h.click("status-record");
    h.click("inventory-refresh");
    clock::advance(Duration::from_secs(1));
    h.state.tick_demo();
    h.frame();
    h.click("status-stop");
    assert!(!h.visible("inventory-refresh"));
    h.click("connections-filter-3");
    h.click("inventory-search");
    h.app.on_text_input("demo");
    h.frame();
    assert_eq!(h.label_text("inventory-count"), "1 of 6 shown");
    assert_eq!(h.label_text("socket-title"), "Web Browser");
    assert!(h.label_text("socket-remote").ends_with(":443"));
}

#[test]
fn traffic_readings_and_counts_fit_both_languages_and_survive_filtering() {
    use taskmanager_core::{language::Language, settings::Motion};
    let _time = clock::scoped_virtual(None);
    let mut h = open();
    for lang in [Language::English, Language::Spanish] {
        h.state.edit_settings(|s| {
            s.language = lang;
            s.motion = Motion::Off;
        });
        for width in [800, 1100, 1280] {
            h.size = Size::new(width as f64, 600.);
            h.frame();
            h.frame();
            if let Some(prefix) = std::env::var_os("TASKMANAGER_CONNECTIONS_PREVIEW") {
                let mut fb = agg_gui::Framebuffer::new(width, 600);
                h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
                std::fs::write(
                    format!("{}-{width}-{lang:?}.png", prefix.to_string_lossy()),
                    agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), width, 600).unwrap(),
                )
                .unwrap();
            }
            for id in (0..4).map(|n| format!("inventory-caption-{n}")).chain(
                [
                    "inventory-count",
                    "system-traffic",
                    "traffic-receive",
                    "traffic-send",
                ]
                .map(String::from),
            ) {
                assert_eq!(
                    h.property(&id, "ellipsis_active"),
                    "false",
                    "{lang:?} {width} {id}"
                );
            }
            let time = h.rect("connections-time");
            assert!(time.x + time.width <= width as f64 - 13., "{time:?}");
            assert!(h.label_text("connections-time").ends_with(" UTC"));
            assert_eq!(h.property("connections-time", "ellipsis_active"), "false");
            assert!(h.rect("traffic-plot").height >= 27.);
            assert!(
                h.rect("connections-filter-5").x + h.rect("connections-filter-5").width
                    <= width as f64
            );
        }
    }
    let rates = |h: &Harness| ["traffic-receive", "traffic-send"].map(|name| h.label_text(name));
    assert_eq!(rates(&h), ["—", "—"]);
    h.size = Size::new(800., 600.);
    h.frame();
    let plot = h.rect("traffic-plot");
    h.mark("socket-title");
    clock::advance(Duration::from_secs(1));
    h.state.tick_demo();
    h.frame();
    let current = rates(&h);
    for id in ["traffic-receive", "traffic-send"] {
        assert_eq!(h.property(id, "ellipsis_active"), "false");
    }
    assert!(current.iter().all(|s| s.ends_with("/s")));
    assert!(h.is_marked("socket-title"));
    h.click("connections-filter-5");
    assert_eq!(rates(&h), current);
    assert_eq!(h.rect("traffic-plot"), plot);
    assert_eq!(h.label_text("socket-title"), "Media Server");
    assert_eq!(
        h.label_text("socket-icon"),
        taskmanager_core::fonts::fa::PLUG.to_string()
    );
}

#[test]
fn snapshot_filters_slide_from_the_visible_position_without_remounting_buttons() {
    use taskmanager_core::settings::Motion;
    let _time = clock::scoped_virtual(None);
    for (page, prefix, last) in [
        (Page::Connections, "connections", 5),
        (Page::Drivers, "drivers", 4),
    ] {
        let mut h = open();
        h.state.set_page(page);
        h.state.edit_settings(|s| s.motion = Motion::Fps60);
        h.frame();
        let button = |i| format!("{prefix}-filter-{i}");
        let marker = "inventory-filter-marker";
        let first = h.rect(marker);
        h.mark(&button(0));
        h.click_before_frame(&button(last));
        clock::advance(Duration::from_millis(60));
        h.frame();
        let mid = h.rect(marker);
        assert!(mid.x > first.x && mid.x < h.rect(&button(last)).x);
        h.click(&button(0));
        assert_eq!(mid, h.rect(marker));
        assert!(h.is_marked(&button(0)));
        clock::advance(Duration::from_millis(40));
        h.frame();
        let back = h.rect(marker);
        assert!(back.x < mid.x && back.x > first.x);
        h.state.set_theme(ThemeChoice::Light);
        h.frame();
        assert_eq!(h.rect(marker), back);
        h.state.edit_settings(|s| s.motion = Motion::Off);
        h.frame();
        assert_eq!(h.rect(marker), first);
        h.click(&button(last));
        assert!((h.rect(marker).x - h.rect(&button(last)).x - 5.).abs() < 0.01);
    }
}
