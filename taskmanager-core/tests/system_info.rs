mod common;
use agg_gui::{clock, ui_thread, Size};
use common::Harness;
use std::{sync::Arc, time::Duration};
use taskmanager_core::{settings::Motion, AppState, Page, ThemeChoice};

fn system() -> Harness {
    let state = AppState::new();
    state.start_interactive_demo();
    state.set_page(Page::SystemInfo);
    let mut h = Harness::with_state(state);
    h.size = Size::new(1100., 700.);
    h.frame();
    h
}

#[test]
fn selection_survives_appearance_changes_and_reload_keeps_live_history() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let mut h = system();
    h.click("category-2");
    h.state.edit_settings(|s| s.theme = ThemeChoice::Dark);
    h.frame();
    assert_eq!(h.label_text("category-title"), "Memory");
    let before = h.state.telemetry().unwrap().machine().clone();
    h.click("machine-reload");
    let data = h.state.telemetry().unwrap();
    assert!(!Arc::ptr_eq(&before, data.machine()));
    assert_eq!(data.history().samples_recorded(), 61);
    assert_eq!(h.label_text("category-title"), "Memory");
}

#[test]
fn category_slide_retargets_and_respects_motion() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let mut h = system();
    let top = h.rect("category-marker").y;
    h.click("category-5");
    assert_eq!(h.rect("category-marker").y, top);
    clock::advance(Duration::from_millis(85));
    h.frame();
    let mid = h.rect("category-marker").y;
    assert!(mid < top && mid > top - 220.);
    h.click("category-0");
    assert_eq!(h.rect("category-marker").y, mid);
    clock::advance(Duration::from_millis(220));
    h.frame();
    assert_eq!(h.rect("category-marker").y, top);
    h.state.edit_settings(|s| s.motion = Motion::Off);
    h.frame();
    h.click("category-2");
    assert_eq!(h.rect("category-marker").y, top - 88.);
}

#[test]
fn export_menu_saves_both_formats_with_repeated_fields_and_reports_errors() {
    use agg_gui::{widget::find_widget_by_id, ComboBox, Modifiers, MouseButton};
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_demo();
    state.set_page(Page::SystemInfo);
    thread_local! {static SAVED:std::cell::RefCell<Vec<(&'static str,String)>>=const{std::cell::RefCell::new(Vec::new())};}
    state.set_system_export(|ext, body| {
        SAVED.with(|v| v.borrow_mut().push((ext, body)));
        if ext == "txt" {
            Err("disk full".into())
        } else {
            Ok(None)
        }
    });
    let mut h = Harness::with_state(state);
    for i in 0..2 {
        h.click("machine-export");
        let menu = find_widget_by_id(h.app.root(), "machine-export")
            .unwrap()
            .as_any()
            .unwrap()
            .downcast_ref::<ComboBox>()
            .unwrap();
        let r = menu.open_list_item_rect(i).unwrap();
        let menu = h.rect("machine-export");
        assert!(menu.x + menu.width <= h.size.width);
        let heading = h.rect("category-title");
        assert!(heading.width > 200. && heading.x + heading.width <= menu.x);
        assert!(h.rect("machine-export").width <= 160.);
        let x = r.x + r.width / 2.;
        let y = h.size.height - r.y - r.height / 2.;
        h.app.on_mouse_move(x, y);
        h.app
            .on_mouse_down(x, y, MouseButton::Left, Modifiers::default());
        h.app
            .on_mouse_up(x, y, MouseButton::Left, Modifiers::default());
        h.frame();
        assert_eq!(h.visible("machine-export-error"), i == 0);
    }
    SAVED.with(|v| {
        let saved = v.borrow();
        assert_eq!(saved[0].0, "txt");
        assert!(saved[0].1.contains("Computer name\tdemo-macbook"));
        assert!(saved[0].1.contains("MTU\t1 500 B"));
        assert_eq!(saved[1].0, "json");
        let tabs: serde_json::Value = serde_json::from_str(&saved[1].1).unwrap();
        let network = tabs
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["title"] == "Network")
            .unwrap();
        assert!(network["items"]
            .as_array()
            .unwrap()
            .contains(&serde_json::json!(["MTU", "1 500 B"])));
        assert!(
            network["items"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|pair| pair[0] == "Interface")
                .count()
                > 1
        );
    });
}

#[test]
fn recording_and_playback_keep_machine_facts_fixed() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let mut h = system();
    let machine = || h.state.telemetry().unwrap().machine().clone();
    let start = machine();
    h.click("status-record");
    h.click("machine-reload");
    assert!(Arc::ptr_eq(&start, h.state.telemetry().unwrap().machine()));
    clock::advance(Duration::from_secs(1));
    h.state.tick_demo();
    h.frame();
    h.click("status-stop");
    h.click("status-play");
    assert!(h.state.replaying());
    let replay = h.state.telemetry().unwrap().machine().clone();
    h.click("machine-reload");
    assert!(Arc::ptr_eq(&replay, h.state.telemetry().unwrap().machine()));
}

#[test]
fn native_discovery_finishes_before_a_new_recording_can_start() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_native(Arc::new(Default::default()));
    let mut sample = taskmanager_core::Snapshot::new(clock::now());
    sample.generation = 1;
    state.ingest(Arc::new(sample));
    state.set_page(Page::SystemInfo);
    let mut h = Harness::with_state(state.clone());
    h.click("machine-reload");
    assert!(state.take_machine_request());
    h.click("status-record");
    assert!(h.visible("status-record"));
    let machine = taskmanager_core::MachineInfo {
        machine_name: taskmanager_core::Reading::Value("reloaded".into()),
        ..Default::default()
    };
    state.finish_machine_reload(Some(Arc::new(machine)));
    h.frame();
    assert_eq!(h.label_text("fact-0"), "reloaded");
    h.click("status-record");
    assert!(h.visible("status-stop"));
}
