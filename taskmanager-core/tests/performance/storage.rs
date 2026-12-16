//! Physical storage measurements, replay and responsive transfer plots.
use super::*;

#[test]
fn disk_request_sizes_follow_the_selected_sample_and_leave_idle_directions_empty() {
    use taskmanager_core::{
        telemetry::{DiskInfo, DiskSample},
        MachineInfo,
        Reading::*,
        Snapshot,
    };
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_native(
        MachineInfo {
            disks: vec![DiskInfo {
                id: "disk0".into(),
                name: "Storage".into(),
                ..Default::default()
            }],
            ..Default::default()
        }
        .into(),
    );
    state.show_performance(SeriesId::DiskRead("disk0".into()));
    let sample = |generation, iops| {
        clock::advance(Duration::from_secs(1));
        let mut s = Snapshot::new(clock::now());
        s.generation = generation;
        s.disks.push(DiskSample {
            id: "disk0".into(),
            read_bps: Value(6144.),
            write_bps: Value(0.),
            iops,
            avg_queue: (generation == 2).then_some(1.25),
            latency_ms: iops.map(|_| {
                if generation == 2 {
                    [Value(0.25), Unavailable]
                } else {
                    [Unavailable, Value(1.5)]
                }
            }),
            operations: iops.map(|_| [Value(generation * 5000), Unavailable]),
            errors: iops.map(|_| [Value(generation), Unavailable]),
            retries: iops.map(|_| [Value(0), Value(12345)]),
            ..Default::default()
        });
        state.ingest(s.into());
    };
    let mut h = Harness::with_state(state.clone());
    sample(1, None);
    h.frame();
    assert!(!h.visible("stat-Block size"));
    assert!(!h.visible("stat-Avg read size"));
    assert!(!h.visible("transfer-sizes"));
    assert!(!h.visible("stat-Read requests"));
    assert!(!h.visible("stat-Read errors"));
    assert!(!h.visible("disk-read-latency-plot"));
    assert!(!h.visible("disk-queue-plot"));
    sample(2, Some([Value(1.5), Value(0.)]));
    h.frame();
    assert_eq!(h.label_text("stat-Avg read size"), "4.0 KB");
    assert_eq!(h.label_text("stat-Avg write size"), "Unavailable");
    assert_eq!(h.label_text("stat-Read errors"), "2");
    assert_eq!(h.label_text("disk-queue"), "1.25");
    assert_eq!(h.label_text("disk-read-latency"), "0.25 ms");
    assert_eq!(h.label_text("disk-write-latency"), "Unavailable");
    assert_eq!(h.label_text("stat-Write errors"), "Unavailable");
    assert_eq!(h.label_text("stat-Read requests"), "10 000");
    assert_eq!(h.label_text("stat-Write requests"), "Unavailable");
    assert!(h
        .tooltip("stat-Read requests")
        .unwrap()
        .contains("counters reset"));
    assert_eq!(h.label_text("stat-Read retries"), "0");
    assert_eq!(h.label_text("stat-Write retries"), "12 345");
    h.click("transfer-sizes");
    assert_eq!(h.label_text("transfer-size-first"), "4.0 KB");
    assert_eq!(h.label_text("transfer-size-second"), "Unavailable");
    h.click("status-record");
    sample(3, Some([Unavailable, Value(2.)]));
    h.frame();
    assert_eq!(h.label_text("stat-Avg read size"), "Unavailable");
    assert_eq!(h.label_text("stat-Avg write size"), "0 B");
    assert_eq!(h.label_text("transfer-size-first"), "Unavailable");
    assert_eq!(h.label_text("transfer-size-second"), "0 B");
    h.click("status-stop");
    h.click("status-play");
    assert_eq!(h.label_text("disk-queue"), "1.25");
    assert_eq!(h.label_text("disk-read-latency"), "0.25 ms");
    assert_eq!(h.label_text("disk-write-latency"), "Unavailable");
    assert_eq!(h.label_text("stat-Read requests"), "10 000");
    assert_eq!(h.label_text("stat-Read errors"), "2");
    assert_eq!(h.label_text("stat-Avg read size"), "4.0 KB");
    clock::advance(Duration::from_secs(1));
    state.tick_recorder();
    h.frame();
    assert_eq!(h.label_text("stat-Read requests"), "15 000");
    assert_eq!(h.label_text("disk-queue"), "Unavailable");
    assert_eq!(h.label_text("disk-read-latency"), "Unavailable");
    assert_eq!(h.label_text("disk-write-latency"), "1.50 ms");
    assert_eq!(h.label_text("stat-Read errors"), "3");
    assert_eq!(h.label_text("stat-Avg read size"), "Unavailable");
}

#[test]
fn long_disk_request_counts_have_room_at_compact_and_desktop_widths() {
    use taskmanager_core::{
        telemetry::{DiskInfo, DiskKind, DiskSample},
        MachineInfo,
        Reading::Value,
        Snapshot,
    };
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    let mut machine = MachineInfo::default();
    machine.disks.push(DiskInfo {
        id: "disk0".into(),
        name: "SSD".into(),
        kind: DiskKind::Ssd,
        is_system: true,
        ..Default::default()
    });
    state.start_native(machine.into());
    state.show_performance(SeriesId::DiskRead("disk0".into()));
    let mut s = Snapshot::new(clock::now());
    s.generation = 1;
    s.disks.push(DiskSample {
        id: "disk0".into(),
        iops: Some([Value(1.); 2]),
        operations: Some([Value(123_456_789_012_345); 2]),
        errors: Some([Value(0); 2]),
        retries: Some([Value(0); 2]),
        ..Default::default()
    });
    state.ingest(s.into());
    let mut h = Harness::with_state(state);
    for width in [1100., 800., 1100.] {
        h.size = Size::new(width, 1100.);
        h.frame();
        for key in ["stat-Read requests", "stat-Write requests"] {
            assert_eq!(
                h.property(key, "ellipsis_active"),
                "false",
                "{key} at {width}"
            );
        }
        if width == 1100. {
            assert_eq!(
                h.rect("stat-Read requests").y,
                h.rect("stat-Write requests").y
            );
            assert_eq!(h.rect("stat-Read errors").y, h.rect("stat-Write retries").y);
        }
    }
}

#[test]
fn transfer_graphs_grow_together_and_restore_their_original_size_without_a_tick() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_interactive_demo();
    state.edit_settings(|s| s.motion = taskmanager_core::settings::Motion::Off);
    let mut h = Harness::with_state(state.clone());
    for (device, plots) in [
        (
            SeriesId::DiskRead("disk0".into()),
            &[
                "disk-throughput-plot",
                "disk-iops-plot",
                "disk-activity-plot",
                "disk-response-plot",
                "disk-in-flight-plot",
                "disk-read-latency-plot",
                "disk-write-latency-plot",
                "disk-queue-plot",
            ][..],
        ),
        (
            SeriesId::NetRx("en0".into()),
            &["network-throughput-plot", "network-packets-plot"][..],
        ),
    ] {
        state.show_performance(device);
        h.size = Size::new(1100., 700.);
        h.frame();
        let initial: Vec<_> = plots.iter().map(|name| h.rect(name)).collect();
        h.size.height = 1100.;
        h.frame();
        for (name, old) in plots.iter().zip(&initial) {
            let new = h.rect(name);
            assert!(new.height > old.height + 50., "{name} {old:?} to {new:?}");
            assert!(new.y > 40.);
        }
        h.size.height = 700.;
        h.frame();
        for (name, old) in plots.iter().zip(initial) {
            assert_eq!(h.rect(name), old);
        }
    }
}

#[test]
fn packet_plot_preserves_gaps_and_cumulative_errors_in_replay() {
    use taskmanager_core::{
        telemetry::{NetInfo, NetSample, PacketSample},
        MachineInfo,
        Reading::*,
        Snapshot,
    };
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_native(
        MachineInfo {
            networks: vec![NetInfo {
                id: "n".into(),
                name: "Network".into(),
                ..Default::default()
            }],
            ..Default::default()
        }
        .into(),
    );
    state.show_performance(SeriesId::NetRx("n".into()));
    let sample = |generation, packets| {
        clock::advance(Duration::from_secs(1));
        let mut s = Snapshot::new(clock::now());
        s.generation = generation;
        s.networks.push(NetSample {
            id: "n".into(),
            rx_bps: Value(1500.),
            tx_bps: Value(0.),
            packets,
            ..Default::default()
        });
        state.ingest(s.into());
    };
    sample(1, None);
    let mut h = Harness::with_state(state.clone());
    assert!(h.visible("network-throughput-plot"));
    assert!(!h.visible("network-packets-plot"));
    assert!(!h.visible("transfer-sizes"));
    assert!(!h.visible("stat-Receive errors"));
    assert!(!h.visible("stat-Avg packet in"));
    assert!(!h.visible("stat-MTU"));
    sample(
        2,
        Some(PacketSample {
            per_second: [Value(1.5), Value(0.)],
            totals: [Value(123456), Value(234)],
            errors: [Value(0), Unavailable],
            multicast: None,
            drops: [Value(12345), Value(0)],
        }),
    );
    h.frame();
    assert_eq!(h.label_text("stat-Avg packet in"), "1 000 B");
    assert_eq!(h.label_text("stat-Avg packet out"), "Unavailable");
    assert_eq!(h.label_text("stat-Packets in/s"), "1.5");
    assert_eq!(h.label_text("stat-Packets out/s"), "0.0");
    assert_eq!(h.label_text("stat-Packets received"), "123 456");
    assert_eq!(h.label_text("stat-Receive drops"), "12 345");
    assert_eq!(h.label_text("stat-Send drops"), "0");
    assert_eq!(h.label_text("stat-Receive errors"), "0");
    assert_eq!(h.label_text("stat-Send errors"), "Unavailable");
    assert_eq!(
        h.tooltip("stat-Receive drops").as_deref(),
        Some("12 345 · Packets discarded at this interface since its counters reset")
    );
    h.click("status-record");
    sample(3, None);
    h.frame();
    h.click("status-stop");
    assert!(h.visible("network-packets-plot"));
    assert_eq!(h.label_text("stat-Packets received"), "Unavailable");
    assert_eq!(h.label_text("stat-Receive drops"), "Unavailable");
    assert_eq!(h.label_text("stat-Send drops"), "Unavailable");
    assert_eq!(h.label_text("stat-Send errors"), "Unavailable");
    assert_eq!(h.label_text("stat-Packets in/s"), "Unavailable");
    h.click("status-play");
    assert_eq!(h.label_text("stat-Avg packet in"), "1 000 B");
    assert_eq!(h.label_text("stat-Avg packet out"), "Unavailable");
    assert_eq!(h.label_text("stat-Packets in/s"), "1.5");
    assert_eq!(h.label_text("stat-Packets sent"), "234");
    h.click("transfer-sizes");
    assert_eq!(h.label_text("transfer-size-first"), "1 000 B");
    assert_eq!(h.label_text("transfer-size-second"), "Unavailable");
    assert_eq!(h.label_text("stat-Receive drops"), "12 345");
    assert_eq!(h.label_text("stat-Send drops"), "0");
    clock::advance(Duration::from_secs(1));
    state.tick_recorder();
    h.frame();
    assert_eq!(h.label_text("stat-Avg packet in"), "Unavailable");
    assert_eq!(h.label_text("transfer-size-first"), "Unavailable");
    h.click("transfer-rates");
    assert_eq!(h.label_text("stat-Packets out/s"), "Unavailable");
    let data = state.telemetry().unwrap();
    let received = data
        .history()
        .get(&SeriesId::NetRxPackets("n".into()))
        .unwrap();
    assert_eq!(
        received.iter().collect::<Vec<_>>(),
        [Value(1.5), Unavailable]
    );
}

#[test]
fn disk_latency_captions_stay_visible_when_one_direction_is_idle() {
    use taskmanager_core::{
        language::Language,
        telemetry::{DiskInfo, DiskSample},
        MachineInfo,
        Reading::*,
        Snapshot,
    };
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_native(
        MachineInfo {
            disks: vec![DiskInfo {
                id: "disk0".into(),
                name: "Drive".into(),
                ..Default::default()
            }],
            ..Default::default()
        }
        .into(),
    );
    state.edit_settings(|s| s.language = Language::Spanish);
    state.show_performance(SeriesId::DiskRead("disk0".into()));
    let mut s = Snapshot::new(clock::now());
    s.generation = 1;
    s.disks.push(DiskSample {
        id: "disk0".into(),
        response_ms: Value(0.25),
        latency_ms: Some([Value(0.25), Unavailable]),
        ..Default::default()
    });
    state.ingest(s.into());
    let mut h = Harness::with_state(state);
    h.size = Size::new(1100., 700.);
    h.frame();
    for name in ["disk-response", "disk-read-latency", "disk-write-latency"] {
        let id = format!("{name}-caption");
        let caption = agg_gui::widget::find_widget_by_id(h.app.root(), &id)
            .unwrap()
            .as_any()
            .unwrap()
            .downcast_ref::<agg_gui::Label>()
            .unwrap();
        assert_eq!(caption.shown_text(), caption.text_str());
    }
}

#[test]
fn block_sizes_are_optional_in_recorded_disk_inventory() {
    use taskmanager_core::telemetry::DiskInfo;
    let legacy = serde_json::to_value(DiskInfo::default()).unwrap();
    assert!(legacy.get("block_bytes").is_none());
    let mut drive: DiskInfo = serde_json::from_value(legacy).unwrap();
    assert_eq!(drive.block_size(), None);
    for (raw, expected) in [
        (0, None),
        (u32::MAX, None),
        (512, Some(512)),
        (4096, Some(4096)),
    ] {
        drive.block_bytes = Some(raw);
        let saved = serde_json::to_string(&drive).unwrap();
        assert_eq!(
            serde_json::from_str::<DiskInfo>(&saved)
                .unwrap()
                .block_size(),
            expected
        );
    }
}
