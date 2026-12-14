//! Drive live settings, including an open popup while the sampler advances.
mod common;
use agg_gui::{clock, ui_thread, Key, Modifiers, Size};
use common::Harness;
use std::time::Duration;
use taskmanager_core::{
    format::TemperatureUnit,
    settings::{Settings, SettingsStore, Span},
    AppState, Page, ThemeChoice,
};

fn settings() -> Harness {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.start_demo();
    state.set_page(Page::Settings);
    let mut h = Harness::with_state(state);
    h.size = Size::new(1100., 700.);
    h.frame();
    h
}

#[test]
fn settings_remain_interactive_across_live_samples() {
    let _t = clock::scoped_virtual(None);
    let mut h = settings();
    assert_eq!(h.label_text("settings-preview-range"), "60 samples");
    h.click("pref-smooth");
    assert!(!h.state.settings().smooth);
    h.click("pref-temperature");
    clock::advance(Duration::from_secs(1));
    h.state.tick_demo();
    h.frame();
    h.app.on_key_down(Key::ArrowDown, Modifiers::default());
    h.app.on_key_down(Key::Enter, Modifiers::default());
    h.frame();
    assert_eq!(h.state.settings().temperature, TemperatureUnit::Fahrenheit);
    h.state.set_page(Page::Recorder);
    h.frame();
    assert!(h.label_text("flight-value-4").ends_with("°F"));
    h.state.set_page(Page::Settings);
    h.frame();
    h.click("pref-theme");
    for _ in 0..2 {
        h.app.on_key_down(Key::ArrowDown, Modifiers::default());
    }
    h.app.on_key_down(Key::Enter, Modifiers::default());
    h.frame();
    assert_eq!(h.state.theme(), ThemeChoice::Dark);
    assert!(!h.state.settings().smooth);
}

struct FailingStore;
impl SettingsStore for FailingStore {
    fn load(&self) -> Result<Option<String>, String> {
        Ok(Some("bad data".into()))
    }
    fn save(&self, _: &str) -> Result<(), String> {
        Err("read only".into())
    }
}
#[test]
fn unavailable_persistence_keeps_working_in_memory() {
    let _t = clock::scoped_virtual(None);
    let mut h = settings();
    h.state.load_settings(Box::new(FailingStore), None);
    h.frame();
    assert_eq!(h.state.settings(), Settings::default());
    assert!(h.label_text("settings-error").contains("read"));
    h.state.edit_settings(|p| {
        p.compress = true;
        p.span = Span::Double;
    });
    h.frame();
    assert!(h.label_text("settings-error").contains("read only"));
    assert_eq!(
        h.label_text("settings-preview-range"),
        "120 columns · compressed"
    );
}

#[test]
fn lower_preferences_scroll_into_view_and_apply() {
    let _t = clock::scoped_virtual(None);
    let mut h = settings();
    h.app.on_mouse_wheel(600., 440., -1200.);
    clock::advance(Duration::from_secs(1));
    h.frame();
    let toggle = h.rect("pref-per-core");
    assert!(toggle.y > 36. && toggle.y < 630., "{toggle:?}");
    h.click("pref-per-core");
    assert!(h.state.settings().per_core);
}

#[test]
fn floating_settings_preserves_the_active_page() {
    let _t = clock::scoped_virtual(None);
    let mut h = settings();
    h.app.on_mouse_wheel(590., 440., -1200.);
    clock::advance(Duration::from_secs(1));
    h.frame();
    h.click("pref-floating");
    assert!(h.state.settings().floating_settings);
    h.state.set_page(Page::Recorder);
    h.frame();
    h.click("settings-button");
    clock::advance(Duration::from_millis(400));
    h.frame();
    assert_eq!(h.state.page(), Page::Recorder);
    h.click("pref-smooth");
    assert!(!h.state.settings().smooth);
    h.click("settings-button");
    clock::advance(Duration::from_millis(400));
    h.frame();
    assert_eq!(h.label_text("flight-mode"), "LIVE");
}

#[test]
fn editing_preferences_does_not_replay_a_settled_sample() {
    fn moving(w: &dyn agg_gui::Widget) -> usize {
        usize::from(
            w.type_name() == "TraceGraph" && (w.needs_draw() || w.next_draw_deadline().is_some()),
        ) + w
            .children()
            .iter()
            .map(|child| moving(child.as_ref()))
            .sum::<usize>()
    }
    let _t = clock::scoped_virtual(None);
    let mut h = settings();
    clock::advance(Duration::from_secs(1));
    h.state.tick_demo();
    h.frame();
    assert_eq!(moving(h.app.root()), 1);
    clock::advance(Duration::from_millis(400));
    h.frame();
    assert_eq!(moving(h.app.root()), 0);
    h.state.edit_settings(|p| p.dashed = true);
    h.frame();
    assert_eq!(moving(h.app.root()), 0);
}

#[test]
fn display_choices_preview_and_round_trip_with_legacy_defaults() {
    use taskmanager_core::settings::{DisplayFont, Spacing};
    let _t = clock::scoped_virtual(None);
    let mut h = settings();
    for (id, steps) in [("pref-font", 1), ("pref-spacing", 3)] {
        h.click(id);
        for _ in 0..steps {
            h.app.on_key_down(Key::ArrowDown, Modifiers::default());
        }
        h.app.on_key_down(Key::Enter, Modifiers::default());
        h.frame();
    }
    let prefs = h.state.settings();
    assert_eq!(prefs.display_font, DisplayFont::CascadiaCode);
    assert_eq!(prefs.spacing, Spacing::Px8);
    assert_eq!(
        h.label_text("settings-preview-range"),
        "Up to 60 samples · 8 px"
    );
    let json = serde_json::to_string(&prefs).expect("save preferences");
    assert_eq!(
        serde_json::from_str::<Settings>(&json).expect("restore"),
        prefs
    );
    let old: Settings = serde_json::from_str(r#"{"span":"Quad"}"#).expect("old profile");
    assert_eq!(old.display_font, DisplayFont::NotoSans);
    assert_eq!(old.spacing, Spacing::Fit);
    assert_eq!(old.history_label(), "240 samples");
}

#[test]
fn desktop_controls_are_opt_in_and_preview_the_live_meter() {
    use taskmanager_core::settings::MeterIcon;
    let _time = clock::scoped_virtual(None);
    let mut h = settings();
    assert!(!h.visible("pref-tray"));
    h.state.enable_desktop(None);
    h.state.set_page(Page::Summary);
    h.frame();
    h.state.set_page(Page::Settings);
    h.frame();
    h.app.on_mouse_wheel(600., 440., -2000.);
    clock::advance(Duration::from_secs(1));
    h.frame();
    assert!(!h.visible("pref-tray-preview"));
    assert_eq!(h.state.settings().tray, MeterIcon::Off);
    assert!(!h.state.settings().global_shortcut);
    assert!(!h.state.settings().hide_on_close);
    for (id, steps) in [("pref-tray", 3), ("pref-live-icon", 1)] {
        let r = h.rect(id);
        assert!(r.y > 36. && r.y < 630., "{id} {r:?}");
        assert!(r.x > 775., "{id} must leave room for its label {r:?}");
        h.click(id);
        clock::advance(Duration::from_secs(1));
        h.state.tick_demo();
        h.frame();
        for _ in 0..steps {
            h.app.on_key_down(Key::ArrowDown, Modifiers::default());
        }
        h.app.on_key_down(Key::Enter, Modifiers::default());
        h.frame();
        assert!(h.visible(&format!("{id}-preview")));
    }
    h.click("pref-shortcut");
    h.click("pref-hide");
    h.click("pref-quit");
    assert!(h.state.take_quit_request());
    assert!(!h.state.take_quit_request());
    let prefs = h.state.settings();
    assert!(prefs.hide_on_close && prefs.global_shortcut);
    assert_eq!(prefs.live_icon, MeterIcon::Cpu);
    assert_eq!(prefs.tray, MeterIcon::Both);
    h.state.set_desktop_notice(Some("Shortcut in use".into()));
    h.frame();
    assert_eq!(h.label_text("settings-error"), "Shortcut in use");
    h.state.set_desktop_notice(None);
    h.frame();
    assert!(!h.visible("settings-error"));
    h.state.show_summary();
    h.frame();
    assert_eq!(h.state.page(), Page::Summary);
    h.state.show_settings();
    h.frame();
    assert_eq!(h.state.page(), Page::Settings);
}

#[test]
fn indicators_follow_the_live_host_during_replay() {
    use std::sync::Arc;
    use taskmanager_core::{MachineInfo, Reading, Snapshot};
    let _t = clock::scoped_virtual(None);
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.start_native(Arc::new(MachineInfo::default()));
    state.set_page(Page::Recorder);
    let mut h = Harness::with_state(state.clone());
    let ingest = |generation, pct| {
        let mut s = Snapshot::new(clock::now());
        s.generation = generation;
        s.cpu.total_pct = Reading::Value(pct);
        s.memory.total = Reading::Value(400);
        s.memory.used = Reading::Value(100);
        state.ingest(Arc::new(s));
    };
    ingest(1, 15.);
    h.frame();
    h.click("flight-record");
    clock::advance(Duration::from_secs(1));
    ingest(2, 26.);
    h.frame();
    h.click("flight-record");
    assert!(state.replaying());
    let frozen = h.label_text("flight-value-0");
    clock::advance(Duration::from_secs(1));
    ingest(3, 91.);
    h.frame();
    assert_eq!(h.label_text("flight-value-0"), frozen);
    assert_eq!(state.desktop_readings().cpu, Some(91));
    assert_eq!(state.desktop_readings().memory, Some(25));
}

#[test]
fn switch_language_live_in_both_directions() {
    use taskmanager_core::language::Language;
    let _t = clock::scoped_virtual(None);
    let mut h = settings();
    assert_eq!(h.label_text("language-label"), "Language");
    h.click("pref-language");
    h.app.on_key_down(Key::ArrowDown, Modifiers::default());
    h.app.on_key_down(Key::Enter, Modifiers::default());
    h.frame();
    assert_eq!(h.state.settings().language, Language::Spanish);
    assert_eq!(h.label_text("language-label"), "Idioma");
    assert_eq!(h.label_text("page-title"), "Ajustes");
    assert_eq!(h.label_text("settings-preview-range"), "60 muestras");
    assert!(h.label_text("status-text").contains("procesos"));
    assert_eq!(h.property("settings-button", "label"), "Ajustes");
    assert_eq!(h.property("status-record", "label"), "Grabar");
    for p in Page::ALL {
        h.state.set_page(p);
        h.frame();
        let title = h.label_text("page-title");
        if title != "Apple Silicon" {
            assert_ne!(title, p.title(h.state.processor_brand()));
        }
    }
    h.state.set_page(Page::Settings);
    h.frame();
    h.click("pref-language");
    h.app.on_key_down(Key::ArrowUp, Modifiers::default());
    h.app.on_key_down(Key::Enter, Modifiers::default());
    h.frame();
    assert_eq!(h.label_text("page-title"), "Settings");
    assert_eq!(h.state.settings().language, Language::English);
}

#[test]
fn floating_language_change_keeps_window_and_recording_open() {
    let _t = clock::scoped_virtual(None);
    let mut h = settings();
    h.state.edit_settings(|p| p.floating_settings = true);
    h.state.set_page(Page::Recorder);
    h.frame();
    h.click("flight-record");
    h.click("settings-button");
    clock::advance(Duration::from_millis(400));
    h.frame();
    h.click("pref-language");
    h.app.on_key_down(Key::ArrowDown, Modifiers::default());
    h.app.on_key_down(Key::Enter, Modifiers::default());
    h.frame();
    assert_eq!(h.label_text("language-label"), "Idioma");
    assert_eq!(h.label_text("page-title"), "Grabadora de actividad");
    assert_eq!(h.state.page(), Page::Recorder);
    h.click("settings-button");
    clock::advance(Duration::from_millis(400));
    h.frame();
    assert_eq!(h.label_text("flight-mode"), "GRABANDO");
}

#[test]
fn section_navigation_is_interruptible_and_keeps_controls_mounted() {
    let _time = clock::scoped_virtual(None);
    let mut h = settings();
    h.mark("pref-smooth");
    let start = h.rect("pref-smooth").y;
    let bar = h.rect("jump-window");
    h.click("jump-window");
    clock::advance(Duration::from_millis(65));
    h.frame();
    let mid = h.rect("pref-smooth").y;
    assert!(mid > start + 40.);
    h.click("jump-appearance");
    clock::advance(Duration::from_millis(50));
    h.frame();
    let returning = h.rect("pref-smooth").y;
    assert!(returning > start && returning < mid);
    clock::advance(Duration::from_millis(500));
    h.frame();
    assert_eq!(h.rect("pref-smooth").y, start);
    assert_eq!(h.rect("jump-window"), bar);
    assert!(h.is_marked("pref-smooth"));
    h.click("jump-graphs");
    clock::advance(Duration::from_millis(400));
    h.frame();
    assert!(h.rect("settings-preview-range").y < bar.y);
    assert!(h.rect("pref-span").y > 36.);
    h.click("jump-appearance");
    clock::advance(Duration::from_millis(50));
    h.frame();
    h.app.on_mouse_wheel(580., 440., -160.);
    h.frame();
    let wheel = h.rect("pref-smooth").y;
    clock::advance(Duration::from_millis(500));
    h.frame();
    assert!(h.rect("pref-smooth").y >= wheel - 1.);
}

#[test]
fn motion_off_jumps_immediately_and_only_shows_available_groups() {
    let _time = clock::scoped_virtual(None);
    let mut h = settings();
    h.state
        .edit_settings(|p| p.motion = taskmanager_core::settings::Motion::Off);
    h.frame();
    assert!(!h.visible("jump-desktop"));
    assert!(!h.visible("jump-updates"));
    h.click("jump-window");
    let r = h.rect("pref-floating");
    assert!(r.y > 36. && r.y < h.rect("jump-window").y);
    h.click("pref-floating");
    assert!(h.state.settings().floating_settings);
    h.state.set_page(Page::Summary);
    h.frame();
    h.click("settings-button");
    clock::advance(Duration::from_millis(400));
    h.frame();
    h.click("jump-processes");
    h.click("pref-per-core");
    assert!(h.state.settings().per_core);
    assert_eq!(h.state.page(), Page::Summary);
}

#[test]
fn narrow_floating_sections_keep_their_names_and_live_content() {
    let _time = clock::scoped_virtual(None);
    let mut h = settings();
    h.state.enable_desktop(None);
    h.state.enable_updates(|| Err("Offline".into()), |_| Ok(()));
    h.state.edit_settings(|p| {
        p.floating_settings = true;
        p.tray = taskmanager_core::settings::MeterIcon::All;
        p.live_icon = taskmanager_core::settings::MeterIcon::GpuMemory;
        p.language = taskmanager_core::language::Language::Spanish;
        p.theme = ThemeChoice::Dark;
    });
    h.state.set_page(Page::Summary);
    h.frame();
    h.click("settings-button");
    clock::advance(Duration::from_millis(500));
    h.frame();
    let w = agg_gui::widget::find_widget_by_type(h.app.root(), "Window")
        .unwrap()
        .bounds();
    let (x, y) = (w.x + w.width - 2., 700. - w.y - w.height / 2.);
    h.app.on_mouse_move(x, y);
    h.app
        .on_mouse_down(x, y, agg_gui::MouseButton::Left, Default::default());
    h.app.on_mouse_move(x - 180., y);
    h.app
        .on_mouse_up(x - 180., y, agg_gui::MouseButton::Left, Default::default());
    h.frame();
    assert!(
        agg_gui::widget::find_widget_by_type(h.app.root(), "Window")
            .unwrap()
            .bounds()
            .width
            <= 562.
    );
    assert_eq!(h.tooltip("jump-graphs").as_deref(), Some("Gráficos"));
    let render = |h: &mut Harness| {
        let mut fb = agg_gui::Framebuffer::new(1100, 700);
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        fb.pixels_flipped()
    };
    let before = render(&mut h);
    h.click("jump-graphs");
    clock::advance(Duration::from_millis(400));
    h.frame();
    assert!(h.label_text("settings-cpu").contains("No disponible"));
    for _ in 0..20 {
        clock::advance(Duration::from_secs(1));
        h.state.tick_demo();
    }
    h.frame();
    assert!(h.label_text("settings-kernel").starts_with("Núcleo"));
    assert!(h.label_text("settings-cpu").contains('%'));
    h.app.on_mouse_move(0., 0.);
    h.frame();
    let after = render(&mut h);
    let r = h.rect("jump-graphs");
    let index = (((700. - r.y - 2.) as usize) * 1100 + (r.x + 5.) as usize) * 4;
    assert_ne!(
        before[index..index + 4],
        after[index..index + 4],
        "section highlight should repaint"
    );
    if let Some(path) = std::env::var_os("TM_NARROW_PREVIEW") {
        std::fs::write(
            path,
            agg_gui::screenshot::encode_png_rgba(&after, 1100, 700).unwrap(),
        )
        .unwrap();
    }
    h.click("preview-memory");
    clock::advance(Duration::from_millis(400));
    h.frame();
    assert!(h.label_text("settings-memory").starts_with("Memoria"));
    let memory = h.rect("settings-memory");
    assert!(memory.x + memory.width < h.rect("settings-preview-range").x);
    h.click("preview-network");
    clock::advance(Duration::from_millis(400));
    h.frame();
    assert!(h.label_text("settings-receive").starts_with("Recepción"));
    assert!(h.label_text("settings-send").starts_with("Envío"));
    let picker = h.rect("preview-device");
    assert!(
        picker.width > 90. && picker.x + picker.width < h.rect("preview-cpu").x,
        "{picker:?}"
    );
    if let Some(path) = std::env::var_os("TM_NARROW_PICKER") {
        std::fs::write(
            path,
            agg_gui::screenshot::encode_png_rgba(&render(&mut h), 1100, 700).unwrap(),
        )
        .unwrap();
    }
    let send = h.rect("settings-send");
    let range = h.rect("settings-preview-range");
    assert!(send.x + send.width < range.x && range.width > 100.);
    assert_eq!(h.state.page(), Page::Summary);
    h.click("jump-desktop");
    clock::advance(Duration::from_millis(400));
    h.frame();
    assert!(h.label_text("desktop-gpu").ends_with('%'));
    assert!(h.tooltip("pref-tray-preview").unwrap().contains("Memoria"));
    if let Some(path) = std::env::var_os("TM_NARROW_DESKTOP") {
        std::fs::write(
            path,
            agg_gui::screenshot::encode_png_rgba(&render(&mut h), 1100, 700).unwrap(),
        )
        .unwrap();
    }
    h.click("jump-updates");
    clock::advance(Duration::from_millis(400));
    h.frame();
    h.click("pref-auto-update");
    assert!(h.state.settings().check_at_launch);
}

#[test]
fn settings_fit_a_narrow_browser_with_the_sidebar_open() {
    let _time = clock::scoped_virtual(None);
    let mut h = settings();
    h.size = Size::new(860., 700.);
    h.frame();
    for id in ["pref-language", "pref-motion", "pref-smooth", "jump-about"] {
        let r = h.rect(id);
        assert!(r.x >= 240. && r.x + r.width <= h.size.width, "{id} {r:?}");
    }
    h.click("pref-smooth");
    assert!(!h.state.settings().smooth);
}

#[test]
fn storage_notice_follows_language_and_clears_after_successful_reload() {
    struct Store(bool);
    impl SettingsStore for Store {
        fn load(&self) -> Result<Option<String>, String> {
            if self.0 {
                Ok(None)
            } else {
                Err("Browser storage unavailable".into())
            }
        }
        fn save(&self, _: &str) -> Result<(), String> {
            Err("Browser storage unavailable".into())
        }
    }
    let mut h = settings();
    h.state.load_settings(Box::new(Store(false)), None);
    h.frame();
    let message = h.rect("settings-error");
    assert!(
        message.x >= 300. && message.x + message.width <= 1050.,
        "{message:?}"
    );
    h.state
        .edit_settings(|p| p.language = taskmanager_core::language::Language::Spanish);
    h.frame();
    assert!(h.label_text("settings-error").contains("navegador"));
    h.state.load_settings(Box::new(Store(true)), None);
    h.frame();
    assert!(!h.visible("settings-error"));
}

#[test]
fn settings_keep_the_scroll_and_animation_across_appearance_changes() {
    let _clock = clock::scoped_virtual(None);
    for floating in [false, true] {
        let mut h = settings();
        if floating {
            h.state.edit_settings(|p| p.floating_settings = true);
            h.state.set_page(Page::Summary);
            h.frame();
            h.click("settings-button");
            clock::advance(Duration::from_millis(400));
            h.frame();
        }
        let top = h.rect("pref-smooth").y;
        h.click("jump-graphs");
        clock::advance(Duration::from_millis(100));
        h.frame();
        let moving = h.rect("pref-smooth").y;
        assert!(moving > top);
        h.state.toggle_theme();
        h.frame();
        assert_eq!(h.rect("pref-smooth").y, moving);
        clock::advance(Duration::from_millis(400));
        h.frame();
        let settled = h.rect("pref-smooth").y;
        assert!(settled > moving);
        h.state
            .edit_settings(|p| p.language = taskmanager_core::language::Language::Spanish);
        h.frame();
        assert_eq!(h.rect("pref-smooth").y, settled);
        assert_eq!(h.tooltip("jump-graphs").as_deref(), Some("Gráficos"));
        h.click("pref-smooth");
        assert!(!h.state.settings().smooth);
    }
}

#[test]
fn about_remains_in_view_when_the_window_shrinks() {
    let _clock = clock::scoped_virtual(None);
    let mut h = settings();
    h.click("jump-about");
    clock::advance(Duration::from_millis(500));
    h.frame();
    let before = h.rect("pref-floating").y;
    h.size.height -= 210.;
    h.frame();
    h.frame();
    assert_eq!(h.rect("pref-floating").y, before);
}

#[test]
fn preview_legend_leaves_room_for_readings_and_history() {
    let _time = clock::scoped_virtual(None);
    let mut h = settings();
    for colored in [true, false] {
        h.state.edit_settings(|p| {
            p.colored = colored;
            p.compress = !colored;
        });
        h.frame();
        let cpu = h.rect("settings-cpu");
        let kernel = h.rect("settings-kernel");
        let range = h.rect("settings-preview-range");
        assert!(cpu.x + cpu.width < kernel.x && kernel.x + kernel.width < range.x);
        assert!(range.width > 120. && range.x + range.width <= h.size.width);
    }
}

#[test]
fn floating_panel_fades_at_the_selected_rate_and_reverses_from_the_last_frame() {
    use agg_gui::{Framebuffer, GfxCtx};
    use taskmanager_core::settings::Motion;
    let _clock = clock::scoped_virtual(None);
    let mut h = settings();
    h.state.set_page(Page::Recorder);
    h.state.edit_settings(|p| {
        p.floating_settings = true;
        p.motion = Motion::Fps30;
    });
    clock::advance(Duration::from_secs(1));
    h.frame();
    // Compare a patch of the title bar over the same settled page.
    let patch = |h: &mut Harness| {
        h.app.layout(h.size);
        let mut fb = Framebuffer::new(1100, 700);
        h.app.paint(&mut GfxCtx::new(&mut fb));
        let pixels = fb.pixels_flipped();
        (68..90)
            .flat_map(|y| {
                let start = (y * 1100 + 300) * 4;
                pixels[start..start + 1200].iter().copied()
            })
            .collect::<Vec<_>>()
    };
    let hidden = patch(&mut h);
    h.state.show_settings();
    assert!(patch(&mut h) == hidden, "opening should start transparent");
    clock::advance(Duration::from_millis(22));
    assert!(patch(&mut h) == hidden, "30 Hz must hold its first frame");
    clock::advance(Duration::from_millis(18));
    let opening = patch(&mut h);
    assert!(opening != hidden);
    h.state.open_settings();
    assert!(
        patch(&mut h) == opening,
        "dismissal must begin at the current opacity"
    );
    clock::advance(Duration::from_millis(40));
    let closing = patch(&mut h);
    assert!(closing != opening && closing != hidden);
    h.state.show_settings();
    assert!(patch(&mut h) == closing);
    h.state.edit_settings(|p| p.motion = Motion::Off);
    let shown = patch(&mut h);
    assert!(shown != opening && shown != closing && shown != hidden);
    clock::advance(Duration::from_secs(1));
    assert!(patch(&mut h) == shown);
    h.state.open_settings();
    assert!(
        patch(&mut h) == hidden,
        "reduced motion must dismiss in one frame"
    );
    assert_eq!(h.state.page(), Page::Recorder);
}

#[test]
fn live_preview_switches_resources_without_changing_the_dashboard_or_controls() {
    let _time = clock::scoped_virtual(None);
    let mut h = settings();
    clock::advance(Duration::from_secs(1));
    h.state.tick_demo();
    h.frame();
    h.click("jump-graphs");
    clock::advance(Duration::from_millis(500));
    h.frame();
    h.mark("pref-smooth");
    let position = h.rect("pref-span");
    let device = h.state.device();
    h.click("preview-disk");
    clock::advance(Duration::from_millis(300));
    h.frame();
    let read = h.label_text("settings-read");
    assert!(read.starts_with("Read") && read.ends_with("/sec"), "{read}");
    assert!(h.label_text("settings-write").ends_with("/sec"));
    h.click("pref-compress");
    assert!(h
        .label_text("settings-preview-range")
        .contains("compressed"));
    clock::advance(Duration::from_secs(1));
    h.state.tick_demo();
    h.frame();
    assert_ne!(read, h.label_text("settings-read"));
    h.click("preview-network");
    clock::advance(Duration::from_millis(70));
    h.frame();
    h.click("preview-cpu");
    clock::advance(Duration::from_millis(50));
    h.frame();
    h.click("preview-network");
    clock::advance(Duration::from_millis(300));
    h.frame();
    assert!(h.label_text("settings-receive").ends_with("/sec"));
    assert!(h.label_text("settings-send").ends_with("/sec"));
    assert!(!h.visible("settings-cpu"));
    assert_eq!(h.state.device(), device);
    assert!(h.is_marked("pref-smooth"));
    assert_eq!(h.rect("pref-span"), position);
    h.state.edit_settings(|p| {
        p.motion = taskmanager_core::settings::Motion::Off;
        p.language = taskmanager_core::language::Language::Spanish;
    });
    h.frame();
    assert!(h.label_text("settings-receive").starts_with("Recepción"));
    h.click("preview-disk");
    assert!(h.label_text("settings-read").starts_with("Lectura"));
    assert!(!h.visible("settings-receive"));
    h.state
        .start_native(std::sync::Arc::new(taskmanager_core::MachineInfo::default()));
    h.frame();
    assert!(!h.visible("preview-disk") && !h.visible("preview-network"));
    assert!(h.visible("settings-cpu"));
}

#[test]
fn preview_never_superimposes_percent_and_byte_labels() {
    let _time = clock::scoped_virtual(None);
    let mut h = settings();
    h.click("jump-graphs");
    clock::advance(Duration::from_millis(400));
    h.frame();
    h.click("preview-network");
    for _ in 0..16 {
        clock::advance(Duration::from_millis(16));
        h.frame();
        assert_ne!(h.visible("settings-cpu"), h.visible("settings-receive"));
    }
    assert!(h.visible("settings-receive"));
}

#[test]
fn memory_preview_uses_the_summary_reading_and_survives_theme_changes() {
    use taskmanager_core::format::format_bytes;
    let _time = clock::scoped_virtual(None);
    let mut h = settings();
    clock::advance(Duration::from_secs(1));
    h.state.tick_demo();
    h.frame();
    h.click("jump-graphs");
    clock::advance(Duration::from_millis(500));
    h.frame();
    h.mark("pref-smooth");
    h.click("preview-memory");
    clock::advance(Duration::from_millis(300));
    h.frame();
    let data = h.state.telemetry().unwrap();
    let ram = &data.latest().unwrap().memory;
    let expected = format!(
        "{} / {}",
        format_bytes(*ram.used.value().unwrap()),
        format_bytes(*ram.total.value().unwrap())
    );
    drop(data);
    assert_eq!(
        h.label_text("settings-memory"),
        format!("Memory  {expected}")
    );
    assert!(!h.visible("settings-cpu"));
    assert!(h.is_marked("pref-smooth"));
    h.state.edit_settings(|p| {
        p.theme = ThemeChoice::Dark;
        p.language = taskmanager_core::language::Language::Spanish;
        p.motion = taskmanager_core::settings::Motion::Off;
    });
    h.frame();
    assert_eq!(
        h.label_text("settings-memory"),
        format!("Memoria  {expected}")
    );
    h.click("preview-network");
    assert!(!h.visible("settings-memory"));
    h.click("preview-memory");
    assert!(!h.visible("settings-send"));
    h.state.start_native(Default::default());
    h.frame();
    assert!(!h.visible("preview-memory"));
    assert!(h.visible("settings-cpu"));
}

#[path = "settings/temperature.rs"]
mod temperature;
