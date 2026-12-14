//! Exercise the Thermals overview, per-sensor navigation and history replay.
mod common;
use agg_gui::{clock, ui_thread, Size};
use common::Harness;
use std::{sync::Arc, time::Duration};
use taskmanager_core::{
    format::TemperatureUnit,
    telemetry::{SensorInfo, SensorKind, SensorSample, ThermalState},
    AppState, MachineInfo, Page, Reading, Snapshot,
};

#[test]
fn sensor_grid_drills_into_the_matching_device_and_back() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _time = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_interactive_demo();
    state.set_page(Page::Performance);
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(1100., 700.);
    h.frame();
    assert!(h.visible("device-thermals"));
    state.set_page(Page::PowerFreq);
    h.frame();
    h.click("open-thermals");
    assert_eq!(h.property("thermal-range", "label"), "Full range");
    h.click("thermal-range");
    assert_eq!(h.property("thermal-range", "label"), "Fit range");
    assert_eq!(h.label_text("performance-title"), "Thermals");
    assert_eq!(h.label_text("thermal-pressure"), "Nominal");
    let a = h.rect("thermal-card-cpu/die-1");
    let b = h.rect("thermal-card-cpu/die-2");
    assert!(a.x < b.x && a.y == b.y && a.y > 36., "{a:?} {b:?}");
    let reading = h.label_text("thermal-value-cpu/die-2");
    h.click("thermal-card-cpu/die-2");
    assert_eq!(h.label_text("performance-title"), "Die 2");
    assert_eq!(h.label_text("performance-value"), reading);
    h.click("thermal-overview");
    assert_eq!(h.label_text("performance-title"), "Thermals");
}

#[test]
fn hotspot_follows_the_hottest_valid_temperature_and_replays_gaps() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _time = clock::scoped_virtual(None);
    let state = AppState::new();
    let mut machine = MachineInfo::default();
    for (id, kind) in [
        ("a", SensorKind::Temperature),
        ("b", SensorKind::Temperature),
        ("fan", SensorKind::Fan),
    ] {
        machine.sensors.push(SensorInfo {
            id: id.into(),
            name: format!("Unit {id}"),
            kind,
        });
    }
    state.start_native(Arc::new(machine));
    let ingest = |generation, a, b| {
        let mut s = Snapshot::new(clock::now());
        s.generation = generation;
        s.power.thermal_state = Reading::Value(ThermalState::Fair);
        for (id, kind, value) in [
            ("a", SensorKind::Temperature, a),
            ("b", SensorKind::Temperature, b),
            ("fan", SensorKind::Fan, Reading::Value(1600.)),
        ] {
            s.sensors.push(SensorSample {
                id: id.into(),
                kind,
                value,
            });
        }
        state.ingest(Arc::new(s));
    };
    ingest(1, Reading::Value(40.), Reading::Value(55.));
    state.set_page(Page::Performance);
    let mut h = Harness::with_state(state.clone());
    h.click("device-thermals");
    assert_eq!(h.label_text("thermal-hottest"), "Unit b");
    assert_eq!(h.label_text("performance-value"), "55.0 °C");
    assert!(!h.visible("thermal-card-fan"));
    h.click("status-record");
    clock::advance(Duration::from_secs(1));
    ingest(2, Reading::Value(0.), Reading::Unavailable);
    h.frame();
    assert_eq!(h.label_text("thermal-hottest"), "Unit a");
    assert_eq!(h.label_text("performance-value"), "0.0 °C");
    clock::advance(Duration::from_secs(1));
    ingest(3, Reading::Unavailable, Reading::Unavailable);
    h.frame();
    assert_eq!(h.label_text("performance-value"), "Unavailable");
    assert_eq!(h.label_text("thermal-hottest"), "Unavailable");
    let history = || {
        state
            .telemetry()
            .unwrap()
            .history()
            .get(&taskmanager_core::SeriesId::Hotspot)
            .unwrap()
            .iter()
            .collect::<Vec<_>>()
    };
    let expected = [
        Reading::Value(55.),
        Reading::Value(0.),
        Reading::Unavailable,
    ];
    assert_eq!(history(), expected);
    h.click("status-stop");
    h.click("status-play");
    state.edit_settings(|p| {
        p.temperature = TemperatureUnit::Fahrenheit;
        p.compress = true;
    });
    h.frame();
    assert_eq!(h.label_text("performance-value"), "131.0 °F");
    assert_eq!(h.label_text("thermal-value-a"), "104.0 °F");
    clock::advance(Duration::from_secs(3));
    state.tick_recorder();
    h.frame();
    assert_eq!(h.label_text("performance-value"), "Unavailable");
    assert_eq!(history(), expected);
}

#[test]
fn a_stopped_fan_is_measured_and_replay_preserves_the_gap() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _time = clock::scoped_virtual(None);
    let state = AppState::new();
    let machine = MachineInfo {
        sensors: [("cpu", SensorKind::Temperature), ("fan", SensorKind::Fan)]
            .map(|(id, kind)| SensorInfo {
                id: id.into(),
                name: id.into(),
                kind,
            })
            .to_vec(),
        ..Default::default()
    };
    state.start_native(Arc::new(machine));
    let sample = |generation, value| {
        clock::advance(Duration::from_secs(1));
        let mut s = Snapshot::new(clock::now());
        s.generation = generation;
        s.sensors = vec![
            SensorSample {
                id: "cpu".into(),
                kind: SensorKind::Temperature,
                value: Reading::Value(50.),
            },
            SensorSample {
                id: "fan".into(),
                kind: SensorKind::Fan,
                value,
            },
        ];
        state.ingest(Arc::new(s));
    };
    sample(1, Reading::Value(0.));
    state.show_performance(taskmanager_core::SeriesId::Hotspot);
    let mut h = Harness::with_state(state.clone());
    assert_eq!(h.label_text("cooling-fan"), "0 RPM");
    h.click("status-record");
    sample(2, Reading::Unavailable);
    h.frame();
    assert_eq!(h.label_text("cooling-fan"), "Unavailable");
    sample(3, Reading::Value(2345.));
    state.edit_settings(|p| p.temperature = TemperatureUnit::Fahrenheit);
    h.frame();
    assert_eq!(h.label_text("cooling-fan"), "2345 RPM");
    h.click("open-cooling-fan");
    assert_eq!(h.label_text("performance-value"), "2345 RPM");
    assert_eq!(h.label_text("thermal-Minimum"), "0 RPM");
    assert_eq!(h.label_text("thermal-Maximum"), "2345 RPM");
    assert_eq!(h.label_text("thermal-Average"), "1173 RPM");
    assert!(!h.visible("thermal-range"));
    h.click("thermal-overview");
    assert_eq!(h.label_text("performance-value"), "122.0 °F");
    h.click("status-stop");
    h.click("status-play");
    assert_eq!(h.label_text("cooling-fan"), "0 RPM");
}

#[test]
fn device_list_follows_a_sensor_jump_and_yields_to_the_wheel() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _time = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_interactive_demo();
    state.show_performance(taskmanager_core::SeriesId::Hotspot);
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(1100., 700.);
    h.frame();
    let initial = h.rect("device-thermals").y;
    h.click("open-cooling-system/fan-0");
    assert_eq!(h.rect("device-thermals").y, initial);
    clock::advance(Duration::from_millis(60));
    h.frame();
    let middle = h.rect("device-thermals").y;
    assert!(middle > initial && middle < initial + 84.);
    h.app.on_mouse_wheel(355., 360., 80.);
    h.frame();
    let scrolled = h.rect("device-thermals").y;
    assert!(scrolled < middle);
    clock::advance(Duration::from_millis(300));
    h.frame();
    assert_eq!(h.rect("device-thermals").y, scrolled);
    state.edit_settings(|s| s.motion = taskmanager_core::settings::Motion::Off);
    h.click("thermal-overview");
    h.click("open-cooling-system/fan-0");
    let fan = h.rect("device-sensor-system/fan-0");
    assert!(fan.y >= 36. && fan.y + fan.height <= 646.);
}
