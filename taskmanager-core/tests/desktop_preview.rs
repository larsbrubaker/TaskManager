//! Follow the actual Settings preview through an interrupted live sample.
mod common;
use agg_gui::{clock, ui_thread, Framebuffer, GfxCtx, Size};
use common::Harness;
use std::time::Duration;
use taskmanager_core::{
    settings::{MeterIcon, Motion},
    AppState, Page, Reading, Snapshot,
};

fn pixels(h: &mut Harness) -> Vec<u8> {
    icon_pixels(h, "pref-tray-preview")
}

fn icon_pixels(h: &mut Harness, id: &str) -> Vec<u8> {
    h.frame();
    let rect = h.rect(id);
    assert!(rect.y > 40. && rect.y < 630.);
    let mut fb = Framebuffer::new(1100, 700);
    h.app.paint(&mut GfxCtx::new(&mut fb));
    let x = rect.x as usize;
    fb.pixels_flipped()
        .as_chunks::<4400>()
        .0
        .iter()
        .skip((700. - rect.y - rect.height) as usize)
        .take(rect.height as usize)
        .flat_map(|row| row[4 * x..4 * (x + rect.width as usize)].iter().copied())
        .collect()
}

#[test]
fn desktop_preview_eases_from_the_visible_frame_and_never_tweens_through_gaps() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_native(Default::default());
    state.enable_desktop(None);
    state.edit_settings(|p| {
        p.motion = Motion::Fps30;
        p.tray = MeterIcon::Cpu;
    });
    state.set_page(Page::Settings);
    let sample = |generation, cpu| {
        let mut snapshot = Snapshot::new(clock::now());
        snapshot.generation = generation;
        snapshot.cpu.total_pct = cpu;
        state.ingest(snapshot.into());
    };
    sample(1, Reading::Value(0.));
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(1100., 700.);
    h.frame();
    h.click("jump-desktop");
    let wait = |ms| clock::advance(Duration::from_millis(ms));
    wait(500);
    let zero = pixels(&mut h);
    sample(2, Reading::Value(100.));
    assert!(pixels(&mut h) == zero, "jumped to full on sample arrival");
    assert_eq!(
        h.tooltip("pref-tray-preview").as_deref(),
        Some("TaskManager · CPU 100%")
    );
    wait(12);
    assert!(pixels(&mut h) == zero);
    wait(60);
    let partial = pixels(&mut h);
    assert!(partial != zero);
    sample(3, Reading::Value(0.));
    assert!(pixels(&mut h) == partial);
    wait(400);
    assert!(pixels(&mut h) == zero);
    sample(4, Reading::Unavailable);
    let missing = pixels(&mut h);
    assert!(missing != zero);
    sample(5, Reading::Value(100.));
    let full = pixels(&mut h);
    assert!(full != missing && full != partial && full != zero);
    wait(400);
    assert!(pixels(&mut h) == full);
    state.edit_settings(|p| p.motion = Motion::Off);
    h.frame();
    sample(6, Reading::Value(0.));
    assert!(pixels(&mut h) == zero);
}

#[test]
fn gpu_icon_uses_the_busiest_valid_live_adapter_even_during_replay() {
    use agg_gui::{Key, Modifiers};
    use taskmanager_core::{telemetry::GpuSample, Reading::*};
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_native(Default::default());
    state.enable_desktop(None);
    state.set_page(Page::Settings);
    let sample = |generation, values: [Reading<f32>; 3]| {
        let mut snapshot = Snapshot::new(clock::now());
        snapshot.generation = generation;
        snapshot.cpu.total_pct = Value(23.);
        snapshot.memory.used = Value(30);
        snapshot.memory.total = Value(100);
        for (i, util_pct) in values.into_iter().enumerate() {
            snapshot.gpus.push(GpuSample {
                id: format!("gpu{i}"),
                util_pct,
                ..Default::default()
            });
        }
        state.ingest(snapshot.into());
    };
    sample(1, [Value(12.), Value(68.6), Value(101.)]);
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(1100., 700.);
    h.frame();
    h.click("jump-desktop");
    clock::advance(Duration::from_millis(500));
    h.frame();
    for (id, steps) in [("pref-tray", 4), ("pref-live-icon", 7)] {
        h.click(id);
        for _ in 0..steps {
            h.app.on_key_down(Key::ArrowDown, Modifiers::default());
        }
        h.app.on_key_down(Key::Enter, Modifiers::default());
        h.frame();
    }
    assert_eq!(
        h.tooltip("pref-tray-preview").as_deref(),
        Some("TaskManager · GPU 69%")
    );
    assert_eq!(
        h.tooltip("pref-live-icon-preview").as_deref(),
        Some("TaskManager · CPU 23% · GPU 69% · Memory 30%")
    );
    h.click("status-record");
    clock::advance(Duration::from_secs(1));
    sample(2, [Unavailable, Value(69.), Unsupported]);
    h.frame();
    h.click("status-stop");
    let old = pixels(&mut h);
    assert_eq!(h.label_text("desktop-gpu"), "69%");
    assert_eq!(h.label_text("desktop-cpu"), "23%");
    assert_eq!(h.label_text("desktop-memory"), "30%");
    clock::advance(Duration::from_secs(1));
    sample(3, [Value(0.), Unavailable, Value(f32::NAN)]);
    assert!(pixels(&mut h) == old);
    assert_eq!(h.label_text("desktop-gpu"), "0%");
    assert_eq!(
        h.tooltip("pref-tray-preview").as_deref(),
        Some("TaskManager · GPU 0%")
    );
    clock::advance(Duration::from_millis(85));
    let middle = pixels(&mut h);
    clock::advance(Duration::from_millis(400));
    let idle = pixels(&mut h);
    assert!(old != middle && middle != idle && old != idle);
    sample(4, [Unavailable, Value(-1.), Unsupported]);
    assert!(pixels(&mut h) != idle);
    assert_eq!(
        h.tooltip("pref-tray-preview").as_deref(),
        Some("TaskManager · GPU —")
    );
    assert_eq!(h.label_text("desktop-gpu"), "—");
    assert!(state.replaying());
}

#[test]
fn changing_meter_channels_moves_from_the_visible_layout_even_on_reversal() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_native(Default::default());
    state.enable_desktop(None);
    state.edit_settings(|p| {
        p.motion = Motion::Fps60;
        p.tray = MeterIcon::Cpu;
    });
    state.set_page(Page::Settings);
    let mut snapshot = Snapshot::new(clock::now());
    snapshot.generation = 1;
    snapshot.cpu.total_pct = Reading::Value(75.);
    snapshot.memory.used = Reading::Value(30);
    snapshot.memory.total = Reading::Value(100);
    state.ingest(snapshot.into());
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(1100., 700.);
    h.frame();
    h.click("jump-desktop");
    let wait = |ms| clock::advance(Duration::from_millis(ms));
    wait(500);
    let single = pixels(&mut h);
    let select = |mode| state.edit_settings(|p| p.tray = mode);
    select(MeterIcon::All);
    assert!(pixels(&mut h) == single, "channel change snapped");
    assert_eq!(
        h.tooltip("pref-tray-preview").as_deref(),
        Some("TaskManager · CPU 75% · GPU — · Memory 30%")
    );
    wait(95);
    let halfway = pixels(&mut h);
    assert!(halfway != single);
    select(MeterIcon::Cpu);
    assert!(pixels(&mut h) == halfway, "reversal snapped");
    wait(250);
    assert!(pixels(&mut h) == single);
    select(MeterIcon::All);
    h.frame();
    wait(250);
    let all = pixels(&mut h);
    assert!(all != halfway && all != single);
    select(MeterIcon::Cpu);
    h.frame();
    wait(60);
    assert!(pixels(&mut h) != single);
    state.edit_settings(|p| p.motion = Motion::Off);
    assert!(pixels(&mut h) == single);
    select(MeterIcon::All);
    assert!(pixels(&mut h) == all);
}

#[test]
fn meter_visibility_reverses_from_the_painted_frame_and_obeys_motion_off() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.enable_desktop(None);
    state.set_page(Page::Settings);
    state.edit_settings(|p| {
        p.motion = Motion::Fps60;
        p.tray = MeterIcon::Both;
    });
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(1100., 700.);
    h.frame();
    h.click("jump-desktop");
    let wait = |ms| clock::advance(Duration::from_millis(ms));
    wait(500);
    let full = pixels(&mut h);
    let menu = h.rect("pref-tray");
    state.edit_settings(|p| p.tray = MeterIcon::Off);
    assert!(
        pixels(&mut h) == full,
        "meter disappeared on the first frame"
    );
    wait(90);
    let partial = pixels(&mut h);
    assert!(partial != full);
    state.edit_settings(|p| p.tray = MeterIcon::Both);
    assert!(pixels(&mut h) == partial, "reversal jumped");
    wait(220);
    assert!(pixels(&mut h) == full);
    state.edit_settings(|p| p.tray = MeterIcon::Off);
    h.frame();
    wait(220);
    h.frame();
    assert!(!h.visible("pref-tray-preview"));
    state.edit_settings(|p| p.tray = MeterIcon::Both);
    let empty = pixels(&mut h);
    assert!(empty != full && empty != partial);
    wait(80);
    let incoming = pixels(&mut h);
    assert!(incoming != empty && incoming != full);
    state.edit_settings(|p| p.motion = Motion::Off);
    assert!(pixels(&mut h) == full);
    assert_eq!(h.rect("pref-tray"), menu);
    state.edit_settings(|p| p.tray = MeterIcon::Off);
    h.frame();
    assert!(!h.visible("pref-tray-preview"));
}

#[test]
fn late_paints_show_the_same_meter_frame_and_settle_on_sample_time() {
    let _clock = clock::scoped_virtual(None);
    for motion in [Motion::Fps30, Motion::Fps60, Motion::Fps120] {
        ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
        let state = AppState::new();
        state.start_native(Default::default());
        state.enable_desktop(None);
        state.edit_settings(|p| {
            p.motion = motion;
            p.tray = MeterIcon::Cpu;
            p.live_icon = MeterIcon::Cpu;
        });
        state.set_page(Page::Settings);
        let sample = |generation, cpu| {
            let mut snapshot = Snapshot::new(clock::now());
            snapshot.generation = generation;
            snapshot.cpu.total_pct = Reading::Value(cpu);
            state.ingest(snapshot.into());
        };
        let wait = |ms| clock::advance(Duration::from_millis(ms));
        sample(1, 0.);
        let mut h = Harness::with_state(state.clone());
        h.size = Size::new(1100., 700.);
        h.frame();
        h.click("jump-desktop");
        h.app.on_mouse_move(0., 0.);
        wait(500);
        let idle = pixels(&mut h);
        sample(2, 100.);
        h.frame();
        wait(100);
        let expected = pixels(&mut h);
        wait(260);
        let full = pixels(&mut h);
        assert!(idle != expected && expected != full);
        sample(3, 0.);
        h.frame();
        wait(500);
        assert!(pixels(&mut h) == idle);
        sample(4, 100.);
        wait(100);
        assert!(
            pixels(&mut h) == expected,
            "delayed paint restarted {motion:?}"
        );
        wait(260);
        assert!(pixels(&mut h) == full);
        assert!(h.app.next_draw_deadline().is_none());
        sample(5, 0.);
        wait(500);
        assert!(pixels(&mut h) == idle, "replayed a stale sample");
        assert!(h.app.next_draw_deadline().is_none());
    }
}

#[test]
fn desktop_meter_hints_fit_beside_both_icons_in_a_compact_window() {
    use taskmanager_core::language::Language;
    let _clock = clock::scoped_virtual(None);
    for lang in [Language::Spanish, Language::English] {
        ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
        let state = AppState::new();
        state.enable_desktop(None);
        state.start_interactive_demo();
        state.set_page(Page::Settings);
        state.edit_settings(|p| {
            p.language = lang;
            p.motion = Motion::Off;
            p.live_icon = MeterIcon::All;
            p.tray = MeterIcon::CpuGpu;
        });
        let mut h = Harness::with_state(state);
        h.size = Size::new(800., 600.);
        h.frame();
        h.click("jump-desktop");
        for (id, help) in [
            (
                "pref-live-icon",
                "Show current activity in the app icon where supported.",
            ),
            (
                "pref-tray",
                "Show a live meter with a menu to reopen, configure or quit.",
            ),
        ] {
            let name = format!("{id}-hint");
            let label = agg_gui::widget::find_widget_by_id(h.app.root(), &name)
                .unwrap()
                .as_any()
                .unwrap()
                .downcast_ref::<agg_gui::Label>()
                .unwrap();
            assert_eq!(label.shown_text(), label.text_str(), "{id} in {lang:?}");
            assert_eq!(h.tooltip(&name).as_deref(), Some(lang.text(help)));
            let text = h.rect(&name);
            let icon = h.rect(&format!("{id}-preview"));
            assert!(text.x + text.width <= icon.x);
        }
    }
}

#[test]
fn changing_language_keeps_both_meter_animations_in_flight() {
    for floating in [false, true] {
        check_meter_continuity(floating);
    }
}

fn check_meter_continuity(floating: bool) {
    use taskmanager_core::{language::Language, ThemeChoice};
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.enable_desktop(None);
    state.start_interactive_demo();
    state.set_page(Page::Performance);
    state.edit_settings(|p| {
        p.floating_settings = floating;
        p.theme = ThemeChoice::Light;
        p.motion = Motion::Fps60;
        p.tray = MeterIcon::Cpu;
        p.live_icon = MeterIcon::Memory;
    });
    state.show_settings();
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(1100., 700.);
    h.frame();
    clock::advance(Duration::from_millis(400));
    h.frame();
    assert_eq!(state.page() == Page::Performance, floating);
    h.click("jump-desktop");
    let wait = |ms| clock::advance(Duration::from_millis(ms));
    wait(500);
    let single = pixels(&mut h);
    state.edit_settings(|p| {
        p.tray = MeterIcon::All;
        p.live_icon = MeterIcon::Off;
    });
    h.frame();
    wait(75);
    let split = pixels(&mut h);
    assert!(split != single);
    let fading = icon_pixels(&mut h, "pref-live-icon-preview");
    state.edit_settings(|p| p.language = Language::Spanish);
    assert!(
        pixels(&mut h) == split,
        "localizing snapped the expanding tracks"
    );
    assert!(h.tooltip("pref-tray-preview").unwrap().contains("Memoria"));
    assert!(
        icon_pixels(&mut h, "pref-live-icon-preview") == fading,
        "localizing cut off the fade"
    );
    state.set_theme(ThemeChoice::Dark);
    h.frame();
    state.set_theme(ThemeChoice::Light);
    assert!(
        pixels(&mut h) == split,
        "theme switch reset the track widths"
    );
    assert!(
        icon_pixels(&mut h, "pref-live-icon-preview") == fading,
        "theme switch reset opacity"
    );
    wait(40);
    assert!(pixels(&mut h) != split);
    assert!(icon_pixels(&mut h, "pref-live-icon-preview") != fading);
    wait(250);
    let settled = pixels(&mut h);
    assert!(!h.visible("pref-live-icon-preview"));
    state.edit_settings(|p| p.language = Language::English);
    assert!(pixels(&mut h) == settled);
}
