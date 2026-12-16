//! CPU preview selection and history remain local to Settings.
mod common;
use agg_gui::{clock, ui_thread, Key, Modifiers, Size};
use common::Harness;
use std::time::Duration;
use taskmanager_core::{
    language::Language,
    settings::Motion,
    telemetry::{CoreClass, CoreSample},
    AppState, MachineInfo, Page,
    Reading::{Unavailable, Value},
    SeriesId, Snapshot,
};

fn choose(h: &mut Harness, steps: usize) {
    h.click("preview-device");
    for _ in 0..steps {
        h.app.on_key_down(Key::ArrowDown, Modifiers::default());
    }
    h.app.on_key_down(Key::Enter, Modifiers::default());
    h.frame();
}

#[test]
fn cpu_only_machine_previews_classes_sparse_nodes_and_individual_processors() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _time = clock::scoped_virtual(None);
    let state = AppState::new();
    let mut m = MachineInfo::default();
    m.cpu.logical_cores = 4;
    m.cpu.core_classes = vec![
        CoreClass {
            name: "Super".into(),
            logical_indices: vec![0, 1],
        },
        CoreClass {
            name: "Efficiency".into(),
            logical_indices: vec![2, 3],
        },
    ];
    m.cpu.numa_nodes = vec![9, 2, 9, 2];
    state.start_native(m.clone().into());
    state.set_page(Page::Settings);
    state.edit_settings(|p| {
        p.motion = Motion::Off;
        p.compress = true;
    });
    let sample = |generation, first| {
        let mut s = Snapshot::new(clock::now());
        s.generation = generation;
        s.cpu.total_pct = Value(45.);
        s.cpu.temperature_c = Value(58.);
        s.cpu.per_cpu = [first, Value(40.), Value(60.), Value(80.)]
            .map(|util_pct| CoreSample {
                util_pct,
                kernel_pct: Value(5.),
            })
            .to_vec();
        state.ingest(s.into());
    };
    sample(1, Value(0.));
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(800., 600.);
    h.frame();
    h.click("jump-graphs");
    assert!(h.visible("settings-temperature"));
    choose(&mut h, 1);
    assert!(!h.visible("settings-temperature"));
    assert_eq!(h.label_text("settings-cpu"), "Super  20.0%");
    assert_eq!(h.label_text("settings-kernel"), "Kernel  5.0%");
    sample(2, Unavailable);
    h.frame();
    assert_eq!(h.label_text("settings-cpu"), "Super  Unavailable");
    assert_eq!(h.label_text("settings-kernel"), "Kernel  5.0%");
    m.cpu.core_classes[0].logical_indices.reverse();
    m.cpu.core_classes.swap(0, 1);
    state.reload_machine();
    state.finish_machine_reload(Some(m.into()));
    h.frame();
    assert_eq!(h.property("preview-device", "selected"), "2");
    state.edit_settings(|p| p.language = Language::Spanish);
    h.frame();
    choose(&mut h, 1);
    assert_eq!(h.label_text("settings-cpu"), "Nodo 2  60.0%");
    choose(&mut h, 3);
    assert_eq!(h.label_text("settings-cpu"), "CPU 1  40.0%");
    state.start_native(Default::default());
    state.ingest(Snapshot::new(clock::now()).into());
    h.frame();
    assert!(!h.visible("preview-device"));
    assert!(h.label_text("settings-cpu").starts_with("CPU  "));
}

#[test]
fn cpu_picker_survives_ticks_and_fades_without_changing_performance() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _time = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_interactive_demo();
    state.show_performance(SeriesId::CpuTotal);
    let mut h = Harness::with_state(state.clone());
    assert!(h.visible("core-0-plot"));
    state.set_page(Page::Settings);
    h.frame();
    let settle = |h: &mut Harness| {
        clock::advance(Duration::from_millis(500));
        h.frame();
    };
    settle(&mut h);
    h.click("jump-graphs");
    settle(&mut h);
    h.click("preview-device");
    clock::advance(Duration::from_secs(1));
    state.tick_demo();
    h.frame();
    h.app.on_key_down(Key::ArrowDown, Modifiers::default());
    h.app.on_key_down(Key::Enter, Modifiers::default());
    h.frame();
    assert!(h.visible("settings-temperature"));
    settle(&mut h);
    assert!(!h.visible("settings-temperature"));
    let reading = h.label_text("settings-cpu");
    assert!(reading.starts_with("Super  "));
    h.click("preview-memory");
    settle(&mut h);
    h.click("preview-cpu");
    settle(&mut h);
    assert_eq!(h.label_text("settings-cpu"), reading);
    state.set_page(Page::Performance);
    h.frame();
    assert!(h.visible("core-9-plot"));
    h.click("cpu-classes");
    assert_eq!(reading, format!("Super  {}", h.label_text("class-rate-0")));
}

#[test]
fn logical_processor_follows_the_recording_cursor() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _time = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_interactive_demo();
    state.edit_settings(|p| {
        p.motion = Motion::Off;
        p.compress = true;
    });
    state.set_page(Page::Settings);
    let mut h = Harness::with_state(state.clone());
    h.click("jump-graphs");
    choose(&mut h, 3);
    let readings = |h: &mut Harness| {
        [
            h.label_text("settings-cpu"),
            h.label_text("settings-kernel"),
        ]
    };
    let first = readings(&mut h);
    assert!(first[0].starts_with("CPU 0  "));
    h.click("status-record");
    let mut samples = Vec::new();
    for _ in 0..3 {
        clock::advance(Duration::from_secs(1));
        state.tick_demo();
        h.frame();
        samples.push(readings(&mut h));
    }
    assert_ne!(first, samples[2]);
    h.click("status-stop");
    h.click("status-play");
    assert_eq!(readings(&mut h), first);
    for expected in samples {
        clock::advance(Duration::from_secs(1));
        state.tick_recorder();
        h.frame();
        assert_eq!(readings(&mut h), expected);
    }
}

#[test]
fn scheduler_changes_both_counters_together_when_motion_is_interrupted() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_interactive_demo();
    state.edit_settings(|p| {
        p.motion = Motion::Off;
        p.compress = true;
        p.language = Language::Spanish;
    });
    state.set_page(Page::Settings);
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(800., 600.);
    h.frame();
    h.click("jump-graphs");
    let count = h
        .property("preview-device", "options")
        .parse::<usize>()
        .unwrap();
    choose(&mut h, count - 2);
    assert!(h.visible("settings-load-1"));
    state.edit_settings(|p| p.motion = Motion::Fps60);
    h.frame();
    choose(&mut h, 1);
    clock::advance(Duration::from_millis(50));
    h.frame();
    assert!(h.visible("settings-load-1"));
    assert!(!h.visible("settings-demand"));
    assert!(!h.visible("settings-blocked"));
    state.edit_settings(|p| p.motion = Motion::Off);
    h.frame();
    assert!(!h.visible("settings-load-1"));
    assert!(h.label_text("settings-demand").starts_with("Cola CPU  "));
    assert!(h.label_text("settings-blocked").starts_with("Espera E/S  "));
    let a = h.rect("settings-demand");
    let b = h.rect("settings-blocked");
    assert!(a.x + a.width < b.x && b.x + b.width <= h.size.width);
    clock::advance(Duration::from_secs(1));
    state.tick_demo();
    h.frame();
    assert_eq!(
        h.property("preview-device", "selected"),
        (count - 1).to_string()
    );
    assert!(h.visible("settings-demand") && h.visible("settings-blocked"));
}
