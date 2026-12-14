use super::*;
use taskmanager_core::{Reading, Snapshot};

#[test]
fn preview_temperature_follows_the_menu_and_matches_summary() {
    let _time = clock::scoped_virtual(None);
    let mut h = settings();
    clock::advance(Duration::from_secs(1));
    h.state.tick_demo();
    h.frame();
    let celsius = h.label_text("settings-temperature");
    assert!(celsius.ends_with("°C"));
    h.click("pref-temperature");
    h.app.on_key_down(Key::ArrowDown, Modifiers::default());
    h.app.on_key_down(Key::Enter, Modifiers::default());
    h.frame();
    let fahrenheit = h.label_text("settings-temperature");
    assert!(fahrenheit.ends_with("°F"));
    h.state.set_page(Page::Summary);
    h.frame();
    assert_eq!(fahrenheit, h.label_text("summary-temperature"));
}

#[test]
fn preview_omits_missing_sensors_and_preserves_gaps_in_history() {
    let _time = clock::scoped_virtual(None);
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.start_native(Default::default());
    state.set_page(Page::Settings);
    let mut h = Harness::with_state(state);
    h.size = Size::new(860., 700.);
    h.state.edit_settings(|p| {
        p.colored = false;
        p.language = taskmanager_core::language::Language::Spanish;
        p.display_font = taskmanager_core::settings::DisplayFont::CascadiaCode;
    });
    for (i, temp) in [
        Reading::Unsupported,
        Reading::Value(51.),
        Reading::Unavailable,
    ]
    .into_iter()
    .enumerate()
    {
        clock::advance(Duration::from_secs(1));
        let mut s = Snapshot::new(clock::now());
        s.generation = i as u64 + 1;
        s.cpu.total_pct = Reading::Value(100.);
        s.cpu.kernel_pct = Reading::Value(50.);
        s.cpu.temperature_c = temp;
        h.state.ingest(s.into());
        h.frame();
        if i == 0 {
            assert!(!h.visible("settings-temperature"));
        } else {
            assert_eq!(
                h.label_text("settings-temperature"),
                if i == 1 { "51.0 °C" } else { "No disponible" }
            );
            let r = h.rect("settings-temperature");
            let range = h.rect("settings-preview-range");
            assert!(r.x + r.width < range.x && range.width > 50.);
        }
    }
}
