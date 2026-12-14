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
