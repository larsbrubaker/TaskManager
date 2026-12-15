//! Startup folder batch files retain their source, scope and read-only status.
use super::*;
use taskmanager_core::{language::Language, platform::parse::reports::windows_startup};

#[test]
fn batch_startup_is_searchable_without_misclassifying_commands_or_shortcuts() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _time = clock::scoped_virtual(None);
    for (lang, query, shared, note) in [
        (
            Language::English,
            "Batch file",
            "Shared",
            "Batch file in the Startup folder. Its enabled state is unknown.",
        ),
        (
            Language::Spanish,
            "Por lotes",
            "Compartido",
            "Archivo por lotes en la carpeta Inicio. Se desconoce si está habilitado.",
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
            "Calendar.CmD\t\tC:\\Shared\\Calendar.CmD\tCommon Startup\n",
            "Daily report.BAT\tMorgan\tC:\\Personal\\Daily report.BAT\tStartup\n",
            "Ignore.cmd.disabled\tMorgan\tC:\\Personal\\Ignore.cmd.disabled\tStartup\n",
            "Viewer.lnk\tMorgan\tC:\\Other\\Viewer.cmd\tUser Startup\n",
            "Tool.exe\tMorgan\tTool.exe Data.bat\tStartup\n",
            "Backup.cmd\tMorgan\tC:\\Tools\\Backup.cmd\tHKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run"
        )).unwrap();
        let saved = serde_json::to_string(&report).unwrap();
        service
            .0
            .lock()
            .unwrap()
            .take()
            .unwrap()
            .send(Ok(serde_json::from_str(&saved).unwrap()))
            .unwrap();
        h.frame();
        h.click("inventory-search");
        h.app.on_text_input(query);
        h.frame();
        assert!(
            h.label_text("inventory-count").starts_with("2 "),
            "{}",
            h.label_text("inventory-count")
        );
        h.click("inventory-filter-2");
        assert!(h.label_text("inventory-count").starts_with("2 "));
        service_click(&mut h, agg_gui::MouseButton::Left, 55.);
        clock::advance(std::time::Duration::from_secs(1));
        h.frame();
        assert_eq!(h.label_text("inventory-note"), note);
        assert_eq!(h.property("inventory-note", "ellipsis_active"), "false");
        assert_eq!(
            h.label_text("startup-selection"),
            format!("Calendar.CmD   ·   {shared}")
        );
        let location = if lang == Language::Spanish {
            "Carpeta Inicio compartida"
        } else {
            "Shared Startup folder"
        };
        assert_eq!(
            h.label_text("startup-detail"),
            format!(r"C:\Shared\Calendar.CmD   ·   {location}")
        );
        assert!(h.visible("startup-read-only"));
        assert!(!h.visible("startup-toggle"));
        if let Some(prefix) = std::env::var_os("TASKMANAGER_BATCH_PREVIEW") {
            let mut fb = agg_gui::Framebuffer::new(800, 600);
            h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
            std::fs::write(
                format!("{}-{lang:?}.png", prefix.to_string_lossy()),
                agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 800, 600).unwrap(),
            )
            .unwrap();
        }
        h.click("inventory-search");
        for _ in query.chars() {
            h.app
                .on_key_down(agg_gui::Key::Backspace, Default::default());
        }
        h.app.on_text_input(location);
        h.frame();
        assert!(h.label_text("inventory-count").starts_with("1 "));
    }
}
