//! Verify native power readings in both the sensor tree and Performance.
use super::*;

#[test]
fn power_page_matches_native_sample() {
    use agg_gui::{ui_thread, widget::find_widget_by_id, Framebuffer, GfxCtx, Size};
    use taskmanager_core::{build_app, install_theme_and_fonts, AppState, Page, ThemeChoice};
    let check_watts = std::env::var_os("TASKMANAGER_CHECK_WATTS").is_some();
    if !check_watts && std::env::var_os("TASKMANAGER_CHECK_REPORTS").is_none() {
        return;
    }
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let (provider, services) = native_platform();
    let mut producer = taskmanager_core::SampleProducer::new(Box::new(provider));
    let gap = producer.set_interval(GAP);
    let state = AppState::new();
    state.set_services(Arc::new(services));
    let mut machine = (*producer.machine_info()).clone();
    machine.machine_name = Reading::Value("Local computer".into());
    machine.primary_ip = Reading::Unavailable;
    state.start_native(Arc::new(machine));
    state.set_theme(ThemeChoice::Dark);
    state.set_page(Page::PowerFreq);
    let fonts = install_theme_and_fonts(1.).unwrap();
    let mut app = build_app(&state, &fonts);
    let mut fb = Framebuffer::new(1100, 700);
    let mut readings = Vec::new();
    for generation in 1..=if check_watts { 18 } else { 2 } {
        if generation > 1 {
            sleep(gap);
        }
        let snapshot = producer.tick(Instant::now()).expect("sample due");
        let power = snapshot.power.clone();
        state.ingest(snapshot);
        app.layout(Size::new(1100., 700.));
        app.paint(&mut GfxCtx::new(&mut fb));
        if check_watts {
            let watts = *power.system_w.value().expect("live whole-system power");
            assert!(watts.is_finite() && watts > 0.);
            readings.push(watts);
            let shown = find_widget_by_id(app.root(), "power-draw")
                .and_then(|w| w.as_any())
                .and_then(|a| a.downcast_ref::<agg_gui::Label>())
                .unwrap();
            assert_eq!(shown.text_str(), format!("{watts:.1} W"));
        }
        for (key, visible) in [
            ("power-source", power.source.is_value()),
            ("power-mode", power.low_power_mode.is_some()),
            ("power-charge", power.battery_pct.is_value()),
            ("power-draw", power.system_w.is_value()),
            ("power-thermal", power.thermal_state.is_value()),
            ("sensor-table", true),
        ] {
            assert_eq!(
                find_widget_by_id(app.root(), key).is_some(),
                visible,
                "{key}"
            );
        }
    }
    if let Some(path) = std::env::var_os("TASKMANAGER_POWER_PREVIEW") {
        std::fs::write(
            path,
            agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 1100, 700).unwrap(),
        )
        .unwrap();
    }
    state.show_performance(taskmanager_core::SeriesId::SystemPower);
    app.layout(Size::new(1100., 700.));
    app.paint(&mut GfxCtx::new(&mut fb));
    let data = state.telemetry().unwrap();
    let sample = data.latest().unwrap();
    let table = sample.processes.value().expect("live process sample");
    let top = table
        .iter()
        .filter_map(|p| p.energy_score.into_value())
        .reduce(f32::max)
        .expect("live process scores");
    let text = |key| {
        find_widget_by_id(app.root(), key)
            .and_then(|w| w.as_any())
            .and_then(|a| a.downcast_ref::<agg_gui::Label>())
            .map(|l| l.text_str().to_string())
    };
    assert_eq!(text("energy-score-0"), Some(format!("{top:.1}")));
    assert_eq!(
        text("energy-watts").is_some(),
        sample.power.system_w.is_value()
    );
    if check_watts {
        eprintln!("System watts: {readings:?}");
        assert!(readings.windows(2).any(|pair| pair[0] != pair[1]));
        assert_eq!(
            text("performance-value"),
            Some(format!("{:.1} W", readings.last().unwrap()))
        );
        let history = data
            .history()
            .get(&taskmanager_core::SeriesId::SystemPower)
            .unwrap();
        assert_eq!(history.values().collect::<Vec<_>>(), readings);
    }
    if let Some(enabled) = sample.power.low_power_mode {
        assert_eq!(
            text("power-mode").as_deref(),
            Some(if enabled { "On" } else { "Off" })
        );
    }
    ui_thread::unbind_current_thread();
}

#[test]
fn cooling_reaches_thermals_and_cpu_history() {
    use agg_gui::{ui_thread, widget::find_widget_by_id, Framebuffer, GfxCtx, Size};
    use taskmanager_core::{
        build_app, install_theme_and_fonts, telemetry::SensorKind, AppState, SeriesId, ThemeChoice,
    };
    if std::env::var_os("TASKMANAGER_CHECK_COOLING").is_none() {
        return;
    }
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let (provider, _) = native_platform();
    let mut producer = taskmanager_core::SampleProducer::new(Box::new(provider));
    let gap = producer.set_interval(GAP);
    let state = AppState::new();
    let mut machine = (*producer.machine_info()).clone();
    assert!(
        !machine.sensors.iter().any(|s| s.name.ends_with(" tcal")),
        "calibration is not a temperature"
    );
    machine.machine_name = Reading::Unavailable;
    machine.primary_ip = Reading::Unavailable;
    state.start_native(Arc::new(machine));
    state.set_theme(ThemeChoice::Dark);
    state.show_performance(SeriesId::Hotspot);
    let fonts = install_theme_and_fonts(1.).unwrap();
    let mut app = build_app(&state, &fonts);
    let mut fb = Framebuffer::new(1100, 700);
    for i in 0..24 {
        if i != 0 {
            sleep(gap);
        }
        let s = producer.tick(Instant::now()).unwrap();
        // Changing probe order must preserve the order seen by recordings.
        let groups = s.sensors.iter().filter_map(|sensor| {
            let id = sensor.id.as_str();
            if id.starts_with("temp/") {
                Some(0)
            } else if id.starts_with("cpu/residency/") || id.starts_with("media/floor/") {
                Some(1)
            } else if id.ends_with("/smc-hotspot") || id.starts_with("system/fan-") {
                Some(2)
            } else {
                None
            }
        });
        assert!(groups.is_sorted());
        for sensor in &s.sensors {
            if sensor.kind == SensorKind::Temperature {
                if let Some(value) = sensor.value.value() {
                    assert!((-100.0..=200.).contains(value), "{sensor:?}");
                }
            }
        }
        let measured = |id: &str| {
            s.sensor(id)
                .expect("reported sensor")
                .value
                .into_value()
                .expect("live reading")
        };
        let cpu = measured("cpu/smc-hotspot");
        let gpu = measured("gpu/smc-hotspot");
        let fan = measured("system/fan-0");
        assert_eq!(s.cpu.temperature_c, Reading::Value(cpu));
        assert!(fan >= 0.);
        eprintln!("CPU {cpu:.2} GPU {gpu:.2} fan {fan:.0}");
        state.ingest(s);
        app.layout(Size::new(1100., 700.));
        app.paint(&mut GfxCtx::new(&mut fb));
        let text = |id: &str| {
            find_widget_by_id(app.root(), id)
                .and_then(|w| w.as_any())
                .and_then(|a| a.downcast_ref::<agg_gui::Label>())
                .unwrap()
                .text_str()
                .to_owned()
        };
        assert_eq!(
            text("thermal-value-cpu/smc-hotspot"),
            format!("{cpu:.1} °C")
        );
        assert_eq!(
            text("thermal-value-gpu/smc-hotspot"),
            format!("{gpu:.1} °C")
        );
        assert_eq!(text("cooling-system/fan-0"), format!("{fan:.0} RPM"));
        assert_eq!(
            state
                .telemetry()
                .unwrap()
                .history()
                .get(&SeriesId::Sensor("system/fan-0".into()))
                .unwrap()
                .latest(),
            Some(Reading::Value(fan))
        );
    }
    if let Some(path) = std::env::var_os("TASKMANAGER_COOLING_PREVIEW") {
        sleep(Duration::from_millis(400));
        app.layout(Size::new(1100., 700.));
        app.paint(&mut GfxCtx::new(&mut fb));
        std::fs::write(
            path,
            agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 1100, 700).unwrap(),
        )
        .unwrap();
    }
    ui_thread::unbind_current_thread();
}
