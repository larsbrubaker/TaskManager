//! New sidebar workflows through the production tree at minimum window size.
mod common;
use agg_gui::{clock, ui_thread, Size};
use common::Harness;
use std::time::Duration;
use taskmanager_core::{AppState, Page};
fn open(page: Page) -> Harness {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.start_demo();
    state.set_page(page);
    let mut h = Harness::with_state(state);
    h.size = Size::new(1100., 700.);
    h.frame();
    h
}
#[test]
fn report_filters_and_scan() {
    let _time = clock::scoped_virtual(None);
    let mut h = open(Page::StartupApps);
    for page in [
        Page::StartupApps,
        Page::Connections,
        Page::Drivers,
        Page::InstalledApps,
        Page::Services,
        Page::DiskSpace,
    ] {
        h.state.set_page(page);
        h.frame();
        assert!(!h.label_text("inventory-count").starts_with('0'));
        h.click("inventory-refresh");
        assert!(h.label_text("inventory-note").contains("Simulated"));
    }
    h.click("Scan Downloads");
    assert_eq!(h.label_text("inventory-count"), "4 of 4 shown");
    h.click("file-tile-0");
    h.click("inventory-search");
    h.app.on_text_input("Studio");
    h.frame();
    assert_eq!(h.label_text("inventory-count"), "1 of 4 shown");
}
#[test]
fn recorder_survives_navigation_and_replay_is_frozen() {
    let _time = clock::scoped_virtual(None);
    let mut h = open(Page::Recorder);
    h.click("flight-record");
    assert_eq!(h.label_text("flight-mode"), "RECORDING");
    h.state.set_page(Page::PowerFreq);
    h.frame();
    h.click("reset-ranges");
    for _ in 0..4 {
        clock::advance(Duration::from_secs(1));
        h.state.tick_demo();
    }
    h.state.set_page(Page::Recorder);
    h.frame();
    h.click("flight-record");
    assert!(h.label_text("flight-count").starts_with("5 samples"));
    assert_eq!(h.label_text("flight-mode"), "REPLAY");
    let v = h.label_text("flight-value-0");
    h.mark("flight-value-0");
    clock::advance(Duration::from_secs(1));
    h.state.tick_demo();
    h.frame();
    assert_eq!(h.label_text("flight-value-0"), v);
    assert!(h.is_marked("flight-value-0"));
    assert!(h.visible("flight-scrub"));
    h.click("flight-play");
    assert_eq!(h.property("flight-play", "label"), "Pause");
    for _ in 0..4 {
        clock::advance(Duration::from_secs(1));
        h.state.tick_demo();
        h.frame();
    }
    assert_eq!(h.property("flight-play", "label"), "Play");
    assert_eq!(h.label_text("flight-value-0"), v);
    h.click("flight-replay");
    assert_eq!(h.label_text("flight-mode"), "LIVE");
}
#[test]
fn benchmark_runs_and_stops() {
    let _time = clock::scoped_virtual(None);
    let mut h = open(Page::Benchmarks);
    h.click("bench-start");
    assert_eq!(h.label_text("bench-status"), "Measuring");
    h.click("bench-start");
    assert_eq!(h.label_text("bench-status"), "Stopped");
    h.click("bench-mode-1");
    h.click("bench-start");
    for _ in 0..64 {
        clock::advance(Duration::from_millis(20));
        h.frame();
    }
    assert_eq!(h.label_text("bench-status"), "Complete");
    assert!(h.label_text("bench-rate").contains("GB/s"));
    h.click("bench-clear");
}

#[test]
fn replay_drives_telemetry_and_keeps_live_sampling_in_the_background() {
    let _time = clock::scoped_virtual(None);
    let mut h = open(Page::Recorder);
    h.click("flight-record");
    clock::advance(Duration::from_secs(1));
    h.state.tick_demo();
    h.frame();
    h.click("flight-record");
    let saved = h.state.telemetry().unwrap().generation();
    clock::advance(Duration::from_secs(1));
    h.state.tick_demo();
    h.state.set_page(Page::Summary);
    h.frame();
    assert_eq!(h.state.telemetry().unwrap().generation(), saved);
    h.click("status-live");
    assert_eq!(h.state.telemetry().unwrap().generation(), saved + 1);
}

#[test]
fn opened_trace_replays_irregular_intervals_and_never_exposes_live_actions() {
    use taskmanager_core::state::recorder::{FileResult, IndexedTrace, Trace};
    let _time = clock::scoped_virtual(None);
    let mut h = open(Page::Summary);
    h.state.set_trace_files(|save| {
        let (send, recv) = std::sync::mpsc::channel();
        if let Some(saved) = save {
            assert_eq!(saved.samples.len(), 3);
            send.send(Ok(FileResult::Saved)).unwrap();
        } else {
            let source = AppState::new();
            source.start_demo();
            let data = source.telemetry().unwrap();
            let samples = [0, 250, 1530]
                .into_iter()
                .enumerate()
                .map(|(i, ms)| {
                    let mut sample = data.latest().unwrap().as_ref().clone();
                    sample.generation = 100 + i as u64;
                    sample.taken_at += Duration::from_millis(ms);
                    std::sync::Arc::new(sample)
                })
                .collect();
            send.send(Ok(FileResult::Opened(Box::new(
                IndexedTrace::new(Trace {
                    reports: Vec::new(),
                    machine: data.machine().clone(),
                    samples,
                })
                .unwrap(),
            ))))
            .unwrap();
        }
        Ok(recv)
    });
    h.click("status-recorder");
    h.click("flight-open");
    h.state.tick_recorder();
    h.frame();
    assert_eq!(h.label_text("status-time"), "00:00:01.53");
    h.click("flight-save");
    h.state.tick_recorder();
    h.frame();
    assert_eq!(h.label_text("flight-notice"), "Recording saved");
    h.click("status-play");
    for (ms, generation) in [(249, 100), (1, 101), (1279, 101), (1, 102)] {
        clock::advance(Duration::from_millis(ms));
        h.state.tick_recorder();
        h.frame();
        assert_eq!(h.state.telemetry().unwrap().generation(), generation);
    }
    for page in Page::ALL {
        h.state.set_page(page);
        h.frame();
        assert!(h.visible("status-live"), "{}", page.id());
        assert!(!h.visible("inventory-refresh"));
    }
    let key = h
        .state
        .telemetry()
        .unwrap()
        .latest()
        .unwrap()
        .processes
        .value()
        .unwrap()
        .rows()
        .iter()
        .find(|p| p.key.pid.0 > 1 && !p.is_exited())
        .unwrap()
        .key;
    h.state.show_process(key);
    h.frame();
    assert!(!h.visible("process-end"));
    assert!(h.visible("status-scrub"));
    h.click("status-scrub");
    assert_eq!(h.state.telemetry().unwrap().generation(), 101);
    for name in ["status-scrub", "status-time", "status-live", "status-play"] {
        let rect = h.rect(name);
        let center = rect.y + rect.height * 0.5;
        assert!((center - 18.).abs() < 2., "{name} center {center}");
    }
    assert!(!h.visible("process-force"));
    h.click("status-live");
    assert!(!h.state.replaying());
}

#[test]
fn status_records_without_leaving_summary_and_preserves_existing_tape() {
    let _time = clock::scoped_virtual(None);
    let mut h = open(Page::Summary);
    h.click("status-record");
    clock::advance(Duration::from_secs(1));
    h.state.tick_demo();
    h.frame();
    assert_eq!(h.label_text("status-time"), "00:00:01.00");
    h.click("status-stop");
    assert!(h.state.replaying());
    assert_eq!(h.state.page(), Page::Summary);
    h.click("status-live");
    assert!(!h.visible("status-record"));
    h.click("status-recorder");
    assert_eq!(h.label_text("flight-count"), "2 samples");
    assert!(h.label_text("flight-machine").contains("logical CPUs"));
    h.click("flight-replay");
    h.click("flight-record");
    assert!(!h.state.replaying());
    assert_eq!(h.label_text("flight-mode"), "RECORDING");
}

#[test]
fn replay_inventories_appear_only_after_their_recorded_sample() {
    let _time = clock::scoped_virtual(None);
    let mut h = open(Page::Summary);
    h.click("status-record");
    clock::advance(Duration::from_secs(1));
    h.state.tick_demo();
    h.state.set_page(Page::DiskSpace);
    h.frame();
    h.click("Scan Downloads");
    h.click("status-stop");
    assert!(!h.visible("inventory-refresh"));
    assert!(!h.visible("Scan Downloads"));
    h.click("Recorded scan");
    assert_eq!(h.label_text("inventory-count"), "4 of 4 shown");
    h.click("status-play");
    assert!(h.label_text("inventory-note").contains("No report"));
    clock::advance(Duration::from_secs(1));
    h.state.tick_demo();
    h.frame();
    assert_eq!(h.label_text("inventory-count"), "4 of 4 shown");
}

#[test]
fn disk_view_switch_animates_and_preserves_selection() {
    use agg_gui::{Key, Modifiers};
    let _time = clock::scoped_virtual(None);
    let mut h = open(Page::DiskSpace);
    assert_eq!(h.label_text("inventory-count"), "100 of 100 shown");
    h.click("file-tile-0");
    assert!(h.label_text("disk-path").contains("Studio 01.mov"));
    let start = h.rect("file-tile-0");
    h.click("disk-view");
    h.app.on_key_down(Key::ArrowDown, Modifiers::default());
    h.app.on_key_down(Key::Enter, Modifiers::default());
    h.frame();
    clock::advance(Duration::from_millis(95));
    h.frame();
    let middle = h.rect("file-tile-0");
    clock::advance(Duration::from_millis(305));
    h.frame();
    let end = h.rect("file-tile-0");
    assert_ne!(start, middle);
    assert_ne!(middle, end);
    assert!((start.x - end.x).abs() > (middle.x - end.x).abs());
    assert!(h.label_text("disk-path").contains("Studio 01.mov"));
    h.click("disk-expand");
    h.click("file-tile-1");
    assert!(h.label_text("disk-path").contains("Release 01.zip"));
}

#[test]
fn disk_history_survives_navigation_and_can_be_cleared() {
    let _time = clock::scoped_virtual(None);
    let mut h = open(Page::DiskSpace);
    h.click("Scan Downloads");
    h.state.set_page(Page::Processes);
    h.frame();
    h.state.set_page(Page::DiskSpace);
    h.frame();
    assert!(h.label_text("disk-path").contains("Downloads"));
    h.click("disk-history-1");
    assert_eq!(h.label_text("inventory-count"), "100 of 100 shown");
    h.click("disk-clear");
    assert!(!h.visible("disk-history-0"));
    h.click("disk-start");
    assert!(h.visible("disk-history-0"));
}

#[test]
fn disk_scan_progress_stop_and_worker_error_keep_previous_result() {
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::Sender,
        Arc, Mutex,
    };
    use taskmanager_core::{
        platform::{
            disk::{Event, Job, Target},
            inventory::{Reply, Report, Request},
        },
        ActionError, PlatformServices, ProcessKey,
    };
    #[derive(Default)]
    struct Scanner(Mutex<Option<(Sender<Event>, Arc<AtomicBool>)>>);
    impl PlatformServices for Scanner {
        fn is_demo(&self) -> bool {
            false
        }
        fn request_inventory(&self, _: Request, reply: Reply) {
            reply
                .send(Ok(Report {
                    rows: vec![["Volume".into(), "1".into(), "2".into(), "/".into()]],
                    ..Default::default()
                }))
                .unwrap();
        }
        fn start_scan(&self, _: Target) -> Result<Job, String> {
            let (job, tx, stop) = Job::channel();
            *self.0.lock().unwrap() = Some((tx, stop));
            Ok(job)
        }
        fn end_process(&self, _: ProcessKey, _: bool) -> Result<(), ActionError> {
            Err(ActionError::Unsupported)
        }
        fn open_url(&self, _: &str) -> Result<(), ActionError> {
            Err(ActionError::Unsupported)
        }
    }
    let _time = clock::scoped_virtual(None);
    let mut h = open(Page::DiskSpace);
    let scanner = Arc::new(Scanner::default());
    h.state.set_page(Page::Summary);
    h.frame();
    h.state.set_services(scanner.clone());
    h.state.set_page(Page::DiskSpace);
    h.frame();
    h.click("disk-folder");
    let (tx, cancel) = scanner.0.lock().unwrap().take().unwrap();
    tx.send(Event::Progress {
        root: "Test".into(),
        files: 320,
        bytes: 1024,
        errors: 1,
    })
    .unwrap();
    h.frame();
    assert!(h.label_text("inventory-note").contains("320 files"));
    assert!(h.visible("disk-progress"));
    for theme in [
        taskmanager_core::ThemeChoice::Dark,
        taskmanager_core::ThemeChoice::Light,
    ] {
        h.state.set_theme(theme);
        h.frame();
        assert!(
            !cancel.load(Ordering::Relaxed),
            "theme change cancelled scan"
        );
        assert!(scanner.0.lock().unwrap().is_none());
        assert!(h.label_text("inventory-note").contains("320 files"));
    }
    use taskmanager_core::language::Language;
    for (language, expected) in [
        (Language::Spanish, "320 archivos"),
        (Language::English, "320 files"),
    ] {
        h.state.edit_settings(|p| p.language = language);
        h.frame();
        assert!(h.label_text("inventory-note").contains(expected));
        assert!(!cancel.load(Ordering::Relaxed));
    }
    h.click("disk-stop");
    assert!(cancel.load(Ordering::Relaxed));
    assert!(tx.send(Event::Cancelled).is_err());
    h.click("disk-start");
    let (tx, _) = scanner.0.lock().unwrap().take().unwrap();
    tx.send(Event::Failed("Folder unavailable".into())).unwrap();
    h.frame();
    assert!(h
        .label_text("inventory-note")
        .contains("Folder unavailable"));
    assert_eq!(h.label_text("inventory-count"), "100 of 100 shown");
    h.click("disk-start");
    let (tx, cancel) = scanner.0.lock().unwrap().take().unwrap();
    h.state.set_page(Page::Settings);
    h.frame();
    assert!(cancel.load(Ordering::Relaxed));
    assert!(tx.send(Event::Cancelled).is_err());
}

#[test]
fn disk_groups_use_full_scan_totals_and_track_selection() {
    use agg_gui::{Key, Modifiers};
    let _time = clock::scoped_virtual(None);
    let mut h = open(Page::DiskSpace);
    for expected in ["6 groups", "5 groups"] {
        h.click("disk-group");
        h.app.on_key_down(Key::ArrowDown, Modifiers::default());
        h.app.on_key_down(Key::Enter, Modifiers::default());
        h.frame();
        assert_eq!(h.label_text("inventory-count"), expected);
        h.click("file-tile-0");
        assert!(h.label_text("disk-path").contains("Media"));
    }
    h.click("Scan Downloads");
    assert_eq!(h.label_text("inventory-count"), "1 group");
    h.click("file-tile-100");
    assert!(h.label_text("disk-path").contains("Files at root"));
}

#[test]
fn disk_map_respects_reduced_motion() {
    use agg_gui::{Key, Modifiers};
    let _time = clock::scoped_virtual(None);
    let mut h = open(Page::DiskSpace);
    h.state
        .edit_settings(|p| p.motion = taskmanager_core::settings::Motion::Off);
    h.frame();
    let circle = h.rect("file-tile-0");
    h.click("disk-view");
    h.app.on_key_down(Key::ArrowDown, Modifiers::default());
    h.app.on_key_down(Key::Enter, Modifiers::default());
    h.frame();
    let tile = h.rect("file-tile-0");
    assert_ne!(circle, tile);
    clock::advance(Duration::from_secs(1));
    h.frame();
    assert_eq!(tile, h.rect("file-tile-0"));
}

#[test]
fn power_tree_keeps_collapsed_branches_across_ticks_and_preference_edits() {
    use agg_gui::{widget::find_widget_by_id, widgets::TreeView, Modifiers, MouseButton, Widget};
    fn tree(h: &Harness) -> &TreeView {
        find_widget_by_id(h.app.root(), "sensor-table")
            .expect("sensor tree")
            .children()[0]
            .as_any()
            .and_then(|a| a.downcast_ref::<TreeView>())
            .expect("TreeView")
    }
    let _time = clock::scoped_virtual(None);
    let mut h = open(Page::PowerFreq);
    assert_eq!(h.label_text("power-source"), "AC power");
    assert_eq!(h.label_text("power-thermal"), "Nominal");
    assert!(h.label_text("power-charge").ends_with('%'));
    assert!(h.label_text("power-draw").ends_with(" W"));
    assert_eq!(tree(&h).nodes[1].label, "CPU");
    assert!(tree(&h).is_expanded(1));
    let r = h.rect("sensor-table");
    let x = r.x + 60.;
    let y = h.size.height - (r.y + tree(&h).bounds().height - 42.);
    h.app.on_mouse_move(x, y);
    h.app
        .on_mouse_down(x, y, MouseButton::Left, Modifiers::default());
    h.app
        .on_mouse_up(x, y, MouseButton::Left, Modifiers::default());
    h.frame();
    assert!(!tree(&h).is_expanded(1));
    h.state
        .edit_settings(|p| p.temperature = taskmanager_core::format::TemperatureUnit::Fahrenheit);
    clock::advance(Duration::from_secs(1));
    h.state.tick_demo();
    h.frame();
    assert!(!tree(&h).is_expanded(1));
    h.click("reset-ranges");
    assert!(!tree(&h).is_expanded(1));
}

#[test]
fn power_summary_never_substitutes_charge_for_watts() {
    use taskmanager_core::{telemetry::PowerSource, MachineInfo, Reading, Snapshot};
    let _time = clock::scoped_virtual(None);
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.start_native(std::sync::Arc::new(MachineInfo::default()));
    state.set_page(Page::PowerFreq);
    let mut sample = Snapshot::new(clock::now());
    sample.generation = 1;
    sample.power.source = Reading::Value(PowerSource::Battery);
    sample.power.battery_pct = Reading::Value(0.);
    state.ingest(std::sync::Arc::new(sample.clone()));
    let mut h = Harness::with_state(state.clone());
    assert_eq!(h.label_text("power-charge"), "0.0%");
    assert_eq!(h.label_text("power-source"), "Battery");
    assert!(!h.visible("power-draw"));
    sample.generation = 2;
    sample.power.source = Reading::Value(PowerSource::Ac);
    sample.power.battery_pct = Reading::Unsupported;
    state.ingest(std::sync::Arc::new(sample));
    h.frame();
    assert_eq!(h.label_text("power-source"), "AC power");
    assert!(!h.visible("power-charge"));
}

#[test]
fn only_a_complete_suite_changes_the_score() {
    let _time = clock::scoped_virtual(None);
    let mut h = open(Page::Benchmarks);
    let empty = h.label_text("bench-score");
    h.click("bench-all");
    assert_eq!(h.label_text("bench-phase"), "Test 1 of 3");
    for _ in 0..130 {
        clock::advance(Duration::from_millis(20));
        h.frame();
    }
    assert_eq!(h.label_text("bench-phase"), "Test 3 of 3");
    assert!(h.label_text("bench-description").contains("logistic"));
    assert_eq!(h.label_text("bench-score"), empty);
    for _ in 0..64 {
        clock::advance(Duration::from_millis(20));
        h.frame();
    }
    assert_eq!(h.label_text("bench-status"), "Complete");
    let result = h.label_text("bench-score");
    assert_ne!(result, empty);
    h.click("bench-all");
    h.click("bench-start");
    assert_eq!(h.label_text("bench-status"), "Stopped");
    assert_eq!(h.label_text("bench-score"), result);
    h.state.show_summary();
    h.frame();
    h.state.set_page(Page::Benchmarks);
    h.frame();
    assert_eq!(h.label_text("bench-score"), result);
    h.click("bench-clear");
    assert_eq!(h.label_text("bench-score"), empty);
}

#[test]
fn benchmark_selection_tracks_the_active_test() {
    let _time = clock::scoped_virtual(None);
    let mut h = open(Page::Benchmarks);
    let fills = |h: &mut Harness| {
        let mut fb = agg_gui::Framebuffer::new(1100, 700);
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        ["bench-mode-0", "bench-mode-2"].map(|id| {
            let r = h.rect(id);
            let i = 4 * ((r.y + 5.) as usize * 1100 + (r.x + 8.) as usize);
            fb.pixels()[i..i + 3].to_vec()
        })
    };
    let [integer, float] = fills(&mut h);
    assert_ne!(integer, float);
    h.click("bench-mode-2");
    assert_eq!(fills(&mut h)[1], integer);
}

#[test]
fn desktop_disk_rates_have_labels_and_stay_out_of_the_score() {
    use taskmanager_core::platform::benchmark::{DiskPattern, Progress, STEPS};
    let _time = clock::scoped_virtual(None);
    let mut h = open(Page::Benchmarks);
    assert!(!h.visible("bench-mode-3"));
    h.state.show_summary();
    h.frame();
    h.state.set_disk_job(|pattern| {
        if pattern == DiskPattern::Sequential {
            return Err("Temporary directory is full".into());
        }
        let (tx, rx) = std::sync::mpsc::channel();
        tx.send(Ok(Progress {
            adapter: None,
            completed: STEPS,
            workers: 1,
            first: 72.,
            second: Some(327.),
        }))
        .unwrap();
        Ok(rx)
    });
    h.state.set_page(Page::Benchmarks);
    h.frame();
    let empty = h.label_text("bench-score");
    h.click("bench-mode-3");
    h.click("bench-start");
    assert_eq!(h.label_text("bench-status"), "Failed");
    assert!(h.label_text("bench-description").contains("directory"));
    h.click("bench-mode-4");
    assert!(h.label_text("bench-description").contains("cached"));
    h.click("bench-start");
    assert_eq!(h.label_text("bench-status"), "Complete");
    assert_eq!(h.label_text("bench-score"), empty);
    let rate = h.label_text("bench-rate");
    assert!(
        rate.contains("Read") && rate.contains("327.00 MB/s"),
        "{rate}"
    );
    assert!(h.label_text("bench-result-0").contains("Write   72.00"));
}

#[test]
fn gpu_start_target_stays_fixed_and_stopping_discards_partial_work() {
    use std::{cell::RefCell, sync::mpsc};
    use taskmanager_core::platform::benchmark::{Progress, STEPS};
    thread_local! {
        static WORKER: RefCell<Option<mpsc::Sender<Result<Progress,String>>>> = const { RefCell::new(None) };
    }
    let mut h = open(Page::Benchmarks);
    assert!(!h.visible("bench-mode-5"));
    h.state.set_gpu_job(|| {
        let (tx, rx) = mpsc::channel();
        WORKER.set(Some(tx));
        Ok(rx)
    });
    h.state.show_summary();
    h.frame();
    h.state.set_page(Page::Benchmarks);
    h.frame();
    h.click("bench-mode-5");
    let start = h.rect("bench-start");
    h.click("bench-start");
    assert_eq!(h.label_text("bench-status"), "Preparing");
    assert_eq!(start.width, h.rect("bench-start").width);
    let tx = WORKER.take().unwrap();
    let sample = |completed| Progress {
        adapter: Some("Test GPU".into()),
        completed,
        workers: 0,
        first: 123.,
        second: Some(145.),
    };
    tx.send(Ok(sample(1))).unwrap();
    h.frame();
    assert!(h.label_text("bench-description").contains("Test GPU"));
    h.click("bench-start");
    assert!(tx.send(Ok(sample(STEPS))).is_err());
    assert!(!h.visible("bench-result-0"));
    h.click("bench-start");
    WORKER
        .take()
        .unwrap()
        .send(Err("No hardware compute GPU available".into()))
        .unwrap();
    h.frame();
    assert_eq!(h.label_text("bench-status"), "Failed");
    assert!(!h.visible("bench-result-0"));
    h.click("bench-start");
    WORKER.take().unwrap().send(Ok(sample(STEPS))).unwrap();
    h.frame();
    assert_eq!(h.label_text("bench-status"), "Complete");
    assert!(h.label_text("bench-name-0").contains("Test GPU"));
    assert!(h
        .label_text("bench-result-0")
        .contains("145.00 G iterations/s"));
    assert!(!h.visible("bench-result-1"));
}

#[test]
fn services_search_matches_translated_status() {
    let _time = clock::scoped_virtual(None);
    let mut h = open(Page::Services);
    h.state
        .edit_settings(|s| s.language = taskmanager_core::language::Language::Spanish);
    h.frame();
    h.click("inventory-search");
    h.app.on_text_input("inactivo");
    h.frame();
    assert_eq!(h.label_text("inventory-count"), "2 de 4 visibles");
}

#[test]
fn users_show_login_records_and_keep_search_on_refresh() {
    let _time = clock::scoped_virtual(None);
    let mut h = open(Page::Users);
    assert_eq!(h.label_text("session-count"), "Login sessions · 2");
    assert!(h
        .label_text("session-detail")
        .contains("demo   ·   console"));
    h.click("session-next");
    assert!(h.label_text("session-detail").contains("ttys001"));
    h.click("process-search");
    h.app.on_text_input("demo");
    h.frame();
    h.click("session-refresh");
    assert_eq!(h.label_text("process-count"), "1 group");
    assert!(h.label_text("session-detail").contains("console"));
}

#[test]
fn login_replay_never_falls_back_to_live_sessions() {
    let _time = clock::scoped_virtual(None);
    let mut h = open(Page::Summary);
    h.click("status-record");
    clock::advance(Duration::from_secs(1));
    h.state.tick_demo();
    h.state.set_page(Page::Users);
    h.frame();
    h.click("status-stop");
    assert!(!h.visible("session-refresh"));
    assert!(h.label_text("session-detail").contains("console"));
    h.click("status-play");
    assert!(h.label_text("session-detail").contains("No report"));
    clock::advance(Duration::from_secs(1));
    h.state.tick_demo();
    h.frame();
    assert!(h.label_text("session-detail").contains("console"));
}

#[test]
fn startup_requires_confirmation_and_remembers_the_change() {
    let _time = clock::scoped_virtual(None);
    let mut h = open(Page::StartupApps);
    let select = |h: &mut Harness| {
        let r = h.rect("inventory-search");
        let (x, y) = (r.x + 36., h.size.height - r.y + 158.);
        h.app.on_mouse_move(x, y);
        h.app
            .on_mouse_down(x, y, agg_gui::MouseButton::Left, Default::default());
        h.app
            .on_mouse_up(x, y, agg_gui::MouseButton::Left, Default::default());
        h.frame();
    };
    assert_eq!(h.label_text("startup-enabled"), "2");
    select(&mut h);
    assert!(h.visible("startup-apply"));
    assert!(h.label_text("startup-selection").contains("Audio Helper"));
    assert!(h.rect("startup-selection").width > 400.);
    if let Some(path) = std::env::var_os("TASKMANAGER_STARTUP_PREVIEW") {
        let mut fb = agg_gui::Framebuffer::new(1100, 700);
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        std::fs::write(
            path,
            agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 1100, 700).unwrap(),
        )
        .unwrap();
    }
    h.click("startup-cancel");
    assert_eq!(h.label_text("startup-enabled"), "2");
    h.click("startup-toggle");
    h.click("startup-apply");
    h.frame();
    assert_eq!(h.label_text("startup-enabled"), "1");
    // Capture only the switch track to isolate its motion from the rest of the app.
    let track = |h: &mut Harness, ms| {
        clock::advance(Duration::from_millis(ms));
        h.frame();
        let mut fb = agg_gui::Framebuffer::new(1100, 700);
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        let pixels = fb.pixels_flipped();
        pixels[(260 * 1100 + 273) * 4..(260 * 1100 + 303) * 4].to_vec()
    };
    let start = track(&mut h, 0);
    let middle = track(&mut h, 70);
    let end = track(&mut h, 175);
    assert_ne!(start, middle);
    assert_ne!(middle, end);
    assert_eq!(end, track(&mut h, 50));
    h.click("inventory-refresh");
    assert_eq!(h.label_text("startup-enabled"), "1");
    h.click("inventory-search");
    h.app.on_text_input("disabled");
    h.frame();
    assert_eq!(h.label_text("inventory-count"), "2 of 3 shown");
    select(&mut h);
    h.click("startup-apply");
    h.frame();
    assert_eq!(h.label_text("startup-enabled"), "2");
    assert_eq!(h.label_text("inventory-count"), "1 of 3 shown");

    h.click("status-record");
    h.click("inventory-refresh");
    clock::advance(Duration::from_secs(1));
    h.state.tick_demo();
    h.frame();
    h.click("status-stop");
    select(&mut h);
    assert!(h.visible("startup-selection"));
    assert!(!h.visible("startup-toggle"));
    assert!(!h.visible("startup-apply"));
    assert_eq!(h.label_text("startup-enabled"), "2");
}
