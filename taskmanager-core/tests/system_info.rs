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
        assert!(saved[0].1.contains("Block size\t4 096 B"));
        assert!(saved[0].1.contains("MTU\t1 500 B"));
        assert!(saved[0].1.contains("NPU cores\t16"));
        assert!(saved[0].1.contains("Hardware blocks\t1"));
        assert_eq!(saved[1].0, "json");
        let tabs: serde_json::Value = serde_json::from_str(&saved[1].1).unwrap();
        assert!(tabs
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["title"] == "Storage"
                && s["items"]
                    .as_array()
                    .unwrap()
                    .contains(&serde_json::json!(["Block size", "4 096 B"]))));
        let graphics = tabs
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["title"] == "Graphics & compute")
            .unwrap();
        assert!(graphics["items"]
            .as_array()
            .unwrap()
            .contains(&serde_json::json!(["NPU cores", "16"])));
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

#[test]
fn neural_inventory_keeps_physical_cores_separate_from_activity_and_power_blocks() {
    use taskmanager_core::{telemetry::NpuInfo, MachineInfo, SeriesId, Snapshot};
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let old = serde_json::json!({"id":"ane0","name":"Neural Engine","blocks":{"Value":2}});
    let legacy: NpuInfo = serde_json::from_value(old.clone()).unwrap();
    assert_eq!(serde_json::to_value(&legacy).unwrap(), old);
    let info = serde_json::json!({"id":"ane0","name":"Apple Neural Engine","blocks":"Unsupported","cores":{"Value":16}});
    let npu: NpuInfo = serde_json::from_value(info.clone()).unwrap();
    assert_eq!(serde_json::to_value(&npu).unwrap(), info);
    let state = AppState::new();
    state.edit_settings(|p| p.motion = Motion::Off);
    state.start_native(Arc::new(MachineInfo {
        npus: vec![npu],
        ..Default::default()
    }));
    let mut sample = Snapshot::new(clock::now());
    sample.generation = 1;
    state.ingest(Arc::new(sample));
    let mut h = Harness::with_state(state.clone());
    assert!(!h.visible("summary-npu"));
    state.set_page(Page::Settings);
    h.frame();
    assert!(!h.visible("preview-npu"));
    state.show_performance(SeriesId::NpuActive("ane0".into()));
    h.frame();
    assert!(!h.visible("stat-NPU cores"));
    assert!(!h.visible("stat-Hardware blocks") && !h.visible("npu-active-plot"));
    assert!(!h.visible("performance-meter"));
    assert!(h.visible("npu-inventory-note"));
    assert_eq!(h.label_text("performance-value"), "16 cores");
    assert_eq!(h.label_text("npu-core-16"), "16");
    assert!(!h.visible("npu-core-17"));
    let span = |h: &Harness| h.rect("npu-core-1").y - h.rect("npu-core-16").y;
    h.size = agg_gui::Size::new(1100., 700.);
    h.frame();
    let standard = span(&h);
    assert!(standard > 210., "standard grid span {standard}");
    // Center the digits over the tile's full inner height, including spare space.
    assert!(h.rect("npu-core-1").height >= standard / 3. - 28.);
    assert!(h.visible("npu-inventory-note"));
    h.size = agg_gui::Size::new(1440., 950.);
    h.frame();
    assert!(span(&h) > standard + 45.);
    assert!(h.visible("npu-inventory-note"));
    h.size = agg_gui::Size::new(1100., 700.);
    h.frame();
    assert_eq!(span(&h), standard);
    h.size = agg_gui::Size::new(800., 600.);
    state.edit_settings(|p| p.language = taskmanager_core::language::Language::Spanish);
    h.frame();
    assert_eq!(h.label_text("performance-value"), "16 núcleos");
    assert!(h.rect("npu-core-16").x + h.rect("npu-core-16").width <= h.size.width);
    assert_eq!(
        h.label_text("npu-inventory-note"),
        "Actividad no disponible"
    );
    state.edit_settings(|p| p.language = taskmanager_core::language::Language::English);
    state.set_page(Page::SystemInfo);
    h.frame();
    h.click("category-3");
    assert_eq!(h.label_text("fact-0"), "Apple Neural Engine");
    assert_eq!(h.label_text("fact-1"), "16");
    assert!(!h.visible("fact-2"));
}

#[test]
fn long_facts_keep_scroll_through_appearance_changes_and_reset_on_category_switch() {
    use taskmanager_core::{
        telemetry::{SensorInfo, SensorKind},
        MachineInfo,
    };
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.edit_settings(|s| s.motion = Motion::Off);
    state.start_native(Arc::new(MachineInfo {
        sensors: (0..32)
            .map(|i| SensorInfo {
                id: format!("s{i}"),
                name: format!("Sensor {i}"),
                kind: SensorKind::Temperature,
            })
            .collect(),
        ..Default::default()
    }));
    state.set_page(Page::SystemInfo);
    let mut h = Harness::with_state(state);
    h.size = Size::new(800., 600.);
    h.frame();
    h.click("category-3");
    assert_eq!(h.label_text("category-title"), "Sensors");
    let top = h.rect("fact-0").y;
    h.app.on_mouse_wheel(650., 380., -2400.);
    clock::advance(Duration::from_millis(500));
    h.frame();
    let moved = h.rect("fact-0").y;
    assert!(moved > top);
    h.state.set_theme(ThemeChoice::Dark);
    h.frame();
    assert_eq!(h.rect("fact-0").y, moved);
    h.click("category-0");
    h.click("category-3");
    assert_eq!(h.rect("fact-0").y, top);
}

#[test]
fn device_headings_distinguish_records_and_sensor_types_follow_language() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let mut h = system();
    h.size = Size::new(800., 600.);
    h.state.edit_settings(|p| {
        p.motion = Motion::Off;
        p.language = taskmanager_core::language::Language::Spanish;
    });
    h.frame();
    h.click("category-6");
    assert_eq!(h.label_text("fact-0"), "Temperatura");
    assert_eq!(h.label_text("fact-7"), "Ventilador");
    assert_eq!(h.label_text("fact-12"), "Frecuencia");
    assert!(!h.visible("fact-group-0"));
    for i in [3, 4, 5] {
        h.click(&format!("category-{i}"));
        assert!(h.visible("fact-group-0"));
        assert!(!h.visible("fact-group-1"));
        assert_eq!(h.rect("fact-0").x, h.rect("fact-1").x);
        assert!(h.rect("fact-group-0").x + h.rect("fact-group-0").width <= h.size.width);
    }
}

#[test]
fn neural_inventory_grows_with_the_power_chart_without_hiding_the_note() {
    use taskmanager_core::{
        telemetry::{NpuInfo, SensorInfo, SensorKind, SensorSample},
        MachineInfo,
        Reading::Value,
        SeriesId, Snapshot,
    };
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.edit_settings(|p| p.motion = Motion::Off);
    state.start_native(Arc::new(MachineInfo {
        npus: vec![NpuInfo {
            id: "ane0".into(),
            name: "Neural Engine".into(),
            cores: Value(16),
            blocks: Value(2),
        }],
        sensors: vec![SensorInfo {
            id: "ane/power".into(),
            name: "Neural Engine".into(),
            kind: SensorKind::Power,
        }],
        ..Default::default()
    }));
    let mut sample = Snapshot::new(clock::now());
    sample.generation = 1;
    sample.sensors.push(SensorSample {
        id: "ane/power".into(),
        kind: SensorKind::Power,
        value: Value(1.25),
    });
    state.ingest(Arc::new(sample));
    state.show_performance(SeriesId::NpuActive("ane0".into()));
    let mut h = Harness::with_state(state);
    let mut previous = (0., 0.);
    for height in [700., 950.] {
        h.size = Size::new(1100., height);
        h.frame();
        assert_eq!(h.label_text("npu-watts"), "1.25 W");
        assert!(h.visible("stat-Hardware blocks"));
        assert!(!h.visible("npu-active-plot"));
        let plot = h.rect("npu-power-plot");
        let note = h.rect("npu-inventory-note");
        let span = h.rect("npu-core-1").y - h.rect("npu-core-16").y;
        assert!(plot.y >= note.y + note.height);
        assert!(plot.height > previous.0 && span > previous.1);
        previous = (plot.height, span);
    }
}
