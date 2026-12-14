//! CPU time breakdown in the selected process panel, including legacy traces.
mod common;
use agg_gui::{clock, ui_thread, Size};
use common::Harness;
use std::time::Duration;
use taskmanager_core::{
    process::ProcessRow,
    settings::{DisplayFont, Motion},
    AppState, ProcessKey, ProcessTable,
    Reading::Value,
    Snapshot,
};

#[test]
fn properties_show_user_and_kernel_time_only_when_reported() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let key = ProcessKey::new(17, 421);
    let state = AppState::new();
    state.start_native(Default::default());
    state.edit_settings(|s| {
        s.motion = Motion::Off;
        s.display_font = DisplayFont::CascadiaCode;
    });
    let mut p = ProcessRow::new(key, "Compute");
    p.cpu_time = Value(Duration::from_millis(5112));
    p.started_unix_ms = Value(1_750_000_000_000);
    let mut json = serde_json::to_value(p).unwrap();
    assert!(json.get("cpu_split").is_none());
    let push = |json: &serde_json::Value, generation| {
        let p: ProcessRow = serde_json::from_value(json.clone()).unwrap();
        let mut s = Snapshot::new(clock::now());
        s.generation = generation;
        s.processes = Value(ProcessTable::new(vec![p]));
        state.ingest(s.into());
    };
    push(&json, 1);
    state.show_process(key);
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(1100., 700.);
    h.frame();
    h.click("process-properties");
    assert!(!h.visible("property-user-time"));
    assert_eq!(h.label_text("process-cpu-time"), "5 s");
    let height = h.rect("process-table").height;
    json["cpu_split"] =
        serde_json::json!({"user":Duration::from_millis(5000),"kernel":Duration::from_millis(112)});
    push(&json, 2);
    h.frame();
    assert_eq!(h.label_text("property-user-time"), "5 s");
    assert_eq!(h.label_text("property-kernel-time"), "112 ms");
    assert_eq!(h.rect("process-table").height, height);
    assert_eq!(h.property("property-start", "ellipsis_active"), "false");
    assert!(h
        .tooltip("process-cpu-time")
        .unwrap()
        .contains("Kernel time"));
    json["cpu_split"] = serde_json::json!({"user":Duration::ZERO,"kernel":Duration::ZERO});
    json["cpu_time"] = serde_json::to_value(Value(Duration::ZERO)).unwrap();
    push(&json, 3);
    h.frame();
    assert_eq!(h.label_text("property-user-time"), "0 s");
    assert_eq!(h.label_text("property-kernel-time"), "0 s");
}

#[test]
fn compact_spanish_cpu_properties_keep_their_values_inside_the_panel() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_interactive_demo();
    state.edit_settings(|s| {
        s.motion = Motion::Off;
        s.language = taskmanager_core::language::Language::Spanish;
    });
    let key = state
        .telemetry()
        .unwrap()
        .latest()
        .unwrap()
        .processes
        .value()
        .unwrap()
        .top_by_cpu(1)[0]
        .key;
    state.show_process(key);
    let mut h = Harness::with_state(state);
    h.size = Size::new(800., 600.);
    h.frame();
    h.click("process-properties");
    if let Some(path) = std::env::var_os("TASKMANAGER_CPU_PROPERTIES") {
        let mut fb = agg_gui::Framebuffer::new(800, 600);
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        std::fs::write(
            path,
            agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 800, 600).unwrap(),
        )
        .unwrap();
    }
    assert!(h
        .tooltip("process-cpu-time")
        .unwrap()
        .contains("Tiempo de usuario"));
    for id in ["property-user-time", "property-kernel-time"] {
        let r = h.rect(id);
        assert!(r.x + r.width <= 800., "{id} {r:?}");
        assert_eq!(h.property(id, "ellipsis_active"), "false");
    }
}
