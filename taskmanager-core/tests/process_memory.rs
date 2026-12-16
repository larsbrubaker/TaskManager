//! Linux memory readings in recorded process Properties, including older traces.
mod common;
use agg_gui::{clock, ui_thread, Size};
use common::Harness;
use std::time::Duration;
use taskmanager_core::{
    language::Language, process::ProcessRow, settings::Motion, AppState, ProcessKey, ProcessTable,
    Reading::Value, Snapshot,
};

#[test]
fn resident_and_swap_values_switch_together_and_keep_recorded_gaps() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _time = clock::scoped_virtual(None);
    let key = ProcessKey::new(37, 123);
    let state = AppState::new();
    state.start_native(Default::default());
    state.edit_settings(|p| p.motion = Motion::Fps60);
    let mut json = serde_json::to_value(ProcessRow::new(key, "Studio")).unwrap();
    assert!(json.get("memory_detail").is_none());
    let push = |json: &serde_json::Value, generation| {
        let row: ProcessRow = serde_json::from_value(json.clone()).unwrap();
        let mut s = Snapshot::new(clock::now());
        s.generation = generation;
        s.processes = Value(ProcessTable::new(vec![row]));
        state.ingest(s.into());
    };
    push(&json, 1);
    state.show_process(key);
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(800., 600.);
    h.frame();
    h.click("process-properties");
    let wait = |ms| clock::advance(Duration::from_millis(ms));
    wait(300);
    h.frame();
    assert!(h.visible("property-private"));
    let height = h.rect("process-table").height;
    json["cpu_split"] =
        serde_json::json!({"user":Duration::from_millis(5000),"kernel":Duration::from_millis(112)});
    json["memory_detail"] = serde_json::json!({"anonymous":123456789,"swap":0,"file":4096});
    push(&json, 2);
    h.frame();
    assert!(
        h.visible("property-anon"),
        "missing resident memory breakdown"
    );
    assert_eq!(h.tooltip("property-anon").as_deref(), Some("123 456 789 B"));
    assert_eq!(h.tooltip("property-swap").as_deref(), Some("0 B"));
    h.click("property-resident-toggle");
    wait(65);
    h.frame();
    h.click("property-swap-toggle");
    wait(100);
    h.frame();
    assert!(h.visible("property-anon"));
    h.click("property-swap-toggle");
    wait(90);
    h.frame();
    assert!(h.visible("property-swap"));
    wait(35);
    h.frame();
    assert_eq!(h.tooltip("property-file").as_deref(), Some("4 096 B"));
    assert_eq!(h.label_text("property-shmem"), "Unavailable");
    state.edit_settings(|p| {
        p.motion = Motion::Off;
        p.language = Language::Spanish;
    });
    h.frame();
    assert_eq!(h.label_text("property-shmem-caption"), "Compartida");
    assert_eq!(h.rect("process-table").height, height);
    h.click("property-resident-toggle");
    assert_eq!(h.label_text("property-anon-caption"), "Anónima");
    assert!(!h.visible("property-file"));
    assert_eq!(h.rect("property-anon").x, h.rect("property-swap").x);
    if let Some(dir) = std::env::var_os("TASKMANAGER_MEMORY_PREVIEW") {
        for name in ["Anonymous", "Mapped"] {
            let mut fb = agg_gui::Framebuffer::new(800, 600);
            h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
            std::fs::write(
                std::path::Path::new(&dir).join(format!("{name}.png")),
                agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 800, 600).unwrap(),
            )
            .unwrap();
            h.click("property-resident-toggle");
        }
    }
    let mut row: ProcessRow = serde_json::from_value(json.clone()).unwrap();
    assert_eq!(
        serde_json::to_value(&row).unwrap()["memory_detail"],
        json["memory_detail"]
    );
    // Some kernels only expose swap. Don't offer an empty second pair.
    json["memory_detail"] = serde_json::json!({"swap":8192});
    push(&json, 3);
    h.frame();
    assert!(!h.visible("property-swap-toggle"));
    assert_eq!(h.tooltip("property-swap").as_deref(), Some("8 192 B"));
    assert_eq!(h.label_text("property-anon"), "No disponible");
    json["memory_detail"] = serde_json::json!({"shared":1024});
    push(&json, 4);
    h.frame();
    assert!(!h.visible("property-resident-toggle"));
    assert_eq!(h.tooltip("property-shmem").as_deref(), Some("1 024 B"));
    row.clear_live_measurements();
    assert!(serde_json::to_value(&row)
        .unwrap()
        .get("memory_detail")
        .is_none());
}
