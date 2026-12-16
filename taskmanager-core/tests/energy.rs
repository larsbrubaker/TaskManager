//! Drive Energy with a recording-capable demo and a host without watt readings.
mod common;
use agg_gui::{clock, ui_thread, Size};
use common::Harness;
use std::{sync::Arc, time::Duration};
use taskmanager_core::{
    process::{ProcessRow, ProcessStatus, ProcessTable},
    telemetry::PowerSource,
    AppState, MachineInfo, Page, Pid, ProcessKey, Reading, SeriesId, Snapshot,
};

#[test]
fn power_status_and_rankings_work_without_watts() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_native(Arc::new(MachineInfo::default()));
    state.enable_desktop(Some(Pid(1)));
    state.edit_settings(|p| p.show_self = false);
    let mut s = Snapshot::new(clock::now());
    s.generation = 1;
    s.power.source = Reading::Value(PowerSource::Battery);
    s.power.battery_pct = Reading::Value(0.);
    let row = |pid, name, value| {
        let mut p = ProcessRow::new(ProcessKey::new(pid, 11), name);
        p.energy_score = value;
        p
    };
    let mut exited = row(12, "Exited", Reading::Value(100.));
    exited.status = ProcessStatus::Exited;
    s.processes = Reading::Value(ProcessTable::new(vec![
        row(1, "TaskManager", Reading::Value(95.)),
        row(22, "Compiler", Reading::Value(65.)),
        row(8, "Editor", Reading::Value(65.)),
        row(55, "Hidden", Reading::Unavailable),
        exited,
    ]));
    state.ingest(Arc::new(s));
    let mut h = Harness::with_state(state.clone());
    assert!(!h.visible("summary-power-meter"));
    state.show_performance(SeriesId::SystemPower);
    h.frame();
    assert_eq!(h.label_text("performance-title"), "Energy");
    assert_eq!(h.label_text("power-source"), "Battery");
    assert_eq!(h.label_text("power-charge"), "0.0%");
    assert!(!h.visible("energy-watts"));
    assert!(!h.visible("energy-switch"));
    assert_eq!(h.label_text("energy-name-0"), "Editor");
    assert_eq!(h.label_text("energy-pid-0"), "PID 8");
    assert_eq!(h.label_text("energy-pid-1"), "PID 22");
    assert_eq!(h.label_text("energy-score-1"), "65.0");
    assert!(!h.visible("energy-name-2"));
    h.click("energy-process-0");
    assert_eq!(state.page(), Page::Processes);
    assert_eq!(state.selected_process(), Some(ProcessKey::new(8, 11)));
}

#[test]
fn energy_demo_keeps_measured_watts_separate_from_relative_scores() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_demo();
    clock::advance(Duration::from_secs(1));
    state.tick_demo();
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(1100., 700.);
    h.frame();
    h.click("summary-power-meter");
    assert!(h.label_text("performance-value").ends_with(" W"));
    assert_eq!(h.label_text("power-source"), "AC power");
    assert_eq!(h.label_text("power-mode"), "Off");
    assert!(h.rect("power-charge").width > 85.);
    assert!(h.rect("power-source").width > 85.);
    assert_eq!(h.label_text("energy-score-0"), "100.0");
    assert!(h.rect("energy-note").y >= 36.);
    h.click("status-record");
    let first = h.label_text("energy-name-0");
    clock::advance(Duration::from_secs(1));
    state.tick_demo();
    h.frame();
    h.click("status-stop");
    h.click("status-play");
    assert_eq!(h.label_text("energy-name-0"), first);
}

#[test]
fn energy_weights_only_measured_activity_and_keeps_real_zero() {
    let row = |id, cpu| {
        let mut p = ProcessRow::new(ProcessKey::new(id, 1), "Task");
        p.cpu_pct = cpu;
        p
    };
    let mut mixed = row(1, Reading::Value(3.));
    mixed.gpu_pct = Reading::Value(5.);
    mixed.disk_write_bps = Reading::Value(1_000_000.);
    mixed.net_rx_bps = Reading::Value(6_000_000.);
    let mut gone = row(2, Reading::Value(100.));
    gone.status = ProcessStatus::Exited;
    let mut no_cpu = row(3, Reading::Unavailable);
    no_cpu.disk_read_bps = Reading::Value(20_000_000.);
    let scores = ProcessTable::new(vec![
        mixed,
        gone,
        no_cpu,
        row(4, Reading::Value(5.)),
        row(5, Reading::Value(0.)),
    ])
    .estimate_energy();
    assert_eq!(scores.rows()[0].energy_score, Reading::Value(100.));
    assert!(scores.rows()[1].energy_score.is_unavailable());
    assert!(scores.rows()[2].energy_score.is_unavailable());
    assert_eq!(scores.rows()[3].energy_score, Reading::Value(50.));
    assert_eq!(scores.rows()[4].energy_score, Reading::Value(0.));
}

#[test]
fn power_card_opens_energy_and_stats_use_raw_samples_in_the_selected_window() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_native(Arc::new(MachineInfo::default()));
    for i in 1..=61 {
        clock::advance(Duration::from_secs(1));
        let mut sample = Snapshot::new(clock::now());
        sample.generation = i;
        sample.power.system_w = match i {
            1 => Reading::Value(62.),
            3 => Reading::Unavailable,
            _ => Reading::Value(2.),
        };
        state.ingest(Arc::new(sample));
    }
    state.set_page(Page::PowerFreq);
    let mut h = Harness::with_state(state.clone());
    h.click("open-energy");
    assert_eq!(h.label_text("performance-title"), "Energy");
    assert_eq!(h.label_text("energy-average"), "Average  2.0 W");
    assert_eq!(h.label_text("energy-peak"), "Peak  2.0 W");
    state.edit_settings(|s| s.compress = true);
    h.frame();
    assert_eq!(h.label_text("energy-average"), "Average  3.0 W");
    assert_eq!(h.label_text("energy-peak"), "Peak  62.0 W");
}

#[test]
fn wakeups_switch_preserves_the_power_plot_and_selected_process_identity() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_demo();
    clock::advance(Duration::from_secs(1));
    state.tick_demo();
    state.show_performance(SeriesId::SystemPower);
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(1100., 700.);
    h.frame();
    let watts = h.rect("energy-watts");
    h.click("energy-switch");
    clock::advance(Duration::from_millis(300));
    h.frame();
    assert_eq!(watts, h.rect("energy-watts"));
    assert!(h.label_text("energy-heading").contains("wakeups"));
    let first = h.label_text("energy-score-0");
    assert!(first.parse::<f64>().unwrap() > 0.);
    let pid = h.label_text("energy-pid-0");
    h.click("energy-process-0");
    assert_eq!(
        pid,
        format!("PID {}", state.selected_process().unwrap().pid)
    );
    h.click("process-properties");
    clock::advance(Duration::from_millis(300));
    h.frame();
    assert_eq!(h.label_text("property-wakeups"), first);
}

#[test]
fn wakeup_ranking_distinguishes_idle_missing_and_hidden_rows_in_replay() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_native(Default::default());
    state.enable_desktop(Some(Pid(1)));
    state.edit_settings(|s| {
        s.motion = taskmanager_core::settings::Motion::Off;
        s.show_self = false;
        s.language = taskmanager_core::language::Language::Spanish;
    });
    state.show_performance(SeriesId::SystemPower);
    let sample = |generation, rate| {
        let mut s = Snapshot::new(clock::now());
        s.generation = generation;
        s.power.source = Reading::Value(PowerSource::Ac);
        let row = |pid, value| {
            let mut p = ProcessRow::new(ProcessKey::new(pid, 1), "App");
            p.interrupt_wakeups = Reading::Value(500);
            p.wakeups_per_sec = value;
            p
        };
        s.processes = Reading::Value(ProcessTable::new(vec![
            row(1, Reading::Value(999.)),
            row(2, rate),
            row(3, Reading::Value(0.)),
            row(4, Reading::Unavailable),
        ]));
        state.ingest(Arc::new(s));
    };
    sample(1, Reading::Value(231.5));
    let mut h = Harness::with_state(state.clone());
    h.click("energy-switch");
    assert!(!h.visible("energy-idle"));
    assert_eq!(h.label_text("energy-pid-0"), "PID 2");
    assert_eq!(h.label_text("energy-score-0"), "231.5");
    assert_eq!(h.label_text("energy-score-1"), "0.0");
    assert!(!h.visible("energy-name-2"));
    h.click("status-record");
    clock::advance(Duration::from_secs(1));
    sample(2, Reading::Unavailable);
    h.frame();
    assert_eq!(h.label_text("energy-pid-0"), "PID 3");
    assert!(!h.visible("energy-name-1"));
    h.click("status-stop");
    h.click("status-play");
    // In a recording the viewer's PID can belong to an unrelated process.
    assert_eq!(h.label_text("energy-score-0"), "999.0");
    assert_eq!(h.label_text("energy-score-1"), "231.5");
    assert_eq!(h.label_text("power-source"), "Red eléctrica");
}

#[test]
fn idle_wakeups_reverse_in_place_and_follow_the_process_into_properties() {
    use taskmanager_core::settings::Motion;
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    for mode in [Motion::Fps30, Motion::Fps60, Motion::Fps120, Motion::Off] {
        let state = AppState::new();
        state.start_demo();
        state.edit_settings(|s| s.motion = mode);
        clock::advance(Duration::from_secs(1));
        state.tick_demo();
        state.show_performance(SeriesId::SystemPower);
        let mut h = Harness::with_state(state.clone());
        h.size = Size::new(960., 700.);
        h.frame();
        let watts = h.rect("energy-plot");
        h.click("energy-switch");
        clock::advance(Duration::from_millis(250));
        h.frame();
        assert_eq!(h.label_text("energy-heading"), "Interrupt wakeups/sec");
        let first = h.label_text("energy-score-0");
        if mode != Motion::Off {
            h.click("energy-idle");
            clock::advance(Duration::from_millis(65));
            h.frame();
            assert_eq!(h.label_text("energy-score-0"), first);
            h.click("energy-idle");
            clock::advance(Duration::from_millis(80));
            h.frame();
            assert_eq!(h.label_text("energy-heading"), "Interrupt wakeups/sec");
        }
        h.click("energy-idle");
        if mode != Motion::Off {
            clock::advance(Duration::from_millis(240));
            h.frame();
        }
        assert_eq!(h.label_text("energy-heading"), "Package idle wakeups/sec");
        assert_eq!(watts, h.rect("energy-plot"));
        let score = h.label_text("energy-score-0");
        assert_ne!(score, first);
        let pid = h.label_text("energy-pid-0");
        if mode == Motion::Off {
            if let Some(path) = std::env::var_os("TASKMANAGER_IDLE_PREVIEW") {
                let mut fb = agg_gui::Framebuffer::new(960, 700);
                h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
                std::fs::write(
                    path,
                    agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 960, 700).unwrap(),
                )
                .unwrap();
            }
        }
        h.click("energy-process-0");
        assert_eq!(
            pid,
            format!("PID {}", state.selected_process().unwrap().pid)
        );
        h.click("process-properties");
        clock::advance(Duration::from_millis(300));
        h.frame();
        assert_eq!(h.label_text("property-idle-wakeups"), score);
    }
}

#[test]
fn energy_captions_fit_as_the_sidebar_and_language_change() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_demo();
    state.edit_settings(|s| s.motion = taskmanager_core::settings::Motion::Off);
    clock::advance(Duration::from_secs(1));
    state.tick_demo();
    state.show_performance(SeriesId::SystemPower);
    let mut h = Harness::with_state(state.clone());
    h.frame();
    h.click("energy-switch");
    h.click("energy-idle");
    use taskmanager_core::language::Language;
    for lang in [Language::English, Language::Spanish] {
        state.edit_settings(|s| s.language = lang);
        use taskmanager_core::settings::DisplayFont;
        for font in [DisplayFont::NotoSans, DisplayFont::CascadiaCode] {
            state.edit_settings(|s| s.display_font = font);
            for width in [960., 800., 1100.] {
                h.size = Size::new(width, 800.);
                h.frame();
                for id in [
                    "energy-note",
                    "energy-heading",
                    "power-source-title",
                    "power-charge-title",
                    "power-thermal-title",
                    "power-mode-title",
                    "power-source",
                    "power-thermal",
                ] {
                    let label = agg_gui::widget::find_widget_by_id(h.app.root(), id)
                        .unwrap()
                        .as_any()
                        .unwrap()
                        .downcast_ref::<agg_gui::Label>()
                        .unwrap();
                    assert_eq!(label.shown_text(), label.text_str(), "{id} at {width}");
                }
            }
        }
    }
}

#[test]
fn replay_retains_idle_rates_and_does_not_fill_gaps_with_interrupts() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_native(Default::default());
    state.edit_settings(|s| s.motion = taskmanager_core::settings::Motion::Off);
    state.show_performance(SeriesId::SystemPower);
    let sample = |generation, rate| {
        let mut s = Snapshot::new(clock::now());
        s.generation = generation;
        s.power.source = Reading::Value(PowerSource::Ac);
        let mut p = ProcessRow::new(ProcessKey::new(2, 1), "Worker");
        p.interrupt_wakeups = Reading::Value(400);
        p.wakeups_per_sec = Reading::Value(220.);
        p.idle_wakeups = Reading::Value(71);
        p.idle_wakeups_per_sec = rate;
        s.processes = Reading::Value(ProcessTable::new(vec![p]));
        state.ingest(Arc::new(s));
    };
    sample(1, Reading::Value(7.5));
    let mut h = Harness::with_state(state.clone());
    h.click("energy-switch");
    h.click("energy-idle");
    h.click("status-record");
    clock::advance(Duration::from_secs(1));
    sample(2, Reading::Unavailable);
    h.frame();
    assert!(!h.visible("energy-score-0"));
    h.click("status-stop");
    h.click("status-play");
    assert_eq!(h.label_text("energy-score-0"), "7.5");
    h.click("energy-idle");
    assert_eq!(h.label_text("energy-score-0"), "220.0");
}

#[test]
fn demo_idle_ranking_preserves_differences_between_busy_processes() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_demo();
    state.edit_settings(|s| s.motion = taskmanager_core::settings::Motion::Off);
    // Recreate the idle ranking frame of the wakeups motion preview.
    for _ in 0..62 {
        clock::advance(Duration::from_secs(1));
        state.tick_demo();
    }
    state.show_performance(SeriesId::SystemPower);
    let mut h = Harness::with_state(state);
    h.frame();
    h.click("energy-switch");
    h.click("energy-idle");
    assert_ne!(
        h.label_text("energy-score-0"),
        h.label_text("energy-score-4")
    );
}

#[test]
fn ranking_button_keeps_a_press_across_a_sample() {
    use agg_gui::{Modifiers, MouseButton};
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_interactive_demo();
    state.show_performance(SeriesId::SystemPower);
    let mut h = Harness::with_state(state.clone());
    for (id, expected) in [
        ("energy-switch", "Interrupt wakeups/sec"),
        ("energy-idle", "Package idle wakeups/sec"),
        ("energy-switch", "Estimated energy demand"),
    ] {
        let button = h.rect(id);
        assert!(button.y + button.height < h.rect("energy-plot").y);
        h.mark("energy-score-0");
        let x = button.x + button.width / 2.;
        let y = h.size.height - button.y - button.height / 2.;
        h.app.on_mouse_move(x, y);
        h.app
            .on_mouse_down(x, y, MouseButton::Left, Modifiers::default());
        clock::advance(Duration::from_secs(1));
        state.tick_demo();
        h.frame();
        assert!(
            !h.is_marked("energy-score-0"),
            "scores should still refresh"
        );
        h.app
            .on_mouse_up(x, y, MouseButton::Left, Modifiers::default());
        h.frame();
        clock::advance(Duration::from_millis(300));
        h.frame();
        assert_eq!(h.label_text("energy-heading"), expected);
    }
}
