//! Drive benchmark navigation, review, and progress at the minimum window size.
mod common;
use agg_gui::{clock, ui_thread, Size};
use common::Harness;
use std::time::Duration;
use taskmanager_core::{
    platform::benchmark::{Progress, STEPS},
    settings::Motion,
    AppState, Page,
};

fn page(mode: Motion) -> Harness {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.edit_settings(|s| s.motion = mode);
    state.set_disk_job(|_| panic!("unexpected disk job"));
    state.set_download_job(|_| panic!("unexpected transfer"));
    state.set_gpu_job(|| panic!("unexpected GPU job"));
    state.set_page(Page::Benchmarks);
    let mut h = Harness::with_state(state);
    h.size = Size::new(1100., 700.);
    h.frame();
    h
}

#[test]
fn test_list_is_vertical_and_indicator_follows_rapid_changes() {
    let _clock = clock::scoped_virtual(None);
    for mode in [Motion::Fps60, Motion::Off] {
        let mut h = page(mode);
        let top = h.rect("bench-mode-0");
        for i in 1..7 {
            let r = h.rect(&format!("bench-mode-{i}"));
            assert_eq!(r.x, top.x);
            assert_eq!(h.rect(&format!("bench-row-{i}")).height, r.height);
            assert!(r.y < top.y && r.y > h.rect("bench-all").y);
        }
        let marker = |h: &Harness| h.rect("bench-marker").y;
        let start = marker(&h);
        h.click("bench-mode-6");
        clock::advance(Duration::from_millis(55));
        h.frame();
        let mid = marker(&h);
        assert!(mid < start);
        h.click("bench-mode-0");
        if mode == Motion::Off {
            assert_eq!(marker(&h), start)
        } else {
            assert_eq!(marker(&h), mid)
        }
        clock::advance(Duration::from_millis(260));
        h.frame();
        assert_eq!(marker(&h), start);
    }
}

#[test]
fn history_review_never_starts_work_or_creates_a_duplicate() {
    let _clock = clock::scoped_virtual(None);
    let mut h = page(Motion::Fps60);
    h.state.set_cpu_job(|_| {
        let (tx, rx) = std::sync::mpsc::channel();
        tx.send(Ok(Progress {
            completed: STEPS,
            workers: 8,
            first: 123.45,
            second: Some(777.),
            adapter: None,
        }))
        .unwrap();
        Ok(rx)
    });
    h.click("bench-start");
    assert_eq!(h.label_text("bench-status"), "Complete");
    h.state
        .set_cpu_job(|_| panic!("history launched a benchmark"));
    h.click("bench-mode-5");
    h.click("bench-review-0");
    assert_eq!(h.label_text("bench-rate"), "123.45 M iterations/s");
    assert_eq!(h.label_text("bench-status"), "Review");
    assert!(!h.visible("bench-review-1"));
    h.click("bench-clear");
    assert!(!h.visible("bench-review-0"));
    assert_eq!(h.label_text("bench-rate"), "—");
}

#[test]
fn a_batch_updates_gauges_without_remounting_test_list() {
    let _clock = clock::scoped_virtual(None);
    let mut h = page(Motion::Fps60);
    h.state.set_disk_job(|_| panic!("unexpected disk job"));
    h.click("bench-start");
    h.mark("bench-mode-0");
    for _ in 0..5 {
        clock::advance(Duration::from_millis(20));
        h.frame();
    }
    assert!(h.is_marked("bench-mode-0"));
    assert_ne!(h.label_text("bench-rate"), "—");
    let stop = h.rect("bench-start");
    h.click("bench-start");
    assert_eq!(h.rect("bench-start"), stop);
}

#[test]
fn deltas_compare_like_worker_counts_only() {
    fn result(
        workers: usize,
        first: f64,
    ) -> Result<taskmanager_core::platform::benchmark::BenchmarkJob, String> {
        let (tx, rx) = std::sync::mpsc::channel();
        tx.send(Ok(Progress {
            completed: STEPS,
            workers,
            first,
            second: Some(777.),
            adapter: None,
        }))
        .unwrap();
        Ok(rx)
    }
    let mut h = page(Motion::Off);
    h.state.set_cpu_job(|_| result(8, 100.));
    h.click("bench-start");
    h.state.set_cpu_job(|_| result(4, 150.));
    h.click("bench-start");
    assert!(!h.visible("bench-change-0"));
    h.state.set_cpu_job(|_| result(8, 125.));
    h.click("bench-start");
    assert_eq!(h.label_text("bench-change-0"), "+25.0%");
    h.click("bench-review-1");
    h.click("bench-review-2");
    h.click("bench-start");
    assert_eq!(h.label_text("bench-rate"), "125.00 M iterations/s");
}

#[test]
fn compact_benchmarks_keep_every_test_above_the_score() {
    let _clock = clock::scoped_virtual(None);
    let mut h = page(Motion::Fps60);
    h.state
        .edit_settings(|p| p.language = taskmanager_core::language::Language::Spanish);
    h.size = Size::new(800., 600.);
    h.frame();
    let capture = |h: &mut Harness, name| {
        if let Some(path) = std::env::var_os("TM_BENCH_SIZE") {
            let mut fb = agg_gui::Framebuffer::new(800, 600);
            h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
            std::fs::write(
                std::path::Path::new(&path).join(format!("bench-{name}.png")),
                agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 800, 600).unwrap(),
            )
            .unwrap();
        }
    };
    h.state.set_cpu_job(|_| {
        let (tx, rx) = std::sync::mpsc::channel();
        tx.send(Ok(Progress {
            completed: STEPS,
            workers: 12,
            first: 123.45,
            second: Some(1456.78),
            adapter: None,
        }))
        .unwrap();
        Ok(rx)
    });
    h.click("bench-start");
    for _ in 0..36 {
        clock::advance(Duration::from_millis(17));
        h.frame();
    }
    capture(&mut h, "cpu");
    let name = h.rect("bench-name-0");
    assert!(name.width >= 65., "{name:?}");
    for id in ["bench-name-0", "bench-result-0", "bench-rate"] {
        let label = agg_gui::widget::find_widget_by_id(h.app.root(), id)
            .unwrap()
            .as_any()
            .unwrap()
            .downcast_ref::<agg_gui::Label>()
            .unwrap();
        assert_eq!(label.shown_text(), label.text_str(), "{id}");
    }
    let last = h.rect("bench-mode-6");
    let score = h.rect("bench-score");
    assert!(last.y > score.y + score.height + 20., "{last:?} {score:?}");
    h.click("bench-mode-6");
    clock::advance(Duration::from_millis(300));
    h.frame();
    capture(&mut h, "internet");
    assert_eq!(h.rect("bench-marker").y + 14., last.y + last.height / 2.);
}

#[test]
fn benchmark_highlight_tracks_the_marker_during_resize() {
    let _clock = clock::scoped_virtual(None);
    let mut h = page(Motion::Fps60);
    h.click("bench-mode-6");
    clock::advance(Duration::from_millis(90));
    for (width, height) in [(1100, 700), (800, 600), (1100, 700)] {
        h.size = Size::new(width as f64, height as f64);
        h.frame();
        let first = h.rect("bench-mode-0");
        let last = h.rect("bench-mode-6");
        let mark = h.rect("bench-marker");
        let mut fb = agg_gui::Framebuffer::new(width, height);
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        let pixels = fb.pixels_flipped();
        let color = |y: f64| {
            let at = 4
                * ((height as f64 - y) as usize * width as usize
                    + (first.x + first.width - 14.) as usize);
            &pixels[at..at + 3]
        };
        assert_ne!(
            color(mark.y + mark.height / 2.),
            color(first.y + first.height / 2.)
        );
        let selected = color(last.y + last.height / 2.);
        assert_ne!(selected, color(first.y + first.height / 2.));
        assert_ne!(selected, color(mark.y + mark.height / 2.));
    }
}

#[test]
fn portable_tests_stay_near_the_top_on_tall_windows() {
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.set_page(Page::Benchmarks);
    let mut h = Harness::with_state(state);
    h.size = Size::new(1200., 900.);
    h.frame();
    let r = h.rect("bench-mode-0");
    assert!(h.size.height - r.y - r.height < 140., "{r:?}");
}
