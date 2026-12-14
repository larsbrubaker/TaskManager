//! Installed RAM inventory is independent of usage and follows the recording.
use super::*;
use taskmanager_core::{MachineInfo, Reading, Snapshot};

#[test]
fn memory_specs_share_the_header_with_usage_and_survive_replay() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    let mut m = MachineInfo::default();
    m.memory.total = Reading::Value(32 << 30);
    m.memory.kind = Reading::Value("DDR5".into());
    m.memory.form_factor = Reading::Value("DIMM".into());
    m.memory.speed_mts = Reading::Value(5600);
    m.memory.slots_used = Reading::Value(2);
    m.memory.slots_total = Reading::Value(4);
    state.start_native(m.into());
    state.show_performance(SeriesId::MemoryUsed);
    let sample = |i| {
        let mut s = Snapshot::new(clock::now());
        s.generation = i;
        s.memory.used = Reading::Value((12 << 30) + i * (64 << 20));
        s.memory.total = Reading::Value(32 << 30);
        state.ingest(s.into());
        clock::advance(Duration::from_secs(1));
    };
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(1100., 700.);
    sample(1);
    h.frame();
    assert_eq!(h.label_text("memory-hardware"), "DDR5  ·  5600 MT/s");
    assert_eq!(h.label_text("stat-Slots used"), "2 / 4");
    assert_eq!(h.label_text("memory-slots"), "2 / 4");
    assert!(h.tooltip("memory-slots").unwrap().contains("Slots used"));
    h.click("status-record");
    for i in 2..=61 {
        sample(i);
    }
    h.frame();
    if let Some(path) = std::env::var_os("TASKMANAGER_RAM_PREVIEW") {
        let mut fb = agg_gui::Framebuffer::new(1100, 700);
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        std::fs::write(
            path,
            agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 1100, 700).unwrap(),
        )
        .unwrap();
    }
    h.click("status-stop");
    h.click("status-play");
    h.size = Size::new(800., 600.);
    h.frame();
    assert_eq!(h.label_text("memory-slots"), "2 / 4");
    assert!(h.rect("stat-Swap used").y > 70.);
    assert!(h.rect("memory-slots").x + h.rect("memory-slots").width < h.size.width);
    if let Some(path) = std::env::var_os("TASKMANAGER_RAM_NARROW") {
        let mut fb = agg_gui::Framebuffer::new(800, 600);
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        std::fs::write(
            path,
            agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 800, 600).unwrap(),
        )
        .unwrap();
    }
    for id in [
        "memory-usage",
        "memory-hardware",
        "memory-slots",
        "stat-In use",
        "stat-Total",
    ] {
        let text = agg_gui::widget::find_widget_by_id(h.app.root(), id)
            .unwrap()
            .as_any()
            .unwrap()
            .downcast_ref::<agg_gui::Label>()
            .unwrap();
        assert_eq!(text.shown_text(), text.text_str());
    }
}

#[test]
fn package_memory_does_not_advertise_slots_or_a_transfer_rate() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_demo();
    state.show_performance(SeriesId::MemoryUsed);
    let mut h = Harness::with_state(state);
    h.frame();
    assert_eq!(h.label_text("memory-hardware"), "LPDDR5X");
    assert!(!h.visible("memory-slots"));
}

#[test]
fn memory_totals_stay_between_usage_and_activity_when_resizing() {
    use taskmanager_core::{
        language::Language,
        settings::{DisplayFont, Motion},
    };
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_interactive_demo();
    state.show_performance(SeriesId::MemoryUsed);
    state.edit_settings(|s| {
        s.motion = Motion::Off;
        s.display_font = DisplayFont::CascadiaCode;
        s.language = Language::Spanish;
    });
    let mut h = Harness::with_state(state.clone());
    for width in [1100., 800., 1242.] {
        h.size = Size::new(width, 600.);
        h.frame();
        if width == 800. {
            super::responsive::preview(&mut h, "memory");
        }
        let usage = h.rect("memory-plot");
        let activity = h.rect("swap-plot");
        let ids = [
            "stat-In use",
            "stat-Available",
            "stat-Cached",
            "stat-Swap used",
        ];
        let cells = ids.map(|id| h.rect(id));
        for (id, cell) in ids.into_iter().zip(cells) {
            assert!(
                cell.y >= 60. && cell.y + cell.height <= usage.y,
                "{id} {cell:?} below {usage:?}"
            );
            assert!(
                cell.y >= activity.y + activity.height,
                "{id} {cell:?} above {activity:?}"
            );
            let label = agg_gui::widget::find_widget_by_id(h.app.root(), id)
                .unwrap()
                .as_any()
                .unwrap()
                .downcast_ref::<agg_gui::Label>()
                .unwrap();
            assert_eq!(label.shown_text(), label.text_str());
        }
        assert_eq!(cells[0].y, cells[1].y);
        assert_eq!(cells[2].y, cells[3].y);
        assert_eq!(cells[0].y > cells[2].y, width == 800.);
        clock::advance(Duration::from_secs(1));
        state.tick_demo();
        h.frame();
        assert_eq!(cells, ids.map(|id| h.rect(id)));
        h.size.height = 900.;
        h.frame();
        assert!(h.rect("memory-plot").height > usage.height + 100.);
        h.size.height = 600.;
        h.frame();
        assert_eq!(usage, h.rect("memory-plot"));
    }
}
