//! Inspect all processor plots at the same historical sample.
mod common;
use agg_gui::{clock, ui_thread, Size};
use common::Harness;
use std::time::Duration;
use taskmanager_core::{
    settings::Motion,
    telemetry::CoreSample,
    AppState,
    Reading::{Unavailable, Value},
    SeriesId, Snapshot,
};

fn point(h: &mut Harness, name: &str, slot: usize) {
    let r = h.rect(name);
    let x = r.x + 3. + common::sample_x(h, r.width - 6., slot);
    h.app.on_mouse_move(x, h.size.height - r.y - r.height / 2.);
    h.frame();
}

#[test]
fn compare_logical_samples_and_release_the_cursor() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_native(Default::default());
    state.edit_settings(|s| s.motion = Motion::Off);
    state.show_performance(SeriesId::CpuTotal);
    for n in 1..=60 {
        let mut s = Snapshot::new(clock::now());
        s.generation = n;
        s.cpu.per_cpu = (0..8)
            .map(|i| CoreSample {
                util_pct: if n == 55 && i == 3 {
                    Unavailable
                } else {
                    Value((n + i) as f32)
                },
                kernel_pct: Value(i as f32),
            })
            .collect();
        state.ingest(s.into());
    }
    let mut h = Harness::with_state(state);
    h.size = Size::new(860., 620.);
    h.frame();
    assert!(h.visible("core-0-plot"));
    let live = h.label_text("core-0");
    assert!(live.ends_with("60.0%"));
    point(&mut h, "core-5-plot", 5);
    assert_eq!(h.label_text("cpu-probe-age"), "5 samples ago");
    assert_eq!(h.label_text("cpu-probe-name"), "CPU 5");
    assert_eq!(h.label_text("cpu-probe-kernel"), "Kernel  5.0%");
    assert!(h.label_text("core-0").ends_with("55.0%"));
    assert!(h.label_text("core-3").ends_with("Unavailable"));
    point(&mut h, "core-2-plot", 5);
    assert_eq!(h.label_text("cpu-probe-name"), "CPU 2");
    assert_eq!(h.label_text("cpu-probe-kernel"), "Kernel  2.0%");
    h.app.on_mouse_move(20., 20.);
    h.frame();
    assert_eq!(h.label_text("core-0"), live);
    assert!(!h.visible("cpu-probe-name"));
}

#[test]
fn compressed_grid_reports_an_average_and_keeps_its_controls() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_demo();
    state.edit_settings(|s| {
        s.compress = true;
        s.motion = Motion::Off;
        s.language = taskmanager_core::language::Language::Spanish
    });
    state.show_performance(SeriesId::CpuTotal);
    for _ in 0..240 {
        clock::advance(Duration::from_secs(1));
        state.tick_demo();
    }
    let mut h = Harness::with_state(state);
    h.size = Size::new(1100., 700.);
    h.frame();
    assert!(h.visible("core-0-plot"));
    h.mark("cpu-mode");
    point(&mut h, "core-2-plot", 43);
    assert!(h.label_text("cpu-probe-age").starts_with("Promedio"));
    assert!(h.is_marked("cpu-mode"));
    clock::advance(Duration::from_secs(1));
    h.state.tick_demo();
    h.frame();
    assert_eq!(h.label_text("cpu-probe-name"), "CPU 2");
    h.click("cpu-classes");
    assert!(!h.visible("cpu-probe-name"));
    for id in ["class-rate-0", "class-rate-1"] {
        let label = agg_gui::widget::find_widget_by_id(h.app.root(), id)
            .unwrap()
            .as_any()
            .unwrap()
            .downcast_ref::<agg_gui::Label>()
            .unwrap();
        assert_eq!(label.shown_text(), label.text_str(), "{id}");
    }
    let r = h.rect("class-rate-0-plot");
    h.app
        .on_mouse_move(r.x + r.width * 0.4, 700. - r.y - r.height / 2.);
    h.frame();
    assert!(h.label_text("cpu-probe-age").starts_with("Promedio"));
    assert!(h.label_text("cpu-probe-kernel").contains("Núcleo"));
    h.click("cpu-overall");
    assert!(!h.visible("cpu-probe-name"));
}

#[test]
fn cpu_model_and_compressed_age_fit_the_compact_panel() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_demo();
    state.edit_settings(|s| {
        s.compress = true;
        s.motion = Motion::Off;
        s.language = taskmanager_core::language::Language::Spanish
    });
    state.show_performance(SeriesId::CpuTotal);
    for _ in 0..240 {
        clock::advance(Duration::from_secs(1));
        state.tick_demo();
    }
    let mut h = Harness::with_state(state);
    h.size = Size::new(860., 620.);
    h.frame();
    assert!(h.visible("core-0-plot"));
    point(&mut h, "core-0-plot", 45);
    if let Some(path) = std::env::var_os("TASKMANAGER_CORES_PREVIEW") {
        let mut fb = agg_gui::Framebuffer::new(860, 620);
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        std::fs::write(
            path,
            agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 860, 620).unwrap(),
        )
        .unwrap();
    }
    for id in ["cpu-probe-age", "core-0", "core-5"] {
        let label = agg_gui::widget::find_widget_by_id(h.app.root(), id)
            .unwrap()
            .as_any()
            .unwrap()
            .downcast_ref::<agg_gui::Label>()
            .unwrap();
        assert_eq!(label.shown_text(), label.text_str(), "{id}");
    }
    assert!(h.rect("cpu-overall").x > h.rect("performance-title").x + 65.);
}

#[test]
fn cpu_and_preview_markers_reverse_without_resetting_on_rebuild() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    check_sliding_tabs(taskmanager_core::ThemeChoice::Light);
    check_sliding_tabs(taskmanager_core::ThemeChoice::Dark);
}

fn check_sliding_tabs(theme: taskmanager_core::ThemeChoice) {
    for (page, marker, first, last) in [
        (
            taskmanager_core::Page::Performance,
            "cpu-view-marker",
            "cpu-overall",
            "cpu-mode",
        ),
        (
            taskmanager_core::Page::Settings,
            "preview-marker",
            "preview-cpu",
            "preview-network",
        ),
    ] {
        let state = AppState::new();
        state.start_demo();
        state.set_theme(theme);
        state.set_page(page);
        let mut h = Harness::with_state(state);
        h.size = Size::new(1100., 700.);
        h.frame();
        if page == taskmanager_core::Page::Performance {
            h.click("cpu-overall");
            clock::advance(Duration::from_millis(450));
            h.frame();
        }
        if page == taskmanager_core::Page::Settings {
            h.click("jump-graphs");
            clock::advance(Duration::from_millis(450));
            h.frame();
        }
        let center = |h: &Harness, id: &str| {
            let r = h.rect(id);
            r.x + r.width / 2.
        };
        // Sample inside the top padding above the label, clear of the
        // underline. Selection colour must follow the marker during motion.
        let highlight = |h: &mut Harness, phase: &str| {
            let mut fb = agg_gui::Framebuffer::new(1100, 700);
            h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
            let pixels = fb.pixels_flipped();
            if let Some(dir) = std::env::var_os("TASKMANAGER_TAB_PREVIEW") {
                std::fs::create_dir_all(&dir).unwrap();
                let path =
                    std::path::Path::new(&dir).join(format!("{theme:?}-{marker}-{phase}.png"));
                std::fs::write(
                    path,
                    agg_gui::screenshot::encode_png_rgba(&pixels, 1100, 700).unwrap(),
                )
                .unwrap();
            }
            let tab = h.rect(first);
            let x = center(h, marker) as usize;
            let y = (700. - tab.y - tab.height + 2.) as usize;
            let i = 4 * (y * 1100 + x);
            pixels[i..i + 3].to_vec()
        };
        let start = center(&h, marker);
        let selected = highlight(&mut h, "start");
        assert!(
            selected[2] > selected[0].saturating_add(12),
            "missing blue tint on {marker}"
        );
        assert!((start - center(&h, first)).abs() < 1.);
        h.click(last);
        assert!((center(&h, marker) - start).abs() < 1.);
        clock::advance(Duration::from_millis(50));
        h.frame();
        let halfway = center(&h, marker);
        assert!(halfway > start && halfway < center(&h, last));
        let progress = (halfway - start) / (center(&h, last) - start);
        let expected = h.rect(first).width + progress * (h.rect(last).width - h.rect(first).width);
        assert!(
            (h.rect(marker).width + 10. - expected).abs() < 0.1,
            "{marker} changed width to fit an intervening label"
        );
        h.app.on_mouse_move(0., 0.);
        h.frame();
        assert_eq!(
            highlight(&mut h, "moving"),
            selected,
            "{marker} fill lagged behind the line"
        );
        let moving_width = h.rect(marker).width;
        h.click(first);
        assert!((center(&h, marker) - halfway).abs() < 1.);
        assert!((h.rect(marker).width - moving_width).abs() < 0.1);
        clock::advance(Duration::from_millis(260));
        h.frame();
        assert!((center(&h, marker) - start).abs() < 1.);
        h.state.edit_settings(|p| p.motion = Motion::Off);
        h.frame();
        h.click(last);
        assert!((center(&h, marker) - center(&h, last)).abs() < 1.);
    }
}

#[test]
fn probes_follow_sample_timestamps_and_the_recording_origin_after_seek() {
    use taskmanager_core::settings::SampleInterval;
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_interactive_demo();
    state.edit_settings(|s| s.motion = Motion::Off);
    state.show_performance(SeriesId::CpuTotal);
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(1100., 700.);
    h.frame();
    assert!(h.visible("core-0-plot"));
    h.click("status-record");
    for ms in [500, 3250, 500] {
        state.edit_settings(|s| {
            s.interval = if ms == 500 {
                SampleInterval::Half
            } else {
                SampleInterval::Three
            }
        });
        clock::advance(Duration::from_millis(ms));
        state.tick_demo();
        h.frame();
    }
    point(&mut h, "core-0-plot", 2);
    assert_eq!(h.label_text("cpu-probe-age"), "3.75 s ago");
    point(&mut h, "core-0-plot", 1);
    assert_eq!(h.label_text("cpu-probe-age"), "0.5 s ago");
    h.click("status-stop");
    point(&mut h, "core-0-plot", 2);
    assert_eq!(h.label_text("cpu-probe-age"), "00:00:00.50");
    h.click("status-play");
    clock::advance(Duration::from_millis(3750));
    state.tick_recorder();
    h.frame();
    point(&mut h, "core-0-plot", 1);
    assert_eq!(h.label_text("cpu-probe-age"), "00:00:00.50");
}

#[test]
fn compressed_probe_orders_live_ages_and_replay_offsets() {
    use taskmanager_core::settings::SampleInterval;
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_interactive_demo();
    state.edit_settings(|s| {
        s.motion = Motion::Off;
        s.compress = true;
        s.interval = SampleInterval::Half;
    });
    state.show_performance(SeriesId::CpuTotal);
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(860., 620.);
    h.frame();
    assert!(h.visible("core-0-plot"));
    h.click("status-record");
    for _ in 0..60 {
        clock::advance(Duration::from_millis(500));
        state.tick_demo();
    }
    h.frame();
    point(&mut h, "core-0-plot", 15);
    assert_eq!(h.label_text("cpu-probe-age"), "Average · 7.5–8 s ago");
    h.click("status-stop");
    point(&mut h, "core-0-plot", 15);
    assert_eq!(h.label_text("cpu-probe-age"), "Average · 00:22.00–00:22.50");
}

#[test]
fn switching_cpu_plots_keeps_the_header_bright_and_stats_in_place() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_interactive_demo();
    state.show_performance(SeriesId::CpuTotal);
    let mut h = Harness::with_state(state.clone());
    let crop = |h: &mut Harness, name: &str| {
        let r = h.rect(name);
        let w = h.size.width as usize;
        let mut fb = agg_gui::Framebuffer::new(w as u32, h.size.height as u32);
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        let x = r.x as usize * 4;
        let width = if name == "performance-title" {
            60
        } else {
            r.width as usize
        };
        fb.pixels_flipped()
            .chunks_exact(w * 4)
            .skip((h.size.height - r.y - r.height) as usize)
            .take(r.height as usize)
            .flat_map(|row| row[x..x + width * 4].iter().copied())
            .collect::<Vec<_>>()
    };
    for (width, compress) in [(1100., false), (860., true)] {
        state.edit_settings(|p| p.compress = compress);
        h.size = Size::new(width, 700.);
        clock::advance(Duration::from_secs(1));
        h.frame();
        let initial = crop(&mut h, "performance-title");
        let stats = h.rect("stat-Utilization");
        let mut age = None;
        for id in ["cpu-classes", "cpu-mode", "cpu-overall"] {
            h.click(id);
            if id == "cpu-mode" {
                assert!(
                    age.take().unwrap() == crop(&mut h, "cpu-probe-age"),
                    "rapid tab switch restarted fade"
                );
            }
            if id == "cpu-classes" {
                age = Some(crop(&mut h, "cpu-probe-age"));
            }
            assert!(
                crop(&mut h, "performance-title") == initial,
                "CPU title flashed on {id}"
            );
            assert_eq!(h.rect("stat-Utilization"), stats, "{id}");
            clock::advance(Duration::from_millis(50));
            let before_sample = (id == "cpu-classes").then(|| crop(&mut h, "cpu-probe-age"));
            state.tick_demo();
            h.frame();
            if let Some(before) = before_sample {
                let after = crop(&mut h, "cpu-probe-age");
                assert!(before == after, "sample reset fade");
                assert!(age.take().unwrap() != after, "plot never animated");
                age = Some(after);
            }
            assert!(
                crop(&mut h, "performance-title") == initial,
                "CPU title dimmed during {id}"
            );
            assert_eq!(h.rect("stat-Utilization"), stats, "{id}");
        }
    }
}

#[test]
fn logical_grid_balances_ten_cpus_on_resize_without_another_tick() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_interactive_demo();
    state.edit_settings(|p| p.motion = Motion::Off);
    state.show_performance(SeriesId::CpuTotal);
    let mut h = Harness::with_state(state);
    assert!(h.visible("core-0-plot"));
    for (width, columns) in [(1100., 5), (860., 4), (800., 3), (1242., 5)] {
        h.size = Size::new(width, 700.);
        h.frame();
        let first = h.rect("core-0-plot");
        let last = h.rect("core-9-plot");
        assert!((first.width - last.width).abs() <= 1.);
        assert!(first.width >= 77.);
        for i in 0..10 {
            let plot = h.rect(&format!("core-{i}-plot"));
            assert_eq!(plot.y == first.y, i < columns, "{width}: CPU {i}");
            assert_eq!(plot.x == first.x, i % columns == 0);
        }
    }
}

#[test]
fn stationary_pointer_follows_the_nearest_visible_cpu_reading_across_refreshes() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_native(Default::default());
    state.edit_settings(|s| s.motion = Motion::Fps60);
    state.show_performance(SeriesId::CpuTotal);
    let sample = |n| {
        let mut s = Snapshot::new(clock::now());
        s.generation = n;
        s.cpu.per_cpu = (0..8)
            .map(|i| CoreSample {
                util_pct: Value((n + i) as f32),
                kernel_pct: Value(i as f32),
            })
            .collect();
        state.ingest(s.into());
    };
    for n in 1..=60 {
        sample(n);
    }
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(860., 620.);
    h.frame();
    clock::advance(Duration::from_millis(100));
    point(&mut h, "core-5-plot", 5);
    assert!(h.label_text("core-0").ends_with("54.0%"));
    clock::advance(Duration::from_millis(800));
    h.frame();
    assert!(h.label_text("core-0").ends_with("55.0%"));
    clock::advance(Duration::from_millis(100));
    sample(61);
    h.frame();
    assert!(h.label_text("core-0").ends_with("55.0%"));
    clock::advance(Duration::from_millis(800));
    h.frame();
    assert!(h.label_text("core-0").ends_with("56.0%"));
}
