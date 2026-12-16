//! Disk event rates follow the same clock as the byte and operation graphs.
use super::*;
use agg_gui::{Key, Modifiers};
use taskmanager_core::{
    telemetry::{DiskInfo, DiskSample, NetSample, PacketSample},
    MachineInfo,
    Reading::*,
    SeriesId, Snapshot,
};

fn next(h: &mut Harness, steps: usize) {
    h.click("preview-disk-metric");
    for _ in 0..steps {
        h.app.on_key_down(Key::ArrowDown, Modifiers::default());
    }
    h.app.on_key_down(Key::Enter, Modifiers::default());
    h.frame();
}

#[test]
fn disk_events_require_adjacent_counters_and_rebuild_after_seeking() {
    let _time = clock::scoped_virtual(None);
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    let id = "disk:0";
    state.start_native(
        MachineInfo {
            disks: vec![DiskInfo {
                id: id.into(),
                name: "SSD".into(),
                ..Default::default()
            }],
            ..Default::default()
        }
        .into(),
    );
    state.set_page(Page::Settings);
    state.edit_settings(|p| p.motion = Motion::Off);
    let sample = |generation, ms, n: Option<u64>| {
        clock::advance(Duration::from_millis(ms));
        let mut s = Snapshot::new(clock::now());
        s.generation = generation;
        s.disks.push(DiskSample {
            id: id.into(),
            errors: n.map(|k| [Value((1 << 56) + k), Unavailable]),
            retries: n.map(|k| [Value(0), Value(k * 2)]),
            iops: Some([Value(0.); 2]),
            ..Default::default()
        });
        // A provider can reuse an identifier across device classes.
        s.networks.push(NetSample {
            id: id.into(),
            packets: Some(PacketSample {
                errors: [Value(generation); 2],
                ..Default::default()
            }),
            ..Default::default()
        });
        state.ingest(s.into());
    };
    sample(1, 500, Some(1));
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(1100., 700.);
    h.frame();
    h.click("jump-graphs");
    h.click("preview-disk");
    assert!(!h.visible("preview-disk-metric"));
    h.click("status-record");
    sample(2, 500, Some(4));
    h.frame();
    next(&mut h, 1);
    assert_eq!(
        h.label_text("settings-disk-read-errors"),
        "Read errors/s  6.0"
    );
    assert!(h
        .label_text("settings-disk-write-errors")
        .ends_with("Unavailable"));
    next(&mut h, 1);
    assert_eq!(
        h.label_text("settings-disk-write-retries"),
        "Write retries/s  12.0"
    );
    sample(3, 2000, Some(5));
    h.frame();
    assert_eq!(
        h.label_text("settings-disk-write-retries"),
        "Write retries/s  1.0"
    );
    h.click("status-stop");
    assert_eq!(
        h.label_text("settings-disk-write-retries"),
        "Write retries/s  1.0"
    );
    h.click("status-play");
    assert!(!h.visible("preview-disk-metric"));
    clock::advance(Duration::from_millis(500));
    state.tick_recorder();
    state.show_performance(SeriesId::DiskRead(id.into()));
    h.frame();
    assert!(!h.visible("transfer-drops") && !h.visible("transfer-sizes"));
    h.click("transfer-disk-errors");
    assert_eq!(h.label_text("stat-Read errors/s"), "6.0");
    assert_eq!(h.label_text("stat-Write errors/s"), "Unavailable");
    h.click("transfer-retries");
    assert_eq!(h.label_text("stat-Read retries/s"), "0.0");
    assert_eq!(h.label_text("stat-Write retries/s"), "12.0");
}

#[test]
fn disk_events_keep_the_cursor_aligned_and_fit_narrow_views() {
    let _time = clock::scoped_virtual(None);
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.start_interactive_demo();
    state.set_page(Page::Settings);
    let mut h = Harness::with_state(state.clone());
    let settle = |h: &mut Harness| {
        clock::advance(Duration::from_millis(500));
        h.frame();
    };
    h.size = Size::new(1100., 700.);
    h.frame();
    h.click("jump-graphs");
    settle(&mut h);
    h.click("preview-disk");
    settle(&mut h);
    next(&mut h, 5);
    assert!(h.visible("settings-byte-plot"));
    settle(&mut h);
    assert_linked(
        &mut h,
        [
            "settings-disk-read-retries-plot",
            "settings-disk-write-retries-plot",
        ],
    );
    let compact = |h: &mut Harness, page: &str| {
        state.edit_settings(|s| s.language = taskmanager_core::language::Language::Spanish);
        h.size = Size::new(800., 600.);
        settle(h);
        if let Some(prefix) = std::env::var_os("TASKMANAGER_DISK_EVENTS") {
            let mut fb = agg_gui::Framebuffer::new(800, 600);
            h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
            std::fs::write(
                format!("{}-{page}.png", prefix.to_string_lossy()),
                agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 800, 600).unwrap(),
            )
            .unwrap();
        }
    };
    compact(&mut h, "settings");
    for id in ["settings-disk-read-retries", "settings-disk-write-retries"] {
        assert_eq!(h.property(id, "ellipsis_active"), "false");
    }
    state.show_performance(SeriesId::DiskRead("disk0".into()));
    h.size = Size::new(1100., 700.);
    h.frame();
    settle(&mut h);
    let top = h.rect("disk-throughput-plot");
    let plot = h.rect("disk-iops-plot");
    h.click("transfer-disk-errors");
    clock::advance(Duration::from_millis(65));
    h.frame();
    let marker = h.rect("transfer-view-marker");
    h.click("transfer-retries");
    assert_eq!(marker, h.rect("transfer-view-marker"));
    settle(&mut h);
    assert_eq!(top, h.rect("disk-throughput-plot"));
    assert_eq!(plot, h.rect("disk-retries-plot"));
    assert_linked(&mut h, ["disk-throughput-plot", "disk-retries-plot"]);
    compact(&mut h, "performance");
    let subtitle = h.rect("performance-subtitle");
    assert!(!h.visible("storage-details"));
    let first = h.rect("transfer-rates");
    let tab = h.rect("transfer-retries");
    assert_eq!(first.y, tab.y);
    assert!(
        subtitle.y >= tab.y + tab.height,
        "tabs must wrap below the disk name: {subtitle:?} {tab:?}"
    );
    assert_eq!(
        h.property("performance-subtitle", "ellipsis_active"),
        "false"
    );
    assert!(tab.x + tab.width <= 780., "{tab:?}");
    assert!(h.rect("disk-retries-plot").y > 30.);
}

#[test]
fn retry_only_disk_does_not_require_iops_or_offer_unmeasured_tabs() {
    let _time = clock::scoped_virtual(None);
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.start_native(
        MachineInfo {
            disks: vec![DiskInfo {
                id: "d".into(),
                name: "SSD".into(),
                ..Default::default()
            }],
            ..Default::default()
        }
        .into(),
    );
    state.edit_settings(|p| p.motion = Motion::Off);
    state.show_performance(SeriesId::DiskRead("d".into()));
    let sample = |generation, read| {
        clock::advance(Duration::from_secs(1));
        let mut s = Snapshot::new(clock::now());
        s.generation = generation;
        s.disks.push(DiskSample {
            id: "d".into(),
            retries: Some([read, Unavailable]),
            ..Default::default()
        });
        state.ingest(s.into());
    };
    sample(1, Value(1));
    sample(2, Value(4));
    let mut h = Harness::with_state(state.clone());
    h.frame();
    assert!(h.visible("disk-retries-plot"));
    assert!(!h.visible("transfer-rates"));
    assert_eq!(h.label_text("stat-Read retries/s"), "3.0");
    for (i, n) in [(3, Value(1)), (4, Unavailable), (5, Value(5))] {
        sample(i, n);
        h.frame();
        assert_eq!(h.label_text("stat-Read retries/s"), "Unavailable");
    }
    sample(6, Value(5));
    h.frame();
    assert_eq!(h.label_text("stat-Read retries/s"), "0.0");
}

#[test]
fn queue_only_drive_distinguishes_idle_light_traffic_and_missing_samples() {
    let _time = clock::scoped_virtual(None);
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.start_native(
        MachineInfo {
            disks: vec![DiskInfo {
                id: "drive:1".into(),
                name: "SSD".into(),
                ..Default::default()
            }],
            ..Default::default()
        }
        .into(),
    );
    state.set_page(Page::Settings);
    state.edit_settings(|s| s.motion = Motion::Off);
    let mut h = Harness::with_state(state.clone());
    for (generation, value, expected) in [
        (1, Some(0.), "0.00"),
        (2, Some(0.001), "<0.01"),
        (3, None, "Unavailable"),
    ] {
        clock::advance(Duration::from_secs(1));
        let mut s = Snapshot::new(clock::now());
        s.generation = generation;
        s.disks.push(DiskSample {
            id: "drive:1".into(),
            read_bps: Value(0.),
            avg_queue: value,
            ..Default::default()
        });
        state.ingest(s.into());
        h.frame();
        if generation == 1 {
            h.click("jump-graphs");
            h.click("preview-disk");
            next(&mut h, 1);
        }
        assert_eq!(
            h.label_text("settings-disk-queue"),
            format!("Avg queue  {expected}")
        );
        assert!(!h.visible("settings-disk-read-latency-plot"));
    }
}
