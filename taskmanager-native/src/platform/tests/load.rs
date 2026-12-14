//! Check the native load readings against a separate OS report on both
//! sides of the sample, then verify the displayed precision in Performance.
use super::*;
use taskmanager_core::{
    build_app, install_theme_and_fonts, settings::Motion, AppState, SampleProducer, SeriesId,
};

#[cfg(target_os = "macos")]
fn reference() -> Vec<String> {
    let out = Command::new("/usr/sbin/sysctl")
        .args(["-n", "vm.loadavg"])
        .output()
        .unwrap();
    assert!(out.status.success());
    String::from_utf8(out.stdout)
        .unwrap()
        .split_whitespace()
        .filter(|s| s.parse::<f64>().is_ok())
        .map(str::to_owned)
        .collect()
}

#[cfg(target_os = "linux")]
fn reference() -> Vec<String> {
    std::fs::read_to_string("/proc/loadavg")
        .unwrap()
        .split_whitespace()
        .take(3)
        .map(str::to_owned)
        .collect()
}

#[test]
fn live_load_average_reaches_performance() {
    if std::env::var_os("TASKMANAGER_CHECK_LOAD").is_none() {
        return;
    }
    let (provider, _) = native_platform();
    let mut producer = SampleProducer::new(Box::new(provider));
    let state = AppState::new();
    state.start_native(producer.machine_info());
    state.edit_settings(|s| s.motion = Motion::Off);
    let mut checked = 0;
    for _ in 0..6 {
        let before = reference();
        let sample = producer.force_sample(Instant::now());
        let after = reference();
        let values = sample.load_average.unwrap();
        state.ingest(sample);
        if before != after {
            continue;
        }
        assert_eq!(before.len(), 3);
        for (actual, expected) in values.into_iter().zip(&before) {
            assert!(
                (actual - expected.parse::<f32>().unwrap()).abs() <= 0.0051,
                "{actual} vs {expected}"
            );
        }
        eprintln!("System load {before:?}, sampled {values:?}");
        checked += 1;
        if checked == 2 {
            break;
        }
        sleep(GAP);
    }
    assert_eq!(checked, 2);
    agg_gui::ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    state.show_performance(SeriesId::CpuTotal);
    let mut app = build_app(&state, &install_theme_and_fonts(1.).unwrap());
    let mut fb = agg_gui::Framebuffer::new(1100, 700);
    ui::frame(&mut app, &mut fb);
    let values = state
        .telemetry()
        .unwrap()
        .latest()
        .unwrap()
        .load_average
        .unwrap();
    for (minutes, value) in [1, 5, 15].into_iter().zip(values) {
        assert_eq!(
            ui::text(&app, &format!("load-{minutes}")),
            format!("{minutes} min  {value:.2}")
        );
    }
    if let Some(path) = std::env::var_os("TASKMANAGER_LOAD_PREVIEW") {
        std::fs::write(
            path,
            agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 1100, 700).unwrap(),
        )
        .unwrap();
    }
    agg_gui::ui_thread::unbind_current_thread();
}

#[cfg(target_os = "linux")]
#[test]
fn linux_scheduler_reaches_performance_and_settings() {
    use agg_gui::{widget::find_widget_by_id, Key};
    use taskmanager_core::{format::format_count, telemetry::CpuDemand, Page};
    if std::env::var_os("TASKMANAGER_CHECK_LOAD").is_none() {
        return;
    }
    let reference = || {
        std::fs::read_to_string("/proc/stat")
            .unwrap()
            .lines()
            .find_map(|line| line.strip_prefix("procs_blocked "))
            .unwrap()
            .trim()
            .parse::<u32>()
            .unwrap()
    };
    let (provider, _) = native_platform();
    let mut producer = SampleProducer::new(Box::new(provider));
    let state = AppState::new();
    state.start_native(producer.machine_info());
    state.edit_settings(|s| s.motion = Motion::Off);
    let (running, blocked) = (0..6)
        .find_map(|_| {
            let before = reference();
            let sample = producer.force_sample(Instant::now());
            let after = reference();
            let Some(CpuDemand::Runnable(Reading::Value(running))) = sample.cpu_demand else {
                panic!("Missing runnable count")
            };
            let blocked = sample.io_blocked.unwrap().into_value().unwrap();
            state.ingest(sample);
            if before != after {
                return None;
            }
            assert_eq!(blocked, before);
            Some((running, blocked))
        })
        .expect("no stable observation");
    agg_gui::ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    state.show_performance(SeriesId::CpuTotal);
    let mut app = build_app(&state, &install_theme_and_fonts(1.).unwrap());
    let mut fb = agg_gui::Framebuffer::new(1100, 700);
    ui::frame(&mut app, &mut fb);
    let a = format!("Runnable  {}", format_count(running.into()));
    let b = format!("I/O blocked  {}", format_count(blocked.into()));
    assert_eq!(ui::text(&app, "cpu-demand"), a);
    assert_eq!(ui::text(&app, "cpu-blocked"), b);
    state.set_page(Page::Settings);
    ui::frame(&mut app, &mut fb);
    ui::click(&mut app, &mut fb, "jump-graphs");
    let options = find_widget_by_id(app.root(), "preview-device")
        .unwrap()
        .properties()
        .into_iter()
        .find(|(key, _)| *key == "options")
        .unwrap()
        .1
        .parse::<usize>()
        .unwrap();
    ui::click(&mut app, &mut fb, "preview-device");
    for _ in 1..options {
        app.on_key_down(Key::ArrowDown, Default::default());
    }
    app.on_key_down(Key::Enter, Default::default());
    ui::frame(&mut app, &mut fb);
    assert_eq!(ui::text(&app, "settings-demand"), a);
    assert_eq!(ui::text(&app, "settings-blocked"), b);
    eprintln!("{a}, {b}");
}
