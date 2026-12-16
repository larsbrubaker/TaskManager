//! Runnable threads include executing work. Processor queues exclude it.
mod common;
use agg_gui::{clock, ui_thread, Size};
use common::Harness;
use taskmanager_core::{
    platform::parse::procfs::parse_proc_stat_cpus,
    telemetry::CpuDemand,
    AppState,
    Reading::{Unavailable, Value},
    SeriesId, Snapshot,
};

#[test]
fn runnable_count_does_not_include_blocked_tasks() {
    let blocked = |s| parse_proc_stat_cpus(s).blocked;
    assert_eq!(blocked("procs_running 7\nprocs_blocked 80"), Some(80));
    assert_eq!(blocked("procs_blocked 0"), Some(0));
    for bad in [
        "procs_running 7",
        "procs_blocked -1",
        "procs_blocked 4294967296",
        "procs_blocked ?",
    ] {
        assert_eq!(blocked(bad), None);
    }
    let read = |s| parse_proc_stat_cpus(s).runnable;
    assert_eq!(
        read("cpu 1 2 3 4\nprocs_running 7\nprocs_blocked 80"),
        Some(7)
    );
    assert_eq!(read("procs_running 0"), Some(0));
    for invalid in [
        "procs_blocked 4",
        "procs_running -1",
        "procs_running 4294967296",
        "procs_running n/a",
    ] {
        assert_eq!(read(invalid), None);
    }
}

#[test]
fn queue_and_runnable_have_distinct_units_and_preserve_sample_gaps() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    for (demand, id, title) in [
        (
            CpuDemand::Queued(Value(0)),
            SeriesId::CpuQueue,
            "CPU queue  0",
        ),
        (
            CpuDemand::Runnable(Value(7)),
            SeriesId::CpuRunnable,
            "Runnable  7",
        ),
    ] {
        let state = AppState::new();
        state.start_native(Default::default());
        let mut h = Harness::with_state(state.clone());
        h.size = Size::new(860., 620.);
        let mut s = Snapshot::new(clock::now());
        s.generation = 1;
        state.ingest(s.clone().into());
        h.frame();
        assert!(!h.visible("summary-demand"));
        s.generation = 2;
        s.cpu_demand = Some(demand);
        state.ingest(s.clone().into());
        h.frame();
        assert_eq!(h.label_text("summary-demand"), title);
        h.click("summary-cpu-card");
        assert!(h.visible("demand-plot"));
        assert_eq!(h.label_text("cpu-demand"), title);
        assert!(!h.visible("cpu-blocked"));
        s.generation = 3;
        s.cpu_demand = None;
        state.ingest(s.into());
        h.frame();
        assert!(h.label_text("cpu-demand").ends_with("Unavailable"));
        let data = state.telemetry().unwrap();
        let history = data.history().get(&id).unwrap();
        assert_eq!(history.len(), 3);
        assert_eq!(history.latest(), Some(Unavailable));
    }
}

#[test]
fn queue_and_load_cursors_share_a_pixel_column() {
    use agg_gui::{Framebuffer, GfxCtx};
    use std::time::Duration;
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _time = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_demo();
    state.edit_settings(|p| {
        p.motion = taskmanager_core::settings::Motion::Off;
        p.language = taskmanager_core::language::Language::Spanish;
    });
    for _ in 0..60 {
        clock::advance(Duration::from_secs(1));
        state.tick_demo();
    }
    state.show_performance(SeriesId::CpuTotal);
    let mut h = Harness::with_state(state);
    h.click("cpu-overall");
    for (w, height) in [(860usize, 620usize), (1100, 700)] {
        h.size = Size::new(w as f64, height as f64);
        h.frame();
        assert!(h.label_text("cpu-demand").starts_with("Cola CPU"));
        let plots = ["cpu-load-plot", "demand-plot", "load-average-plot"].map(|name| h.rect(name));
        let mut render = |x, y| {
            h.app.on_mouse_move(x, y);
            h.frame();
            let mut fb = Framebuffer::new(w as u32, height as u32);
            h.app.paint(&mut GfxCtx::new(&mut fb));
            fb.pixels_flipped()
        };
        let plain = render(20., 20.);
        let source = plots[1];
        let hover = render(
            source.x + source.width * 0.4,
            height as f64 - source.y - source.height * 0.5,
        );
        if w == 860 {
            if let Some(path) = std::env::var_os("TASKMANAGER_CPU_QUEUE_PREVIEW") {
                std::fs::write(
                    path,
                    agg_gui::screenshot::encode_png_rgba(&hover, w as u32, height as u32).unwrap(),
                )
                .unwrap();
            }
        }
        // The hairline changes a full vertical column. Ignore the tooltip
        // and markers, which only cover a fraction of each graph.
        let columns = plots.map(|r| {
            let y = (height as f64 - r.y - r.height) as usize;
            (r.x as usize..(r.x + r.width) as usize)
                .filter(|x| {
                    (y..y + r.height as usize)
                        .filter(|row| {
                            let pos = 4 * (row * w + x);
                            plain[pos..pos + 4] != hover[pos..pos + 4]
                        })
                        .count() as f64
                        > 0.85 * r.height
                })
                .collect::<Vec<_>>()
        });
        assert!(!columns[0].is_empty());
        assert_eq!(columns[0], columns[1]);
        if w == 1100 {
            assert_eq!(columns[0], columns[2]);
        }
        assert!(render(20., 20.) == plain);
    }
}

#[test]
fn settings_follows_runnable_and_io_wait_through_gaps() {
    use agg_gui::{Key, Modifiers};
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _time = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_native(Default::default());
    state.edit_settings(|p| p.motion = taskmanager_core::settings::Motion::Off);
    let mut s = Snapshot::new(clock::now());
    s.generation = 1;
    s.cpu_demand = Some(CpuDemand::Runnable(Value(7)));
    let mut json = serde_json::to_value(&s).unwrap();
    assert!(json.get("io_blocked").is_none());
    json["io_blocked"] = serde_json::to_value(Value(3u32)).unwrap();
    let sample: Snapshot = serde_json::from_value(json).unwrap();
    state.ingest(sample.into());
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(860., 620.);
    h.frame();
    h.click("summary-cpu-card");
    assert_eq!(h.label_text("cpu-blocked"), "I/O blocked  3");
    state.set_page(taskmanager_core::Page::Settings);
    h.frame();
    h.click("jump-graphs");
    h.click("preview-device");
    h.app.on_key_down(Key::ArrowDown, Modifiers::default());
    h.app.on_key_down(Key::Enter, Modifiers::default());
    h.frame();
    assert_eq!(h.label_text("settings-demand"), "Runnable  7");
    assert_eq!(h.label_text("settings-blocked"), "I/O blocked  3");
    s.generation = 2;
    s.cpu_demand = None;
    state.ingest(s.into());
    h.frame();
    assert_eq!(h.label_text("settings-demand"), "Runnable  —");
    assert_eq!(h.label_text("settings-blocked"), "I/O blocked  —");
}
