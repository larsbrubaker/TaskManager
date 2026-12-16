//! Memory activity is counted in pages over one sample, including during replay.
mod common;
use agg_gui::{clock, ui_thread, Size};
use common::Harness;
use taskmanager_core::{
    AppState,
    Reading::{Unavailable, Value},
    SeriesId, Snapshot,
};

#[test]
fn page_activity_distinguishes_idle_missing_and_older_recordings() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_native(Default::default());
    state.show_performance(SeriesId::MemoryUsed);
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(1100., 700.);
    let mut sample = Snapshot::new(clock::now());
    sample.generation = 1;
    sample.memory.total = Value(1024);
    sample.memory.used = Value(512);
    state.ingest(sample.clone().into());
    h.frame();
    assert!(!h.visible("swap-plot"));
    sample.generation = 2;
    sample.memory.swap_pages = Some([Value(0), Value(37)]);
    sample.memory.compressor_pages = Some([Value(89), Unavailable]);
    state.ingest(sample.clone().into());
    h.frame();
    assert_eq!(h.label_text("stat-Swap in"), "In  0");
    assert_eq!(h.label_text("stat-Swap out"), "Out  37");
    assert_eq!(h.label_text("stat-Compress"), "Compress  89");
    assert!(!h.label_text("stat-Expand").ends_with('0'));
    assert!(h.rect("swap-plot").width > 190.);
    assert!(h.rect("compressor-plot").height > 55.);
    sample.generation = 3;
    sample.memory.swap_pages = None;
    state.ingest(sample.into());
    h.frame();
    assert!(h.visible("swap-plot"));
    assert!(!h.label_text("stat-Swap out").ends_with("37"));
}

#[test]
fn replay_restores_counts_and_history_at_the_selected_sample() {
    use std::time::Duration;
    use taskmanager_core::Page;
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_native(Default::default());
    state.set_page(Page::Recorder);
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(1100., 700.);
    let push = |generation| {
        clock::advance(Duration::from_secs(1));
        let mut sample = Snapshot::new(clock::now());
        sample.generation = generation;
        sample.memory.total = Value(1024);
        sample.memory.used = Value(512);
        sample.memory.page_faults = Some(taskmanager_core::telemetry::PageFaults::CopyOnWrite([
            Value(generation * 80 + 16_777_217),
            Value(generation * 3),
        ]));
        sample.memory.backing = Some(taskmanager_core::telemetry::PageBacking {
            anonymous: Value(generation << 30),
            file_backed: Value(generation << 29),
        });
        sample.memory.page_lists = Some(taskmanager_core::telemetry::PageLists {
            active: Value(generation << 30),
            inactive: Value(generation << 28),
        });
        sample.memory.free_pages = Some(taskmanager_core::telemetry::FreePages {
            free: Value(generation << 28),
            speculative: Value(generation << 26),
        });
        sample.memory.purgeable = Some(Value(generation << 27));
        sample.memory.cached = Value((generation << 29) + (generation << 27));
        sample.memory.committed = Value(generation << 30);
        sample.memory.commit_limit = Some(Value((generation + 2) << 30));
        sample.memory.commit_peak = Some(Value((generation + 1) << 30));
        sample.memory.app = Value(generation << 30);
        sample.memory.wired = Value(generation << 28);
        sample.memory.compressed = Value(generation << 29);
        sample.memory.compressor_original = Some(Value(generation << 30));
        sample.memory.zero_filled = Some(Value(16_777_215 + generation));
        sample.memory.page_reuse = Some([Value(generation * 13), Value(generation * 2)]);
        sample.memory.page_ins = Value(generation * 4);
        sample.memory.page_outs = Value(generation * 7);
        sample.memory.swap_pages = Some([Value(generation * 5), Value(0)]);
        sample.memory.compressor_pages = Some([Value(generation * 7), Value(2)]);
        state.ingest(sample.into());
    };
    push(1);
    h.frame();
    h.click("flight-record");
    push(2);
    push(3);
    h.frame();
    h.click("flight-record");
    h.click("flight-prev");
    state.show_performance(SeriesId::MemoryUsed);
    h.frame();
    assert_eq!(h.label_text("cache-purgeable"), "Purgeable  256.0 MB");
    assert_eq!(
        h.label_text("cache-total"),
        format!(
            "Cached  {}",
            taskmanager_core::format::format_bytes(1280 << 20)
        )
    );
    assert_eq!(h.label_text("composition-app"), "App memory  2.0 GB");
    assert_eq!(h.label_text("composition-wired"), "Wired  512.0 MB");
    assert_eq!(h.label_text("composition-compressed"), "Compressed  1.0 GB");
    assert_eq!(h.label_text("pages-free"), "Free  512.0 MB");
    assert_eq!(h.label_text("pages-speculative"), "Speculative  128.0 MB");
    for id in [
        SeriesId::ZeroFilled,
        SeriesId::CopyOnWrite,
        SeriesId::CachedBytes,
        SeriesId::PurgeableBytes,
        SeriesId::AppBytes,
        SeriesId::WiredBytes,
        SeriesId::FreeBytes,
        SeriesId::SpeculativeBytes,
    ] {
        assert_eq!(
            state.telemetry().unwrap().history().get(&id).unwrap().len(),
            2
        );
    }
    assert_eq!(h.label_text("pages-active"), "Active  2.0 GB");
    assert_eq!(h.label_text("pages-inactive"), "Inactive  512.0 MB");
    assert_eq!(h.label_text("commit-used"), "Committed  2.0 GB");
    assert_eq!(h.label_text("commit-limit"), "Commit limit  4.0 GB");
    assert_eq!(h.label_text("stat-Peak commit"), "3.0 GB");
    assert_eq!(h.label_text("backing-anonymous"), "Anonymous  2.0 GB");
    assert_eq!(h.label_text("backing-file"), "File-backed  1.0 GB");
    assert_eq!(
        state
            .telemetry()
            .unwrap()
            .history()
            .get(&SeriesId::CommitLimit)
            .unwrap()
            .len(),
        2
    );
    assert_eq!(h.label_text("compressor-original"), "Original size  2.0 GB");
    assert_eq!(h.label_text("compressor-resident"), "Compressed  1.0 GB");
    assert_eq!(h.label_text("stat-Reactivated"), "Reactivated  26");
    assert_eq!(h.label_text("stat-Purged"), "Purged  4");
    assert_eq!(h.label_text("stat-Zero fill"), "Zero fill  16 777 217");
    assert_eq!(h.label_text("stat-Creation COW"), "COW  6");
    assert_eq!(h.label_text("stat-Page ins"), "In  8");
    assert_eq!(h.label_text("stat-Page outs"), "Out  14");
    assert_eq!(h.label_text("stat-Swap in"), "In  10");
    assert_eq!(h.label_text("stat-Compress"), "Compress  14");
    assert_eq!(h.label_text("stat-Faults"), "Total  16 777 377");
    assert_eq!(h.label_text("stat-COW"), "COW  6");
    assert!(!h.visible("stat-Major"));
    assert_eq!(
        state
            .telemetry()
            .unwrap()
            .history()
            .get(&SeriesId::SwapIn)
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn newest_memory_point_remains_reachable_beside_the_scrollbar() {
    use std::time::Duration;
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_demo();
    state.edit_settings(|p| p.motion = taskmanager_core::settings::Motion::Off);
    state.show_performance(SeriesId::MemoryUsed);
    for _ in 0..8 {
        clock::advance(Duration::from_secs(1));
        state.tick_demo();
    }
    let mut h = Harness::with_state(state);
    h.size = Size::new(1242., 791.);
    h.frame();
    let r = h.rect("compressor-plot");
    let y = 791. - r.y - r.height * 0.5;
    let mut render = |x| {
        h.app.on_mouse_move(x, y);
        h.frame();
        let mut fb = agg_gui::Framebuffer::new(1242, 791);
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        let pixels = fb.pixels_flipped();
        pixels
            .as_chunks::<{ 1242 * 4 }>()
            .0
            .iter()
            .skip(y as usize - 20)
            .take(40)
            .flat_map(|line| line[1080 * 4..1180 * 4].iter().copied())
            .collect::<Vec<_>>()
    };
    let plain = render(600.);
    let hover = render(r.x + r.width - 4.);
    assert!(
        plain != hover,
        "scrollbar blocked the most recent reading at {r:?}"
    );
}

#[test]
fn page_io_without_swap_has_its_own_chart_and_gaps() {
    let _clock = clock::scoped_virtual(None);
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.start_native(Default::default());
    state.show_performance(SeriesId::MemoryUsed);
    let mut h = Harness::with_state(state.clone());
    for (generation, input) in [(1, Value(43)), (2, Unavailable)] {
        let mut sample = Snapshot::new(clock::now());
        sample.generation = generation;
        sample.memory.page_ins = input;
        sample.memory.page_outs = Value(0);
        state.ingest(sample.into());
        h.frame();
        assert!(h.visible("page-io-plot"));
        assert!(!h.visible("fault-plot"));
        assert_eq!(h.label_text("stat-Page outs"), "Out  0");
        assert_eq!(
            h.label_text("stat-Page ins"),
            if generation == 1 {
                "In  43"
            } else {
                "In  Unavailable"
            }
        );
    }
}

#[test]
fn major_faults_are_not_copy_on_write_or_swap() {
    let _clock = clock::scoped_virtual(None);
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.start_native(Default::default());
    state.show_performance(SeriesId::MemoryUsed);
    let mut sample = Snapshot::new(clock::now());
    sample.generation = 1;
    sample.memory.swap_pages = Some([Value(3), Value(0)]);
    sample.memory.page_faults = Some(taskmanager_core::telemetry::PageFaults::Major([
        Value(57),
        Value(8),
    ]));
    state.ingest(sample.into());
    let h = Harness::with_state(state);
    assert_eq!(h.label_text("stat-Faults"), "Total  57");
    assert_eq!(h.label_text("stat-Major"), "Major  8");
    assert_eq!(h.rect("fault-plot").y, h.rect("swap-plot").y);
    assert!(!h.visible("stat-COW") && !h.visible("page-io-plot"));
}

#[test]
fn a_fault_sample_highlights_the_same_instant_across_memory_charts() {
    use std::time::Duration;
    let _clock = clock::scoped_virtual(None);
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.start_demo();
    state.edit_settings(|s| s.motion = taskmanager_core::settings::Motion::Off);
    state.show_performance(SeriesId::MemoryUsed);
    for _ in 0..15 {
        clock::advance(Duration::from_secs(1));
        state.tick_demo();
    }
    let mut h = Harness::with_state(state);
    h.size = Size::new(1100., 700.);
    h.frame();
    assert_linked_cursor(
        &mut h,
        [
            "swap-plot",
            "compressor-plot",
            "page-io-plot",
            "fault-plot",
            "memory-plot",
        ],
        3,
    );
}

#[test]
fn pressure_cursor_links_to_paging_activity() {
    use std::time::Duration;
    let _clock = clock::scoped_virtual(None);
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.start_demo();
    state.edit_settings(|s| s.motion = taskmanager_core::settings::Motion::Off);
    state.show_performance(SeriesId::MemoryUsed);
    for _ in 0..15 {
        clock::advance(Duration::from_secs(1));
        state.tick_demo();
    }
    let mut h = Harness::with_state(state);
    h.size = Size::new(1100., 700.);
    h.frame();
    h.app.on_mouse_move(780., 400.);
    // Keep faults, reuse and pressure in view together.
    h.app.on_mouse_wheel(780., 400., -10.);
    clock::advance(Duration::from_millis(500));
    h.frame();
    assert_linked_cursor(
        &mut h,
        [
            "page-io-plot",
            "fault-plot",
            "pressure-plot",
            "reuse-plot",
            "creation-plot",
        ],
        2,
    );
    // The backing graph adds another row below the compressor.
    h.app.on_mouse_wheel(780., 400., -6.);
    clock::advance(Duration::from_millis(500));
    h.frame();
    assert_linked_cursor(&mut h, ["pressure-plot", "compressor-size-plot"], 0);
    h.app.on_mouse_move(780., 400.);
    // Scroll one row before going to the new bottom of the longer page.
    h.app.on_mouse_wheel(780., 400., -5.);
    clock::advance(Duration::from_millis(500));
    h.frame();
    assert_linked_cursor(&mut h, ["compressor-size-plot", "backing-plot"], 0);
    h.app.on_mouse_move(780., 400.);
    h.app.on_mouse_wheel(780., 400., -5.);
    clock::advance(Duration::from_millis(500));
    h.frame();
    assert_linked_cursor(&mut h, ["backing-plot", "page-lists-plot"], 1);
    h.app.on_mouse_move(780., 400.);
    h.app.on_mouse_wheel(780., 400., -5.);
    clock::advance(std::time::Duration::from_millis(500));
    h.frame();
    assert_linked_cursor(&mut h, ["page-lists-plot", "cache-plot"], 1);
    h.app.on_mouse_move(780., 400.);
    h.app.on_mouse_wheel(780., 400., -3.);
    clock::advance(Duration::from_millis(500));
    h.frame();
    assert_linked_cursor(&mut h, ["cache-plot", "free-pages-plot"], 1);
    h.app.on_mouse_move(780., 400.);
    h.app.on_mouse_wheel(780., 400., -225.);
    clock::advance(Duration::from_millis(500));
    h.frame();
    assert_linked_cursor(&mut h, ["free-pages-plot", "composition-plot"], 1);
}

fn assert_linked_cursor<const N: usize>(h: &mut Harness, names: [&str; N], source: usize) {
    let plots = names.map(|name| h.rect(name));
    let trace = plots[source];
    for (id, rect) in names.iter().zip(plots) {
        assert!(
            rect.y >= 60. && rect.y + rect.height <= 650.,
            "{id} outside the scroll pane: {rect:?}"
        );
    }
    assert!(trace.y > 70., "trace under scroll fade: {trace:?}");
    let mut render = |x, y| {
        h.app.on_mouse_move(x, y);
        h.frame();
        let mut fb = agg_gui::Framebuffer::new(1100, 700);
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        let pixels = fb.pixels_flipped();
        plots.map(|r| {
            let x = r.x as usize;
            pixels
                .as_chunks::<{ 1100 * 4 }>()
                .0
                .iter()
                .skip((700. - r.y - r.height) as usize)
                .take(r.height as usize)
                .flat_map(|line| line[x * 4..(x + r.width as usize) * 4].iter().copied())
                .collect::<Vec<_>>()
        })
    };
    let plain = render(20., 20.);
    let probe = render(
        trace.x + trace.width - 24.,
        700. - trace.y - trace.height / 2.,
    );
    for i in 0..plots.len() {
        assert!(
            plain[i] != probe[i],
            "chart {i} did not follow the trace cursor"
        );
    }
    let cleared = render(20., 20.);
    assert!(cleared == plain);
}

#[test]
fn compressor_sizes_preserve_old_snapshots_zero_and_missing_readings() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_native(Default::default());
    state.show_performance(SeriesId::MemoryUsed);
    let mut h = Harness::with_state(state.clone());
    let mut sample = Snapshot::new(clock::now());
    sample.memory.total = Value(16 << 30);
    sample.memory.used = Value(8 << 30);
    sample.memory.compressed = Value(1 << 30);
    let mut json = serde_json::to_value(&sample).unwrap();
    assert!(json["memory"].get("compressor_original").is_none());
    let push = |json: &serde_json::Value, generation| {
        let mut sample: Snapshot = serde_json::from_value(json.clone()).unwrap();
        sample.generation = generation;
        state.ingest(sample.into());
    };
    push(&json, 1);
    h.frame();
    assert!(!h.visible("compressor-size-plot"));
    json["memory"]["compressor_original"] = serde_json::to_value(Value(3u64 << 30)).unwrap();
    push(&json, 2);
    h.frame();
    assert!(h.visible("compressor-size-plot"));
    assert_eq!(h.label_text("compressor-original"), "Original size  3.0 GB");
    assert_eq!(h.label_text("compressor-resident"), "Compressed  1.0 GB");
    json["memory"]["compressor_original"] = serde_json::to_value(Value(0u64)).unwrap();
    json["memory"]["compressed"] = serde_json::to_value(Unavailable::<u64>).unwrap();
    push(&json, 3);
    h.frame();
    assert_eq!(h.label_text("compressor-original"), "Original size  0 B");
    assert_eq!(
        h.label_text("compressor-resident"),
        "Compressed  Unavailable"
    );
    json["memory"]
        .as_object_mut()
        .unwrap()
        .remove("compressor_original");
    push(&json, 4);
    h.frame();
    assert_eq!(
        h.label_text("compressor-original"),
        "Original size  Unavailable"
    );
}

#[test]
fn compressor_size_cursor_moves_with_pressure_and_faults() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_interactive_demo();
    state.edit_settings(|s| s.motion = taskmanager_core::settings::Motion::Off);
    state.show_performance(SeriesId::MemoryUsed);
    let mut h = Harness::with_state(state);
    h.size = Size::new(1100., 700.);
    h.frame();
    h.app.on_mouse_move(780., 400.);
    h.app.on_mouse_wheel(780., 400., -12.);
    clock::advance(std::time::Duration::from_millis(500));
    h.frame();
    assert_linked_cursor(
        &mut h,
        [
            "fault-plot",
            "reuse-plot",
            "pressure-plot",
            "compressor-size-plot",
        ],
        3,
    );
}

#[test]
fn reactivation_and_purge_counts_distinguish_legacy_gaps_and_zero() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_native(Default::default());
    state.show_performance(SeriesId::MemoryUsed);
    let mut h = Harness::with_state(state.clone());
    let mut sample = Snapshot::new(clock::now());
    sample.memory.total = Value(16 << 30);
    sample.memory.used = Value(8 << 30);
    let legacy = serde_json::to_value(sample).unwrap();
    assert!(legacy["memory"].get("page_reuse").is_none());
    let mut push = |generation, json| {
        let mut sample: Snapshot = serde_json::from_value(json).unwrap();
        sample.generation = generation;
        state.ingest(sample.into());
        h.frame();
        assert_eq!(h.visible("reuse-plot"), generation > 1);
        if generation > 1 {
            let expected = if generation == 2 {
                "16 777 217"
            } else {
                "Unavailable"
            };
            assert_eq!(
                h.label_text("stat-Reactivated"),
                format!("Reactivated  {expected}")
            );
            let expected = if generation == 2 { "0" } else { "Unavailable" };
            assert_eq!(h.label_text("stat-Purged"), format!("Purged  {expected}"));
        }
    };
    push(1, legacy.clone());
    let mut current = legacy.clone();
    current["memory"]["page_reuse"] =
        serde_json::to_value([Value(16_777_217u64), Value(0)]).unwrap();
    push(2, current);
    push(3, legacy);
}

#[test]
fn resizing_paused_memory_wraps_activity_pairs_without_clipping_legends() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_interactive_demo();
    state.edit_settings(|p| {
        p.motion = taskmanager_core::settings::Motion::Off;
        p.language = taskmanager_core::language::Language::Spanish;
    });
    state.show_performance(SeriesId::MemoryUsed);
    let mut h = Harness::with_state(state);
    h.size = Size::new(1100., 900.);
    h.frame();
    assert_eq!(h.rect("swap-plot").y, h.rect("compressor-plot").y);
    h.size = Size::new(800., 900.);
    h.frame();
    let capture = |h: &mut Harness, extension: &str| {
        if let Some(path) = std::env::var_os("TASKMANAGER_NARROW_PAGING") {
            let mut fb = agg_gui::Framebuffer::new(800, 900);
            h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
            std::fs::write(
                std::path::Path::new(&path).with_extension(extension),
                agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 800, 900).unwrap(),
            )
            .unwrap();
        }
    };
    capture(&mut h, "png");
    for name in [
        "swap-plot",
        "compressor-plot",
        "page-io-plot",
        "fault-plot",
        "reuse-plot",
        "creation-plot",
    ] {
        let plot = h.rect(name);
        assert!(plot.width >= 250., "{name}: {plot:?}");
    }
    h.app.on_mouse_move(620., 400.);
    h.app.on_mouse_wheel(620., 400., -15.);
    clock::advance(std::time::Duration::from_millis(500));
    h.frame();
    capture(&mut h, "pressure.png");
    for name in [
        "stat-CPU wait",
        "stat-RAM pressure",
        "stat-I/O wait",
        "stat-Compress",
        "stat-Expand",
        "stat-Reactivated",
        "stat-Purged",
        "stat-Zero fill",
        "stat-Creation COW",
    ] {
        let label = agg_gui::widget::find_widget_by_id(h.app.root(), name)
            .unwrap()
            .as_any()
            .unwrap()
            .downcast_ref::<agg_gui::Label>()
            .unwrap();
        assert_eq!(label.shown_text(), label.text_str());
    }
    h.size = Size::new(1100., 900.);
    h.frame();
    assert_eq!(h.rect("swap-plot").y, h.rect("compressor-plot").y);
}

#[test]
fn virtual_memory_keeps_overcommit_and_preserves_missing_limits() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_native(Default::default());
    state.show_performance(SeriesId::MemoryUsed);
    let mut h = Harness::with_state(state.clone());
    let mut sample = Snapshot::new(clock::now());
    sample.memory.total = Value(16 << 30);
    sample.memory.used = Value(8 << 30);
    sample.memory.committed = Value(22 << 30);
    let legacy = serde_json::to_value(sample).unwrap();
    assert!(legacy["memory"].get("commit_limit").is_none());
    let push = |generation, json| {
        let mut sample: Snapshot = serde_json::from_value(json).unwrap();
        sample.generation = generation;
        state.ingest(sample.into());
    };
    push(1, legacy.clone());
    h.frame();
    assert!(!h.visible("commit-plot"));
    let mut current = legacy.clone();
    current["memory"]["commit_limit"] = serde_json::to_value(Value(12u64 << 30)).unwrap();
    push(2, current);
    h.frame();
    assert!(h.visible("commit-plot"));
    assert_eq!(h.label_text("commit-used"), "Committed  22.0 GB");
    assert_eq!(h.label_text("commit-limit"), "Commit limit  12.0 GB");
    assert!(!h.visible("stat-Peak commit"));
    push(3, legacy);
    h.frame();
    assert_eq!(h.label_text("commit-limit"), "Commit limit  Unavailable");
}

#[test]
fn commit_limit_cursor_tracks_resident_usage_across_a_limit_change() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_native(Default::default());
    state.edit_settings(|p| p.motion = taskmanager_core::settings::Motion::Off);
    state.show_performance(SeriesId::MemoryUsed);
    for generation in 1..=60 {
        clock::advance(std::time::Duration::from_secs(1));
        let mut sample = Snapshot::new(clock::now());
        sample.generation = generation;
        sample.memory.total = Value(8 << 30);
        sample.memory.used = Value((2 << 30) + generation * (25 << 20));
        sample.memory.committed = Value((5 << 30) + generation * (50 << 20));
        sample.memory.commit_limit = Some(Value(if generation < 30 { 6 << 30 } else { 10 << 30 }));
        state.ingest(sample.into());
    }
    let mut h = Harness::with_state(state);
    h.size = Size::new(1100., 700.);
    h.frame();
    assert_linked_cursor(&mut h, ["memory-plot", "commit-plot"], 1);
}

#[test]
fn backing_preserves_old_recordings_and_does_not_infer_counts_from_app_or_cache() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_native(Default::default());
    state.show_performance(SeriesId::MemoryUsed);
    let mut h = Harness::with_state(state.clone());
    let mut sample = Snapshot::new(clock::now());
    sample.memory.total = Value(16 << 30);
    sample.memory.used = Value(8 << 30);
    sample.memory.cached = Value(3 << 30);
    sample.memory.app = Value(5 << 30);
    let mut json = serde_json::to_value(sample).unwrap();
    assert!(json["memory"].get("backing").is_none());
    let push = |json: &serde_json::Value, generation| {
        let mut s: Snapshot = serde_json::from_value(json.clone()).unwrap();
        s.generation = generation;
        state.ingest(s.into());
    };
    push(&json, 1);
    h.frame();
    assert!(!h.visible("backing-plot"));
    json["memory"]["backing"] =
        serde_json::json!({"anonymous":Value(6u64<<30), "file_backed":Value(2u64<<30)});
    push(&json, 2);
    h.frame();
    assert!(h.visible("backing-plot"));
    assert_eq!(h.label_text("backing-anonymous"), "Anonymous  6.0 GB");
    assert_eq!(h.label_text("backing-file"), "File-backed  2.0 GB");
    json["memory"]["backing"] =
        serde_json::json!({"anonymous":Unavailable::<u64>, "file_backed":Value(0u64)});
    push(&json, 3);
    h.frame();
    assert_eq!(h.label_text("backing-anonymous"), "Anonymous  Unavailable");
    assert_eq!(h.label_text("backing-file"), "File-backed  0 B");
    json["memory"].as_object_mut().unwrap().remove("backing");
    push(&json, 4);
    h.frame();
    assert_eq!(h.label_text("backing-file"), "File-backed  Unavailable");
}

#[test]
fn page_backing_hover_tracks_other_byte_and_pressure_plots() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_interactive_demo();
    state.edit_settings(|s| s.motion = taskmanager_core::settings::Motion::Off);
    state.show_performance(SeriesId::MemoryUsed);
    let mut h = Harness::with_state(state);
    h.size = Size::new(1100., 700.);
    h.frame();
    h.app.on_mouse_move(780., 400.);
    h.app.on_mouse_wheel(780., 400., -16.);
    clock::advance(std::time::Duration::from_millis(500));
    h.frame();
    assert_linked_cursor(
        &mut h,
        ["pressure-plot", "compressor-size-plot", "backing-plot"],
        2,
    );
    h.app.on_mouse_move(780., 400.);
    h.app.on_mouse_wheel(780., 400., -5.);
    clock::advance(std::time::Duration::from_millis(500));
    h.frame();
    assert_linked_cursor(&mut h, ["backing-plot", "page-lists-plot"], 1);
}

#[test]
fn page_lists_preserve_missing_samples_and_zero() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_native(Default::default());
    state.edit_settings(|s| s.motion = taskmanager_core::settings::Motion::Off);
    state.show_performance(SeriesId::MemoryUsed);
    let mut h = Harness::with_state(state.clone());
    let mut sample = Snapshot::new(clock::now());
    sample.memory.total = Value(16 << 30);
    sample.memory.used = Value(8 << 30);
    let mut json = serde_json::to_value(sample).unwrap();
    assert!(json["memory"].get("page_lists").is_none());
    let push = |json: &serde_json::Value, generation| {
        let mut s: Snapshot = serde_json::from_value(json.clone()).unwrap();
        s.generation = generation;
        state.ingest(s.into());
    };
    push(&json, 1);
    h.frame();
    assert!(!h.visible("page-lists-plot"));
    json["memory"]["page_lists"] =
        serde_json::json!({"active":Value(6u64<<30), "inactive":Value(0u64)});
    push(&json, 2);
    h.frame();
    assert_eq!(h.label_text("pages-active"), "Active  6.0 GB");
    assert_eq!(h.label_text("pages-inactive"), "Inactive  0 B");
    json["memory"]["page_lists"] =
        serde_json::json!({"active":Unavailable::<u64>, "inactive":Value(3u64<<30)});
    push(&json, 3);
    h.frame();
    assert_eq!(h.label_text("pages-active"), "Active  Unavailable");
    assert_eq!(h.label_text("pages-inactive"), "Inactive  3.0 GB");
    json["memory"].as_object_mut().unwrap().remove("page_lists");
    push(&json, 4);
    h.frame();
    assert_eq!(h.label_text("pages-inactive"), "Inactive  Unavailable");
}

#[path = "paging/cache.rs"]
mod cache;
