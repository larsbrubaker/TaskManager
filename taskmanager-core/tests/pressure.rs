//! Summary pressure, drilldown and replay share the same observed stall samples.
mod common;
use agg_gui::{clock, ui_thread, Size};
use common::Harness;
use std::time::Duration;
use taskmanager_core::{
    telemetry::{PressureLevel, Stall},
    AppState, Page,
    Reading::Value,
    SeriesId, Snapshot,
};

#[test]
fn pressure_tracks_the_worst_reported_resource_and_preserves_gaps() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _time = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_native(Default::default());
    let mut h = Harness::with_state(state.clone());
    let mut sample = Snapshot::new(clock::now());
    sample.generation = 1;
    sample.memory.pressure_level = Value(PressureLevel::Normal);
    sample.memory.pressure_pct = Value(2.);
    state.ingest(sample.clone().into());
    h.frame();
    assert_eq!(h.label_text("summary-pressure-value"), "Normal");
    assert!(!h.visible("pressure-cpu"));
    sample.generation = 2;
    sample.cpu_stall = Some(Stall {
        pct: 0.,
        level: PressureLevel::Normal,
    });
    sample.io_stall = Some(Stall {
        pct: 15.,
        level: PressureLevel::Critical,
    });
    state.ingest(sample.clone().into());
    h.frame();
    assert_eq!(h.label_text("summary-pressure-value"), "Critical");
    assert_eq!(h.label_text("pressure-cpu"), "0%");
    assert_eq!(h.label_text("pressure-io"), "15%");
    assert_eq!(h.label_text("pressure-ram"), "2%");
    sample.generation = 3;
    sample.io_stall = None;
    state.ingest(sample.into());
    h.frame();
    assert_eq!(h.label_text("summary-pressure-value"), "Normal");
    assert!(!h.visible("pressure-io"));
    h.click("summary-pressure");
    assert_eq!(state.device(), SeriesId::MemoryUsed);
    assert!(h.visible("pressure-plot"));
    let d = state.telemetry().unwrap();
    let io = d.history().get(&SeriesId::IoStall).unwrap();
    assert_eq!(io.len(), 3);
    assert!(io.latest().unwrap().is_unavailable());
}

#[test]
fn demo_pressure_replays_and_fits_the_compact_dashboard() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _time = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_demo();
    state.edit_settings(|s| s.language = taskmanager_core::language::Language::Spanish);
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(860., 620.);
    h.frame();
    h.click("status-record");
    clock::advance(Duration::from_secs(1));
    state.tick_demo();
    h.frame();
    assert!(h.label_text("status-text").ends_with("· #2"));
    let labels = ["pressure-cpu", "pressure-ram", "pressure-io"];
    let queued = h.label_text("summary-demand");
    assert!(queued.starts_with("Cola CPU"));
    let expected = labels.map(|id| h.label_text(id));
    assert_eq!(h.label_text("pressure-io-title"), "E/S");
    assert!(expected.iter().all(|text| text.ends_with('%')));
    assert!(!h.label_text("summary-network-value").contains("Gb/s"));
    assert!(h.visible("summary-network-secondary"));
    let pid = h.rect("compact-pid-0");
    let bytes = h.rect("compact-memory-0");
    assert!(pid.x + pid.width <= bytes.x);
    assert!(h.label_text("compact-pid-0").starts_with("PID "));
    assert!(h.rect("top-process-0").height >= 32.);

    for id in labels {
        let r = h.rect(id);
        assert!(r.x >= 240. && r.x + r.width <= 860., "{id}: {r:?}");
    }
    if let Some(path) = std::env::var_os("TASKMANAGER_PRESSURE_PREVIEW") {
        clock::advance(Duration::from_millis(400));
        h.frame();
        let mut fb = agg_gui::Framebuffer::new(860, 620);
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        std::fs::write(
            path,
            agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 860, 620).unwrap(),
        )
        .unwrap();
    }
    h.size = Size::new(1242., 620.);
    h.frame();
    assert!(h.label_text("summary-network-value").contains("Gb/s"));
    assert!(!h.visible("summary-network-secondary"));
    assert!(!h.visible("compact-pid-0"));
    h.click("status-stop");
    assert!(state.replaying());
    state.set_page(Page::Summary);
    h.frame();
    assert_eq!(h.label_text("summary-demand"), queued);
    assert_eq!(labels.map(|id| h.label_text(id)), expected);
}
