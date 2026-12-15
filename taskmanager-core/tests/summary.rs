//! Exercise the full telemetry-to-widget path without a native window.

mod common;

use agg_gui::{clock, ui_thread};
use common::Harness;
use std::{sync::Arc, time::Duration};
use taskmanager_core::state::StatusLevel;
use taskmanager_core::ui::chrome::STATUS_TEXT_ID;
use taskmanager_core::{AppState, MachineInfo, ProcessorBrand, ProviderHealth, Reading, Snapshot};

#[test]
fn demo_advances_once_per_second_and_names_every_sensor() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_demo();
    let mut h = Harness::with_state(state.clone());
    assert_eq!(state.processor_brand(), ProcessorBrand::AppleSilicon);
    assert_eq!(h.label_text("summary-cpu"), "Unavailable");
    let status = h.label_text(STATUS_TEXT_ID);
    assert!(status.contains("Demo providers healthy") && status.contains("192.168.1.42"));
    assert!(status.ends_with("Generation 1"));
    let before = state.status_version();
    clock::advance(Duration::from_millis(999));
    state.tick_demo();
    assert_eq!(state.status_version(), before);
    clock::advance(Duration::from_millis(1));
    assert!(ui_thread::count_expired() > 0);
    state.tick_demo();
    h.frame();
    assert!(h.label_text(STATUS_TEXT_ID).ends_with("Generation 2"));
    assert!(h.label_text("summary-cpu").ends_with('%'));
    assert!(h.label_text("summary-memory").contains("GB"));
    let data = state.telemetry().expect("demo telemetry");
    assert_eq!(data.history().samples_recorded(), 2);
    let sample = data.latest().expect("latest");
    assert_eq!(sample.sensors.len(), data.machine().sensors.len());
    for sensor in &sample.sensors {
        let info = data.machine().sensor(&sensor.id).expect("named sensor");
        assert_eq!(info.kind, sensor.kind);
        assert!(!info.name.is_empty());
    }
}

#[test]
fn native_status_tracks_health_and_rejects_late_deliveries() {
    let state = AppState::new();
    state.start_native(Arc::new(MachineInfo::default()));
    let mut s = Snapshot::new(clock::now());
    s.generation = 1;
    s.health = ProviderHealth::Degraded("Listing failed".into());
    let first = Arc::new(s);
    state.ingest(first.clone());
    assert_eq!(state.status().level, StatusLevel::Degraded);
    assert!(state.status().text.contains("Listing failed"));
    assert!(state.status().text.contains("Processes unavailable"));
    let mut next = Snapshot::new(clock::now());
    next.generation = 2;
    next.process_count = Reading::Value(0);
    state.ingest(Arc::new(next));
    state.ingest(first);
    assert_eq!(state.status().level, StatusLevel::Healthy);
    assert!(state.status().text.contains("0 processes"));
    assert_eq!(
        state
            .telemetry()
            .expect("native")
            .history()
            .samples_recorded(),
        2
    );
}

#[test]
fn taller_summary_displays_more_processes_without_a_new_sample() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_demo();
    clock::advance(Duration::from_secs(1));
    state.tick_demo();
    let mut h = Harness::with_state(state);
    h.size = agg_gui::Size::new(1100., 700.);
    h.frame();
    assert!(h.visible("top-process-8"));
    assert!(!h.visible("top-process-12"));
    h.size = agg_gui::Size::new(1500., 1050.);
    h.frame();
    assert!(h.visible("top-process-14"));
    assert!(h.rect("top-process-14").height >= 20.);
    h.size = agg_gui::Size::new(1100., 700.);
    h.frame();
    assert!(!h.visible("top-process-12"));
}

#[test]
fn interactive_demo_opens_with_a_full_minute_then_stays_on_schedule() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_interactive_demo();
    let h = Harness::with_state(state.clone());
    assert!(h.label_text("summary-cpu").ends_with('%'));
    let latest = || state.telemetry().unwrap().latest().unwrap().clone();
    let first = latest();
    assert_eq!(state.telemetry().unwrap().history().samples_recorded(), 61);
    clock::advance(Duration::from_millis(999));
    state.tick_demo();
    assert_eq!(latest().generation, first.generation);
    clock::advance(Duration::from_millis(1));
    state.tick_demo();
    assert_eq!(latest().generation, first.generation + 1);
    assert_eq!(latest().taken_at - first.taken_at, Duration::from_secs(1));
}

#[test]
fn temperature_legend_tracks_the_selected_unit_without_waiting_for_a_sample() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.start_interactive_demo();
    let mut h = Harness::with_state(state);
    let value = h
        .state
        .telemetry()
        .unwrap()
        .latest()
        .unwrap()
        .cpu
        .temperature_c
        .value()
        .copied()
        .unwrap();
    for unit in [
        taskmanager_core::format::TemperatureUnit::Celsius,
        taskmanager_core::format::TemperatureUnit::Fahrenheit,
    ] {
        h.state.edit_settings(|p| p.temperature = unit);
        h.frame();
        assert_eq!(
            h.label_text("summary-temperature"),
            taskmanager_core::format::format_temperature(value.into(), unit)
        );
    }
}

#[test]
fn network_tile_and_performance_use_each_directions_link_speed() {
    use taskmanager_core::{
        telemetry::{NetInfo, NetSample},
        SeriesId,
    };
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    let mut interface = serde_json::to_value(NetInfo {
        id: "wifi".into(),
        name: "Wi-Fi".into(),
        ipv4: vec!["192.0.2.1".into()],
        link_speed_bps: Reading::Value(1_000_000_000),
        ..Default::default()
    })
    .unwrap();
    interface["tx_link_speed_bps"] = serde_json::json!(100_000_000);
    state.start_native(Arc::new(MachineInfo {
        primary_ip: Reading::Value("192.0.2.1".into()),
        networks: vec![
            NetInfo {
                id: "other".into(),
                name: "Other".into(),
                ..Default::default()
            },
            serde_json::from_value(interface).unwrap(),
        ],
        ..Default::default()
    }));
    let ingest = |generation, tx_bps| {
        let mut sample = Snapshot::new(clock::now());
        sample.generation = generation;
        sample.networks.push(NetSample {
            id: "wifi".into(),
            rx_bps: Reading::Value(25_000_000.),
            tx_bps,
            ..Default::default()
        });
        state.ingest(Arc::new(sample));
    };
    ingest(1, Reading::Value(6_250_000.));
    let mut h = Harness::with_state(state.clone());
    assert_eq!(h.label_text("summary-network-value"), "50.0%");
    h.click("summary-network");
    assert_eq!(state.device(), SeriesId::NetRx("wifi".into()));
    assert_eq!(h.label_text("link-receive"), "1 Gb/s  ·  20.0%");
    assert_eq!(h.label_text("link-send"), "100 Mb/s  ·  50.0%");
    clock::advance(Duration::from_secs(1));
    ingest(2, Reading::Unavailable);
    h.frame();
    assert_eq!(h.label_text("link-send"), "100 Mb/s  ·  Unavailable");
    assert!(h.label_text("performance-value").starts_with("Receive · "));
    clock::advance(Duration::from_secs(1));
    ingest(3, Reading::Value(1.));
    h.frame();
    assert_eq!(h.label_text("link-send"), "100 Mb/s  ·  <0.1%");
    h.click("device-net-other");
    assert!(!h.visible("link-send"));
}

#[test]
fn symmetric_capacity_distinguishes_idle_missing_and_small_transfers() {
    use taskmanager_core::telemetry::{NetInfo, NetSample};
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    let legacy = serde_json::to_value(NetInfo {
        id: "wired".into(),
        link_speed_bps: Reading::Value(2_500_000_000),
        ..Default::default()
    })
    .unwrap();
    assert!(legacy.get("tx_link_speed_bps").is_none());
    assert!(legacy.get("mtu_bytes").is_none());
    let interface: NetInfo = serde_json::from_value(legacy).unwrap();
    assert_eq!(interface.mtu(), None);
    for (raw, expected) in [
        (0, None),
        (u32::MAX, None),
        (9000, Some(9000)),
        (65536, Some(65536)),
    ] {
        let mut adapter = interface.clone();
        adapter.mtu_bytes = Some(raw);
        let saved = serde_json::to_string(&adapter).unwrap();
        assert_eq!(
            serde_json::from_str::<NetInfo>(&saved).unwrap().mtu(),
            expected
        );
    }
    assert_eq!(
        interface.link_speeds(),
        Some((2_500_000_000, 2_500_000_000))
    );
    for invalid in [0, u64::MAX] {
        let mut bad = interface.clone();
        bad.tx_link_speed_bps = Some(invalid);
        assert!(bad.link_speeds().is_none());
    }
    state.start_native(Arc::new(MachineInfo {
        networks: vec![interface],
        ..Default::default()
    }));
    let mut h = Harness::with_state(state.clone());
    for (generation, rate, text) in [
        (1, Reading::Unavailable, "Unavailable"),
        (2, Reading::Value(0.), "2.5 Gb/s · 0.0%"),
        (3, Reading::Value(1.), "2.5 Gb/s · <0.1%"),
        (4, Reading::Value(156_250_000.), "2.5 Gb/s · 50.0%"),
    ] {
        clock::advance(Duration::from_secs(1));
        let mut sample = Snapshot::new(clock::now());
        sample.generation = generation;
        sample.networks.push(NetSample {
            id: "wired".into(),
            rx_bps: rate,
            tx_bps: rate,
            ..Default::default()
        });
        state.ingest(Arc::new(sample));
        h.frame();
        assert_eq!(h.label_text("summary-network-value"), text);
    }
}

#[test]
fn network_capacity_at_minimum_window_size() {
    use taskmanager_core::telemetry::{NetInfo, NetKind, NetSample};
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_native(Arc::new(MachineInfo {
        networks: vec![NetInfo {
            id: "en0".into(),
            name: "Wi-Fi".into(),
            kind: NetKind::WiFi,
            ipv4: vec!["192.0.2.1".into()],
            ipv6: vec!["2001:db8::1c2b:3d4e:5f60:7182".into()],
            link_speed_bps: Reading::Value(239_040_000),
            ..Default::default()
        }],
        ..Default::default()
    }));
    state.edit_settings(|p| p.language = taskmanager_core::language::Language::Spanish);
    for generation in 1..=61 {
        clock::advance(Duration::from_secs(1));
        let mut sample = Snapshot::new(clock::now());
        sample.generation = generation;
        let t = generation as f64;
        sample.networks.push(NetSample {
            id: "en0".into(),
            rx_bps: Reading::Value(13e6 + 7e6 * (t * 0.36).sin() + 2e6 * (t * 1.7).cos()),
            tx_bps: if generation == 61 {
                Reading::Unavailable
            } else {
                Reading::Value(4e6 + 2e6 * (t * 0.52).cos())
            },
            ..Default::default()
        });
        state.ingest(Arc::new(sample));
    }
    let mut h = Harness::with_state(state);
    h.size = agg_gui::Size::new(1100., 700.);
    h.frame();
    h.click("summary-network");
    clock::advance(Duration::from_millis(500));
    h.frame();
    if let Some(path) = std::env::var_os("TASKMANAGER_LINK_PREVIEW") {
        let mut fb = agg_gui::Framebuffer::new(1100, 700);
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        std::fs::write(
            path,
            agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 1100, 700).unwrap(),
        )
        .unwrap();
    }
    assert_eq!(h.label_text("performance-value"), "Recepción · 10.7 MB/sec");
    assert_eq!(h.label_text("link-send-rate"), "Envío");
    assert_eq!(h.label_text("link-send"), "239.04 Mb/s  ·  No disponible");
    assert!(h.label_text("link-receive-rate").ends_with("MB/sec"));
    assert!(h.rect("stat-IPv6").width >= 218.);
    assert!(h.rect("stat-IPv4").y > h.rect("settings-button").height + 18.);
}

#[test]
fn disk_tile_uses_the_system_drives_actual_busy_time_and_keeps_gaps() {
    use taskmanager_core::{
        telemetry::{DiskInfo, DiskSample},
        SeriesId,
    };
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_native(Arc::new(MachineInfo {
        disks: vec![
            DiskInfo {
                id: "sda".into(),
                name: "Other".into(),
                ..Default::default()
            },
            DiskInfo {
                id: "nvme0n1".into(),
                name: "Work".into(),
                is_system: true,
                ..Default::default()
            },
        ],
        ..Default::default()
    }));
    let send = |generation, active_pct| {
        clock::advance(Duration::from_secs(1));
        let mut s = Snapshot::new(clock::now());
        s.generation = generation;
        s.disks.push(DiskSample {
            id: "nvme0n1".into(),
            active_pct,
            read_bps: Reading::Value(2048.),
            write_bps: Reading::Value(1024.),
            ..Default::default()
        });
        state.ingest(Arc::new(s));
    };
    send(1, Reading::Value(34.5));
    let mut h = Harness::with_state(state.clone());
    assert_eq!(h.label_text("summary-disk-value"), "34.5%");
    send(2, Reading::Unavailable);
    h.frame();
    assert_eq!(h.label_text("summary-disk-value"), "Unavailable");
    send(3, Reading::Value(0.));
    h.frame();
    assert_eq!(h.label_text("summary-disk-value"), "0.0%");
    h.click("summary-disk");
    assert_eq!(state.device(), SeriesId::DiskRead("nvme0n1".into()));
    assert_eq!(h.label_text("disk-activity"), "0.0%");
    assert_eq!(h.label_text("performance-value"), "0.0%");
    send(4, Reading::Value(73.5));
    h.frame();
    assert_eq!(h.label_text("performance-value"), "73.5%");
    send(5, Reading::Unavailable);
    h.frame();
    assert_eq!(h.label_text("performance-value"), "Unavailable");
    assert!(h.label_text("stat-Read").contains("KB"));
}

#[test]
fn spanish_status_fits_the_small_window_outside_recording() {
    use agg_gui::{Label, Size, Widget};
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _time = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_demo();
    state.edit_settings(|p| p.language = taskmanager_core::language::Language::Spanish);
    let mut h = Harness::with_state(state);
    h.size = Size::new(860., 620.);
    h.frame();
    let fonts = taskmanager_core::install_theme_and_fonts(1.).unwrap();
    let mut natural = Label::new(h.label_text(STATUS_TEXT_ID), fonts.ui)
        .with_font_size(taskmanager_core::fonts::STATUS_FONT_SIZE);
    let width = natural.layout(Size::new(1500., 40.)).width;
    let available = h.rect(STATUS_TEXT_ID).width;
    assert!(
        width <= available,
        "status needs {width}px, only {available}px available"
    );
}

#[test]
fn process_memory_distinguishes_missing_and_zero_at_both_row_widths() {
    use taskmanager_core::{language::Language, process::ProcessRow, ProcessKey, ProcessTable};
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_native(Default::default());
    let mut h = Harness::with_state(state.clone());
    for (generation, reading, text, hint) in [
        (1, Reading::Unavailable, "—", "No disponible"),
        (2, Reading::Unsupported, "—", "No compatible"),
        (3, Reading::Value(0), "0 B", "0 B"),
    ] {
        state.edit_settings(|s| s.language = Language::Spanish);
        let mut snapshot = Snapshot::new(clock::now());
        snapshot.generation = generation;
        let mut row = ProcessRow::new(ProcessKey::new(42, 1), "Editor");
        row.cpu_pct = Reading::Value(4.);
        row.memory = reading;
        snapshot.processes = Reading::Value(ProcessTable::new(vec![row]));
        state.ingest(snapshot.into());
        for (width, id) in [(1100., "top-memory-0"), (860., "compact-memory-0")] {
            h.size = agg_gui::Size::new(width, 700.);
            h.frame();
            assert_eq!(h.label_text(id), text);
            assert!(h.tooltip("top-process-0").unwrap().contains(hint));
        }
    }
}
