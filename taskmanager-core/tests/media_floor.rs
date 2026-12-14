//! A voltage floor can stay raised after the video work ends. It must have
//! its own labels and history, separate from GPU video queue utilization.
mod common;
use agg_gui::{clock, ui_thread, Size};
use common::Harness;
use std::{sync::Arc, time::Duration};
use taskmanager_core::{
    telemetry::{SensorInfo, SensorKind, SensorSample},
    AppState, MachineInfo, Page, Reading, Snapshot,
};

#[test]
fn media_floor_uses_baseline_deltas_and_rejects_reset_or_unknown_states() {
    use taskmanager_core::platform::parse::residency::Residency;
    let sample = |idle, nom, max| {
        Residency::floor([
            ("VMIN".into(), idle),
            ("VNOM".into(), nom),
            ("VMAX".into(), max),
        ])
    };
    let old = sample(100, 20, 0).unwrap();
    assert_eq!(old.active_pct(&old), None);
    assert_eq!(sample(175, 35, 10).unwrap().active_pct(&old), Some(25.));
    assert_eq!(sample(110, 20, 0).unwrap().active_pct(&old), Some(0.));
    assert_eq!(sample(100, 20, 10).unwrap().active_pct(&old), Some(100.));
    assert_eq!(sample(102, 19, 5).unwrap().active_pct(&old), None);
    assert!(sample(-1, 2, 3).is_none());
    for invalid in ["IDLE", "VMIN", "F1", "V0P1", ""] {
        assert!(Residency::floor([("VMIN".into(), 10), (invalid.into(), 2)]).is_none());
    }
    assert!(Residency::floor([("VNOM".into(), 10), ("VMAX".into(), 20)]).is_none());
}

#[test]
fn residency_survives_playback_without_inventing_gpu_utilization() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    let machine = MachineInfo {
        sensors: ["AVD", "AVE"]
            .map(|key| SensorInfo {
                id: format!("media/floor/{key}"),
                name: key.into(),
                kind: SensorKind::Residency,
            })
            .to_vec(),
        ..Default::default()
    };
    state.start_native(Arc::new(machine));
    let sample = |generation, values: [Reading<f32>; 2]| {
        clock::advance(Duration::from_secs(1));
        let mut s = Snapshot::new(clock::now());
        s.generation = generation;
        for (key, value) in ["AVD", "AVE"].into_iter().zip(values) {
            s.sensors.push(SensorSample {
                id: format!("media/floor/{key}"),
                kind: SensorKind::Residency,
                value,
            });
        }
        state.ingest(Arc::new(s));
    };
    state.set_page(Page::Processor);
    sample(1, [Reading::Unavailable; 2]);
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(1100., 700.);
    sample(2, [Reading::Value(12.5), Reading::Value(20.)]);
    h.frame();
    assert_eq!(h.label_text("media-AVD"), "12.5%");
    assert_eq!(h.label_text("media-AVE"), "20.0%");
    assert!(!h.visible("processor-0-gpu-Decode"));
    state.set_page(Page::PowerFreq);
    h.frame();
    let tree = agg_gui::widget::find_widget_by_id(h.app.root(), "sensor-table")
        .unwrap()
        .children()[0]
        .as_any()
        .unwrap()
        .downcast_ref::<agg_gui::widgets::TreeView>()
        .unwrap();
    let encoder = tree.nodes.iter().find(|node| node.label == "AVE").unwrap();
    let group = &tree.nodes[encoder.parent.unwrap()];
    assert_eq!(group.label, "Time above VMIN");
    assert_eq!(tree.nodes[group.parent.unwrap()].label, "Media engines");
    state.set_page(Page::Processor);
    h.frame();
    h.click("status-record");
    sample(3, [Reading::Unavailable; 2]);
    h.frame();
    assert_eq!(h.label_text("media-AVD"), "Unavailable");
    h.click("status-stop");
    state.set_page(Page::Recorder);
    h.frame();
    assert_eq!(h.label_text("flight-title-3"), "Media above VMIN");
    assert_eq!(h.label_text("flight-value-3"), "Unavailable");
    h.click("status-play");
    assert_eq!(h.label_text("flight-value-3"), "20.0 %");
    assert!(h.visible("flight-media-AVE"));
    state.set_page(Page::Processor);
    h.frame();
    assert_eq!(h.label_text("media-AVD"), "12.5%");
}

#[test]
fn demo_video_queues_have_their_own_card_and_link_to_the_adapter() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_interactive_demo();
    state.set_page(Page::Processor);
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(1100., 700.);
    h.frame();
    let graphics = h.rect("processor-gpu-0");
    let video = h.rect("processor-video-0");
    assert!(video.x >= graphics.x + graphics.width && (video.y - graphics.y).abs() < 1.);
    assert!(video.y >= 36.);
    assert_eq!(h.label_text("processor-video-title-0"), "Media engines");
    assert!(!h.visible("media-AVD"));
    state.edit_settings(|s| {
        s.language = taskmanager_core::language::Language::Spanish;
        s.motion = taskmanager_core::settings::Motion::Off;
        s.display_font = taskmanager_core::settings::DisplayFont::CascadiaCode;
        s.compress = true;
    });
    h.frame();
    assert_eq!(
        h.label_text("processor-video-title-0"),
        "Motores multimedia"
    );
    let name = h.rect("processor-0-gpu-Decode-name");
    let value = h.rect("processor-0-gpu-Decode");
    assert!(name.x + name.width <= value.x && value.x + value.width < video.x + video.width);
    h.click("processor-video-0");
    assert_eq!(
        state.device(),
        taskmanager_core::SeriesId::GpuUtil("gpu0".into())
    );
}
