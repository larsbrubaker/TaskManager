//! Settings shares Performance's measured page activity and full precision legends.
mod common;
use agg_gui::{clock, ui_thread, Key, Modifiers};
use common::Harness;
use taskmanager_core::{
    settings::Motion,
    telemetry::PageFaults,
    AppState, Page,
    Reading::{Unavailable, Value},
    Snapshot,
};

#[test]
fn major_faults_keep_precision_and_survive_a_gap_and_new_swap_history() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _time = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_native(Default::default());
    state.set_page(Page::Settings);
    state.edit_settings(|p| p.motion = Motion::Off);
    let sample = |generation, counts, swap| {
        let mut s = Snapshot::new(clock::now());
        s.generation = generation;
        s.memory.used = Value(4 << 30);
        s.memory.total = Value(8 << 30);
        s.memory.page_faults = Some(PageFaults::Major(counts));
        s.memory.swap_pages = swap;
        state.ingest(s.into());
    };
    sample(1, [Unavailable; 2], None);
    let mut h = Harness::with_state(state.clone());
    h.click("jump-graphs");
    h.click("preview-memory");
    assert!(!h.visible("preview-device"));
    sample(2, [Value(16_777_217), Value(0)], None);
    h.frame();
    h.click("preview-device");
    h.app.on_key_down(Key::ArrowDown, Modifiers::default());
    h.app.on_key_down(Key::Enter, Modifiers::default());
    h.frame();
    assert_eq!(h.label_text("settings-page-units"), "Faults/sample");
    assert_eq!(h.label_text("settings-page-first"), "Total  16 777 217");
    assert_eq!(h.label_text("settings-page-second"), "Major  0");
    sample(3, [Unavailable; 2], Some([Value(5), Value(1)]));
    h.frame();
    assert_eq!(h.property("preview-device", "selected"), "2");
    assert_eq!(h.label_text("settings-page-first"), "Total  Unavailable");
    assert_eq!(h.label_text("settings-page-second"), "Major  Unavailable");
    sample(4, [Value(11), Value(2)], None);
    h.frame();
    assert_eq!(h.label_text("settings-page-second"), "Major  2");
    h.click("preview-device");
    h.app.on_key_down(Key::ArrowUp, Modifiers::default());
    h.app.on_key_down(Key::Enter, Modifiers::default());
    h.frame();
    assert_eq!(h.label_text("settings-page-units"), "Pages/sample");
    assert_eq!(h.label_text("settings-page-first"), "In  Unavailable");
}

#[test]
fn legacy_cow_alone_does_not_offer_page_creation_or_turn_a_gap_into_zero() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _time = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_native(Default::default());
    state.set_page(Page::Settings);
    state.edit_settings(|p| p.motion = Motion::Off);
    let sample = |generation, zero_filled| {
        let mut s = Snapshot::new(clock::now());
        s.generation = generation;
        s.memory.used = Value(4 << 30);
        s.memory.total = Value(8 << 30);
        s.memory.page_faults = Some(PageFaults::CopyOnWrite([Value(42), Value(generation)]));
        s.memory.zero_filled = zero_filled;
        let json = serde_json::to_value(s).unwrap();
        assert_eq!(
            json["memory"].get("zero_filled").is_some(),
            zero_filled.is_some()
        );
        state.ingest(serde_json::from_value::<Snapshot>(json).unwrap().into());
    };
    sample(1, None);
    let mut h = Harness::with_state(state.clone());
    h.click("jump-graphs");
    h.click("preview-memory");
    let next = |h: &mut Harness, count: &str| {
        assert_eq!(h.property("preview-device", "options"), count);
        h.click("preview-device");
        h.app.on_key_down(Key::ArrowDown, Modifiers::default());
        h.app.on_key_down(Key::Enter, Modifiers::default());
        h.frame();
    };
    next(&mut h, "2");
    assert!(h.visible("settings-fault-plot"));
    sample(2, Some(Value(0)));
    h.frame();
    next(&mut h, "3");
    assert!(h.visible("settings-creation-plot"));
    assert_eq!(h.label_text("settings-page-first"), "Zero fill  0");
    assert_eq!(h.label_text("settings-page-second"), "COW  2");
    sample(3, None);
    h.frame();
    assert_eq!(
        h.label_text("settings-page-first"),
        "Zero fill  Unavailable"
    );
    assert_eq!(h.label_text("settings-page-second"), "COW  3");
}

#[test]
fn peak_commit_follows_windows_samples_without_inventing_a_legacy_peak() {
    use taskmanager_core::SeriesId;
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _time = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_native(Default::default());
    state.edit_settings(|s| s.motion = Motion::Off);
    let sample = |generation, peak| {
        clock::advance(std::time::Duration::from_secs(1));
        let mut s = Snapshot::new(clock::now());
        s.generation = generation;
        s.memory.used = Value(4 << 30);
        s.memory.total = Value(8 << 30);
        s.memory.committed = Value(6 << 30);
        s.memory.commit_limit = Some(Value(12 << 30));
        s.memory.commit_peak = peak;
        let json = serde_json::to_string(&s).unwrap();
        state.ingest(serde_json::from_str::<Snapshot>(&json).unwrap().into());
    };
    sample(1, None);
    state.show_performance(SeriesId::MemoryUsed);
    let mut h = Harness::with_state(state.clone());
    h.size = agg_gui::Size::new(800., 600.);
    h.frame();
    assert!(h.visible("commit-limit"));
    assert!(!h.visible("commit-peak"));
    sample(2, Some(Value(20 << 30)));
    h.frame();
    assert_eq!(h.label_text("commit-peak"), "Peak commit  20.0 GB");
    h.size = agg_gui::Size::new(1100., 900.);
    h.frame();
    assert_eq!(h.rect("commit-peak").y, h.rect("commit-limit").y);
    h.size = agg_gui::Size::new(800., 600.);
    state.set_page(Page::Settings);
    h.frame();
    h.click("jump-graphs");
    h.click("preview-memory");
    h.click("preview-device");
    h.app.on_key_down(Key::ArrowDown, Modifiers::default());
    h.app.on_key_down(Key::Enter, Modifiers::default());
    h.frame();
    assert_eq!(h.label_text("settings-commit-peak"), "Peak commit  20.0 GB");
    let peak = h.rect("settings-commit-peak");
    let range = h.rect("settings-preview-range");
    assert!(peak.x + peak.width <= range.x && peak.y >= 0.);
    sample(3, None);
    h.frame();
    assert_eq!(
        h.label_text("settings-commit-peak"),
        "Peak commit  Unavailable"
    );
    sample(4, Some(Value(22 << 30)));
    h.frame();
    assert_eq!(h.label_text("settings-commit-peak"), "Peak commit  22.0 GB");
    let gib = (1u64 << 30) as f32;
    let data = state.telemetry().unwrap();
    let history = data.history().get(&SeriesId::CommitPeak).unwrap();
    assert_eq!(
        history.iter().collect::<Vec<_>>(),
        [Unavailable, Value(20. * gib), Unavailable, Value(22. * gib)]
    );
    drop(data);
    state.edit_settings(|s| {
        s.language = taskmanager_core::language::Language::Spanish;
        s.display_font = taskmanager_core::settings::DisplayFont::CascadiaCode;
        s.colored = false;
        s.compress = true;
    });
    h.frame();
    assert_eq!(
        h.label_text("settings-commit-peak"),
        "Máximo confirmado  22.0 GB"
    );
    let peak = h.rect("settings-commit-peak");
    let range = h.rect("settings-preview-range");
    assert!(peak.x + peak.width <= range.x && range.width > 90.);
    if let Some(path) = std::env::var_os("TASKMANAGER_PEAK_PREVIEW") {
        let mut fb = agg_gui::Framebuffer::new(800, 600);
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        std::fs::write(
            path,
            agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 800, 600).unwrap(),
        )
        .unwrap();
    }
}

#[test]
fn tagged_pages_replay_across_gaps_in_both_memory_views() {
    use taskmanager_core::{telemetry::TaggedPages, SeriesId};
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_native(Default::default());
    state.edit_settings(|s| s.motion = Motion::Off);
    let sample = |generation, tagged_pages| {
        let mut s = Snapshot::new(clock::now());
        s.generation = generation;
        s.memory.used = Value(4 << 30);
        s.memory.total = Value(8 << 30);
        s.memory.tagged_pages = tagged_pages;
        let json = serde_json::to_value(&s).unwrap();
        assert_eq!(
            json["memory"].get("tagged_pages").is_some(),
            tagged_pages.is_some()
        );
        let decoded: Snapshot = serde_json::from_value(json).unwrap();
        assert_eq!(decoded.memory.tagged_pages, tagged_pages);
        state.ingest(decoded.into());
    };
    let capture = |h: &mut Harness, name| {
        if let Some(prefix) = std::env::var_os("TASKMANAGER_TAGGED_PREVIEW") {
            let mut fb = agg_gui::Framebuffer::new(h.size.width as u32, h.size.height as u32);
            h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
            std::fs::write(
                format!("{}-{name}.png", prefix.to_string_lossy()),
                agg_gui::screenshot::encode_png_rgba(
                    &fb.pixels_flipped(),
                    h.size.width as u32,
                    h.size.height as u32,
                )
                .unwrap(),
            )
            .unwrap();
        }
    };
    sample(1, None);
    state.show_performance(SeriesId::MemoryUsed);
    let mut h = Harness::with_state(state.clone());
    h.size = agg_gui::Size::new(1100., 900.);
    h.frame();
    assert!(!h.visible("tagged-plot"));
    sample(
        2,
        Some(TaggedPages {
            resident: Value(2 << 30),
            compressed: Unavailable,
        }),
    );
    h.frame();
    assert!(!h.visible("tagged-plot"));
    sample(
        3,
        Some(TaggedPages {
            resident: Value(2 << 30),
            compressed: Value(0),
        }),
    );
    h.frame();
    assert_eq!(h.label_text("tagged-resident"), "Resident  2.0 GB");
    assert_eq!(h.label_text("tagged-compressed"), "Compressed  0 B");
    state.set_page(Page::Settings);
    h.size = agg_gui::Size::new(800., 600.);
    h.frame();
    h.click("jump-graphs");
    h.click("preview-memory");
    h.click("preview-device");
    h.app.on_key_down(Key::ArrowDown, Modifiers::default());
    h.app.on_key_down(Key::Enter, Modifiers::default());
    h.frame();
    assert_eq!(
        h.label_text("settings-tagged-compressed"),
        "Compressed  0 B"
    );
    sample(4, None);
    h.frame();
    assert_eq!(
        h.label_text("settings-tagged-resident"),
        "Resident  Unavailable"
    );
    assert_eq!(
        h.label_text("settings-tagged-compressed"),
        "Compressed  Unavailable"
    );
    let history = state
        .telemetry()
        .unwrap()
        .history()
        .get(&SeriesId::TaggedCompressed)
        .unwrap()
        .iter()
        .collect::<Vec<_>>();
    assert_eq!(history, [Unavailable, Unavailable, Value(0.), Unavailable]);
    for i in 5..=60 {
        let resident = (1536 + (i * 16 % 512)) << 20;
        sample(
            i,
            Some(TaggedPages {
                resident: Value(resident),
                compressed: Value((256 + i * 4) << 20),
            }),
        );
    }
    state.edit_settings(|s| {
        s.language = taskmanager_core::language::Language::Spanish;
        s.display_font = taskmanager_core::settings::DisplayFont::CascadiaCode;
    });
    h.frame();
    assert_eq!(
        h.label_text("settings-tagged-compressed"),
        "Comprimida  496.0 MB"
    );
    capture(&mut h, "settings");
    state.show_performance(SeriesId::MemoryUsed);
    h.size = agg_gui::Size::new(1100., 900.);
    h.frame();
    assert_eq!(h.label_text("tagged-compressed"), "Comprimida  496.0 MB");
    capture(&mut h, "performance");
}

#[test]
fn list_backing_keeps_linux_scope_and_independent_gaps_in_both_views() {
    use taskmanager_core::SeriesId;
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_native(Default::default());
    state.edit_settings(|s| s.motion = Motion::Off);
    let sample = |generation, pair: Option<[_; 2]>| {
        let mut s = Snapshot::new(clock::now());
        s.generation = generation;
        s.memory.total = Value(8 << 30);
        s.memory.used = Value(4 << 30);
        let mut json = serde_json::to_value(s).unwrap();
        assert!(json["memory"].get("list_backing").is_none());
        if let Some([anon, file]) = pair {
            json["memory"]["list_backing"] =
                serde_json::json!({"anonymous":anon,"file_backed":file});
        }
        let decoded: Snapshot = serde_json::from_value(json.clone()).unwrap();
        assert_eq!(
            serde_json::to_value(&decoded).unwrap()["memory"],
            json["memory"]
        );
        state.ingest(decoded.into());
    };
    sample(1, None);
    state.show_performance(SeriesId::MemoryUsed);
    let mut h = Harness::with_state(state.clone());
    sample(2, Some([Value(1u64 << 30), Unavailable]));
    h.frame();
    assert!(!h.visible("list-backing-plot"));
    sample(3, Some([Value(2 << 30), Value(0)]));
    h.frame();
    assert!(!h.visible("backing-plot"));
    assert_eq!(h.label_text("list-anonymous"), "Anonymous  2.0 GB");
    assert_eq!(h.label_text("list-file"), "File-backed  0 B");
    state.set_page(Page::Settings);
    h.size = agg_gui::Size::new(800., 600.);
    h.frame();
    h.click("jump-graphs");
    h.click("preview-memory");
    h.click("preview-device");
    h.app.on_key_down(Key::ArrowDown, Modifiers::default());
    h.app.on_key_down(Key::Enter, Modifiers::default());
    h.frame();
    assert_eq!(h.label_text("settings-list-file"), "File-backed  0 B");
    sample(4, Some([Unavailable, Value(1 << 30)]));
    h.frame();
    assert_eq!(
        h.label_text("settings-list-anonymous"),
        "Anonymous  Unavailable"
    );
    assert_eq!(h.label_text("settings-list-file"), "File-backed  1.0 GB");
    for i in 5..=60 {
        sample(
            i,
            Some([Value((1024 + i * 20) << 20), Value((2048 - i * 12) << 20)]),
        );
    }
    state.edit_settings(|s| s.language = taskmanager_core::language::Language::Spanish);
    h.frame();
    assert_eq!(h.label_text("settings-list-file"), "De archivos  1.3 GB");
    if let Some(path) = std::env::var_os("TASKMANAGER_LIST_PREVIEW") {
        let mut fb = agg_gui::Framebuffer::new(800, 600);
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        std::fs::write(
            path,
            agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 800, 600).unwrap(),
        )
        .unwrap();
    }
}
