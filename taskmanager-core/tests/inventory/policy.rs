//! Policy registrations stay read-only and searchable within the Registry filter.
use super::*;
use taskmanager_core::{language::Language, platform::parse::reports::windows_startup};

#[test]
fn policy_startup_shows_scope_and_never_offers_a_switch() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _time = clock::scoped_virtual(None);
    for (lang, query, shared, note) in [
        (
            Language::English,
            "Policy",
            "Shared",
            "Windows policy lists this program for sign-in.",
        ),
        (
            Language::Spanish,
            "Directiva",
            "Compartido",
            "Una directiva de Windows incluye este programa en el inicio de sesión.",
        ),
    ] {
        let state = AppState::new();
        state.start_demo();
        state.edit_settings(|s| s.language = lang);
        let service = Arc::new(Delayed::default());
        state.set_services(service.clone());
        state.set_page(Page::StartupApps);
        let mut h = Harness::with_state(state);
        h.size = Size::new(800., 600.);
        let report = windows_startup(concat!(
            "Calendar\t\tCal.exe\tHKLM\\Software\\Microsoft\\Windows\\CurrentVersion\\Policies\\Explorer\\RUN\n",
            "Mail\tMorgan\tMail.exe\tHKEY_USERS\\S-1-5-21-123\\Software\\Microsoft\\Windows\\CurrentVersion\\Policies\\Explorer\\Run\n",
            "Notes\tMorgan\tNotes.exe\tHKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run\n",
            "Tools\tMorgan\tTools.lnk\tStartup"
        )).unwrap();
        service
            .0
            .lock()
            .unwrap()
            .take()
            .unwrap()
            .send(Ok(report))
            .unwrap();
        h.frame();
        h.click("inventory-filter-1");
        assert!(h.label_text("inventory-count").starts_with("3 "));
        h.click("inventory-search");
        h.app.on_text_input(query);
        h.frame();
        assert!(h.label_text("inventory-count").starts_with("2 "));
        service_click(&mut h, agg_gui::MouseButton::Left, 55.);
        clock::advance(std::time::Duration::from_secs(1));
        h.frame();
        assert_eq!(h.label_text("inventory-note"), note);
        assert_eq!(
            h.label_text("startup-selection"),
            format!("Calendar   ·   {shared}")
        );
        assert!(h.visible("startup-read-only"));
        assert!(!h.visible("startup-toggle"));
        if let Some(prefix) = std::env::var_os("TASKMANAGER_POLICY_PREVIEW") {
            let mut fb = agg_gui::Framebuffer::new(800, 600);
            h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
            std::fs::write(
                format!("{}-{lang:?}.png", prefix.to_string_lossy()),
                agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 800, 600).unwrap(),
            )
            .unwrap();
        }
    }
}
