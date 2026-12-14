//! A recorded process's paging counters must keep their meaning on another OS.
mod common;
use agg_gui::{clock, ui_thread, Size};
use common::Harness;
use std::time::Duration;
use taskmanager_core::{
    process::ProcessRow, settings::Motion, AppState, Page, ProcessKey, ProcessTable,
    Reading::Value, Snapshot,
};

fn open(kind: Option<&str>, mode: Motion) -> Harness {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.start_native(Default::default());
    state.edit_settings(|s| s.motion = mode);
    let mut s = Snapshot::new(clock::now());
    s.generation = 1;
    let rows = (1..=4)
        .map(|pid| {
            let mut p = ProcessRow::new(ProcessKey::new(pid, 12), format!("Worker {pid}"));
            p.memory = Value(5000);
            p.page_faults = Value(10000);
            p.faults_per_sec = Value(100. - f64::from(pid));
            let mut json = serde_json::to_value(p).unwrap();
            if let Some(kind) = kind.filter(|_| pid != 2) {
                let rate = match pid {
                    1 => Some(0.),
                    3 => Some(7.5),
                    _ => None,
                };
                json["fault_detail"] = serde_json::json!({"kind":kind,"total":1234,"per_sec":rate});
            }
            serde_json::from_value(json).unwrap()
        })
        .collect();
    s.processes = Value(ProcessTable::new(rows));
    state.ingest(s.into());
    state.set_page(Page::Processes);
    let mut h = Harness::with_state(state);
    h.size = Size::new(800., 600.);
    h.frame();
    h.click("rank-switch");
    clock::advance(Duration::from_millis(250));
    h.frame();
    h
}

#[test]
fn process_fault_subset_survives_drill_down_without_mixing_counters() {
    let _time = clock::scoped_virtual(None);
    for (kind, label) in [("CopyOnWrite", "COW/s"), ("Major", "Major/s")] {
        let mut h = open(Some(kind), Motion::Off);
        assert_eq!(h.label_text("rank-faults-pid-0"), "PID 1");
        assert_eq!(h.property("rank-subset", "label"), label);
        h.click("rank-subset");
        assert_eq!(h.label_text("rank-subset-pid-0"), "PID 3");
        assert_eq!(h.label_text("rank-subset-value-0"), "7.5");
        assert_eq!(h.label_text("rank-subset-value-1"), "0.0");
        assert!(!h.visible("rank-subset-2"));
        h.click("rank-subset-0");
        assert_eq!(h.state.selected_process(), Some(ProcessKey::new(3, 12)));
        h.click("process-properties");
        assert_eq!(h.label_text("property-faults"), "1 234");
        assert_eq!(h.label_text("property-fault-rate"), "7.5");
        assert_eq!(h.rect("property-faults").y, h.rect("property-priority").y);
        assert_eq!(h.rect("property-fault-rate").y, h.rect("property-energy").y);
        let height = h.rect("process-table").height;
        h.click("property-fault-toggle");
        assert_eq!(h.label_text("property-faults"), "10 000");
        assert_eq!(h.label_text("property-fault-rate"), "97.0");
        assert_eq!(h.rect("process-table").height, height);
    }
}
#[test]
fn older_traces_have_no_subset_button() {
    let _time = clock::scoped_virtual(None);
    let mut h = open(None, Motion::Off);
    assert!(!h.visible("rank-subset"));
    h.click("rank-faults-0");
    h.click("process-properties");
    assert!(!h.visible("property-fault-toggle"));
    assert_eq!(h.label_text("property-fault-rate"), "99.0");
}

fn preview(h: &mut Harness, name: &str) {
    if let Some(dir) = std::env::var_os("TASKMANAGER_FAULT_PREVIEW") {
        let mut fb = agg_gui::Framebuffer::new(800, 600);
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        std::fs::write(
            std::path::PathBuf::from(dir).join(format!("{name}.png")),
            agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 800, 600).unwrap(),
        )
        .unwrap();
    }
}

#[test]
fn subset_change_reverses_and_does_not_remount_the_search_field() {
    let _time = clock::scoped_virtual(None);
    for rate in [Motion::Fps30, Motion::Fps60, Motion::Fps120] {
        let mut h = open(Some("CopyOnWrite"), rate);
        h.mark("process-search");
        h.click("rank-subset");
        clock::advance(Duration::from_millis(50));
        h.frame();
        assert!(h.visible("rank-faults-0"));
        h.click("rank-subset");
        clock::advance(Duration::from_millis(90));
        h.frame();
        assert!(h.visible("rank-faults-0"));
        h.click("rank-subset");
        clock::advance(Duration::from_millis(240));
        h.frame();
        assert!(h.visible("rank-subset-0"));
        assert!(h.is_marked("process-search"));
        h.click("rank-subset-0");
        h.click("process-properties");
        clock::advance(Duration::from_millis(240));
        h.frame();
        h.click("property-fault-rate-toggle");
        clock::advance(Duration::from_millis(50));
        h.frame();
        assert_eq!(h.label_text("property-faults"), "1 234");
        h.state.edit_settings(|s| s.motion = Motion::Off);
        h.frame();
        assert_eq!(h.label_text("property-faults"), "10 000");
        assert_eq!(h.label_text("property-fault-rate"), "97.0");
    }
}

#[test]
fn compact_spanish_replay_preserves_the_captured_kind_and_rate() {
    let _time = clock::scoped_virtual(None);
    let mut h = open(Some("CopyOnWrite"), Motion::Off);
    h.state
        .edit_settings(|p| p.language = taskmanager_core::language::Language::Spanish);
    h.frame();
    h.click("status-record");
    clock::advance(Duration::from_secs(1));
    let mut snapshot = Snapshot::new(clock::now());
    snapshot.generation = 2;
    let mut p = ProcessRow::new(ProcessKey::new(8, 5), "Reader");
    p.fault_detail = Some(taskmanager_core::process::FaultDetail {
        kind: taskmanager_core::process::FaultKind::Major,
        total: 35,
        per_sec: Some(0.025),
    });
    p.page_faults = Value(500);
    p.faults_per_sec = Value(4.);
    snapshot.processes = Value(ProcessTable::new(vec![p]));
    h.state.ingest(snapshot.into());
    h.frame();
    h.click("status-stop");
    assert!(h.state.replaying());
    assert_eq!(h.property("rank-subset", "label"), "Mayores/s");
    h.click("rank-subset");
    assert_eq!(h.label_text("rank-subset-value-0"), "<0.1");
    assert_eq!(h.label_text("process-count"), "1 fila");
    assert_eq!(h.label_text("rank-subset-title"), "Mayores/s");
    assert_eq!(h.property("rank-subset-title", "ellipsis_active"), "false");
    h.size.width = 1200.;
    h.frame();
    assert_eq!(h.label_text("rank-subset-title"), "Fallos mayores/s");
    h.size.width = 800.;
    h.frame();
    preview(&mut h, "major-replay");
    h.click("rank-subset-0");
    h.click("process-properties");
    assert_eq!(h.label_text("property-faults"), "35");
    assert_eq!(h.label_text("property-fault-rate"), "<0.1");
    assert_eq!(h.label_text("process-cpu-time"), "No disponible");
    preview(&mut h, "major-properties");
}
