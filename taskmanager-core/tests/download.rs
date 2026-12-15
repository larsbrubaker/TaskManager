//! Download controls and worker lifetime, with no network access.
mod common;
use agg_gui::{ui_thread, Size};
use common::Harness;
use std::{
    cell::RefCell,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
};
use taskmanager_core::{
    platform::benchmark::{DownloadJob, Transfer},
    AppState, Page,
};

type Fixture = (mpsc::Sender<Result<Transfer, String>>, Arc<AtomicBool>);
thread_local! { static ACTIVE: RefCell<Option<Fixture>> = const {RefCell::new(None)}; }
fn start(url: &str) -> Result<DownloadJob, String> {
    assert_eq!(url, "https://test.invalid/speed?version=123");
    let (tx, samples) = mpsc::channel();
    let cancel = Arc::new(AtomicBool::new(false));
    ACTIVE.set(Some((tx, cancel.clone())));
    Ok(DownloadJob {
        host: "test.invalid".into(),
        cancel,
        samples,
    })
}
fn page() -> Harness {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let s = AppState::new();
    s.set_download_job(start);
    s.set_disk_job(|_| panic!("unexpected disk test"));
    s.set_gpu_job(|| panic!("unexpected GPU test"));
    s.set_page(Page::Benchmarks);
    let mut h = Harness::with_state(s);
    h.size = Size::new(1100., 700.);
    h.frame();
    h.click("bench-mode-6");
    h
}
fn enter(h: &mut Harness) {
    h.click("bench-url");
    h.app
        .on_text_input("https://test.invalid/speed?version=123");
    h.frame();
    assert!(ACTIVE.take().is_none());
    h.click("bench-start");
    assert_eq!(h.label_text("bench-status"), "Connecting");
}
#[test]
fn download_requires_a_url_and_records_only_the_host_on_completion() {
    let mut h = page();
    let empty = h.label_text("bench-score");
    let button = h.rect("bench-start");
    assert!(button.x + button.width <= 1100.);
    h.click("bench-start");
    assert_eq!(h.label_text("bench-status"), "Failed");
    enter(&mut h);
    let (tx, _) = ACTIVE.take().unwrap();
    let sample = Transfer {
        bytes: 65536,
        goal: 1024 * 1024,
        average_mbps: 2.5,
        peak_mbps: Some(3.5),
        complete: false,
    };
    tx.send(Ok(sample)).unwrap();
    h.frame();
    assert_eq!(h.label_text("bench-status"), "Downloading");
    assert_eq!(h.label_text("bench-host"), "test.invalid");
    assert!(!h.visible("bench-url"));
    assert!(!h.visible("bench-result-0"));
    tx.send(Ok(Transfer {
        complete: true,
        bytes: sample.goal,
        ..sample
    }))
    .unwrap();
    h.frame();
    assert_eq!(h.label_text("bench-status"), "Complete");
    assert_eq!(h.label_text("bench-score"), empty);
    assert_eq!(h.label_text("bench-name-0"), "Internet · test.invalid");
    assert!(h.label_text("bench-result-0").contains("3.50 Mbps"));
    h.click("bench-mode-1");
    h.click("bench-review-0");
    assert_eq!(h.label_text("bench-description"), "test.invalid");
    assert!(!h.visible("bench-url"));
    h.click("bench-start");
    assert!(h.label_text("bench-description").contains("buffer copy"));
    assert!(ACTIVE.take().is_none());
    h.click("bench-mode-6");
    h.click("bench-start");
    let (tx, _) = ACTIVE.take().unwrap();
    tx.send(Err("Interrupted".into())).unwrap();
    h.frame();
    assert_eq!(h.label_text("bench-status"), "Failed");
    assert!(!h.visible("bench-result-1"));
}

#[test]
fn stop_and_navigation_cancel_without_recording_a_result() {
    let mut h = page();
    enter(&mut h);
    let (_, stop) = ACTIVE.take().unwrap();
    h.click("bench-start");
    assert!(stop.load(Ordering::Acquire));
    assert_eq!(h.label_text("bench-status"), "Stopped");
    assert!(!h.visible("bench-result-0"));
    h.click("bench-start");
    let (_, stop) = ACTIVE.take().unwrap();
    h.state.show_summary();
    h.frame();
    assert!(stop.load(Ordering::Acquire));
}

#[test]
fn score_has_room_for_phase_at_minimum_size_and_does_not_download() {
    let mut h = page();
    h.click("bench-url");
    h.app
        .on_text_input("https://test.invalid/speed?version=123");
    h.frame();
    h.click("bench-all");
    assert!(ACTIVE.take().is_none());
    assert_eq!(h.label_text("bench-phase"), "Test 1 of 3");
    let phase = h.rect("bench-phase");
    assert!(phase.width >= 68., "{phase:?}");
}

#[test]
fn reset_cancels_work_but_keeps_the_address_and_history() {
    let mut h = page();
    enter(&mut h);
    let (tx, _) = ACTIVE.take().unwrap();
    tx.send(Ok(Transfer {
        bytes: 123,
        goal: 123,
        average_mbps: 1.,
        peak_mbps: Some(1.),
        complete: true,
    }))
    .unwrap();
    h.frame();
    let result = h.label_text("bench-result-0");
    h.click("bench-start");
    let (tx, cancel) = ACTIVE.take().unwrap();
    h.click("bench-reset");
    assert!(cancel.load(Ordering::Acquire));
    assert!(tx.send(Err("late failure".into())).is_err());
    assert_eq!(h.label_text("bench-status"), "Ready");
    assert_eq!(h.label_text("bench-rate"), "—");
    assert_eq!(h.label_text("bench-result-0"), result);
    h.click("bench-start");
    assert!(ACTIVE.take().is_some());
    h.state.show_summary();
    h.frame();
    assert!(!h.visible("bench-reset"));
}

#[test]
fn changing_appearance_keeps_the_worker_but_leaving_for_settings_cancels_it() {
    let mut h = page();
    h.state.set_theme(taskmanager_core::ThemeChoice::Light);
    h.frame();
    enter(&mut h);
    let (tx, cancel) = ACTIVE.take().unwrap();
    h.state
        .set_download_job(|_| panic!("appearance must not relaunch work"));
    h.state.set_theme(taskmanager_core::ThemeChoice::Dark);
    h.frame();
    assert!(!cancel.load(Ordering::Acquire));
    assert_eq!(h.label_text("bench-host"), "test.invalid");
    tx.send(Ok(Transfer {
        bytes: 123,
        goal: 246,
        average_mbps: 1.,
        peak_mbps: Some(1.),
        complete: false,
    }))
    .unwrap();
    h.frame();
    assert_ne!(h.label_text("bench-rate"), "—");
    h.state.set_page(Page::Settings);
    h.frame();
    assert!(cancel.load(Ordering::Acquire));
    h.state.set_page(Page::Benchmarks);
    h.frame();
    h.click("bench-mode-6");
    h.click("bench-start");
    assert!(h.visible("bench-url") && !h.visible("bench-result-0"));
}

#[test]
fn dropping_window_or_switching_pages_between_frames_ends_benchmark_visit() {
    for close in [true, false] {
        let mut h = page();
        enter(&mut h);
        let (_, cancel) = ACTIVE.take().unwrap();
        let state = h.state.clone();
        if close {
            drop(h);
        } else {
            state.show_summary();
            state.set_page(Page::Benchmarks);
            h.frame();
            assert!(!h.visible("bench-host"));
        }
        assert!(cancel.load(Ordering::Acquire));
        assert_eq!(state.page(), Page::Benchmarks);
    }
}
