//! Windows folder entries are local file references, never resolved targets.
use super::*;
use taskmanager_core::{language::Language, platform::parse::reports::windows_startup};

fn folder(language: Language) -> Harness {
    let state = AppState::new();
    state.start_demo();
    state.edit_settings(|s| s.language = language);
    let service = Arc::new(Delayed::default());
    state.set_services(service.clone());
    state.set_page(Page::StartupApps);
    let mut h = Harness::with_state(state);
    h.size = Size::new(800., 600.);
    let report = windows_startup(concat!(
        "Calendar.UrL\t\tC:\\Shared\\Calendar.UrL\tCommon Startup\n",
        "Portal.website\tMorgan\t\"C:\\My files\\portal.WEBSITE\"\tStartup\n",
        "Reader.AppRef-MS\tMorgan\tC:\\My files\\Reader.AppRef-MS\tStartup\n",
        "Music.LNK\tMorgan\tC:\\My files\\Music.LNK\tStartup\n",
        "Notes.exe\tMorgan\tC:\\My files\\Notes.exe\tStartup\n",
        "Archive.url.disabled\tMorgan\tC:\\My files\\Archive.url.disabled\tStartup\n",
        "Viewer.lnk\tMorgan\tC:\\Apps\\Viewer.exe\tUser Startup\n",
        "Report.url\tMorgan\tbrowser.exe C:\\Docs\\Report.url\tStartup\n",
        "Work.url\tMorgan\t\"C:\\Apps\\Browser.exe\" \"C:\\Docs\\Work.url\"\tStartup\n",
        "Task.url\tMorgan\tC:\\Personal\\Task.url\tHKCU\\Run"
    ))
    .unwrap();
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
    h.click("inventory-filter-2");
    assert!(h.label_text("inventory-count").starts_with("9 "));
    h
}

#[test]
fn startup_folder_links_keep_scope_and_never_treat_arguments_as_files() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _time = clock::scoped_virtual(None);
    for (language, labels, owner) in [
        (
            Language::English,
            ["Web link", "ClickOnce", "Shortcut", "Executable"],
            "Shared",
        ),
        (
            Language::Spanish,
            ["Enlace web", "ClickOnce", "Acceso directo", "Ejecutable"],
            "Compartido",
        ),
    ] {
        for (i, query) in labels.into_iter().enumerate() {
            let mut h = folder(language);
            h.click("inventory-search");
            h.app.on_text_input(query);
            h.frame();
            let count = h.label_text("inventory-count");
            assert!(
                count.starts_with(if i == 0 { "2 " } else { "1 " }),
                "{query}: {count}"
            );
            service_click(&mut h, agg_gui::MouseButton::Left, 55.);
            clock::advance(std::time::Duration::from_millis(300));
            h.frame();
            assert!(h.visible("startup-read-only") && !h.visible("startup-toggle"));
            let note = h.label_text("inventory-note");
            assert!(note.contains(query), "{query}: {note}");
            assert_eq!(h.property("inventory-note", "ellipsis_active"), "false");
            if i == 0 {
                assert_eq!(
                    h.label_text("startup-selection"),
                    format!("Calendar.UrL   ·   {owner}")
                );
                assert!(h
                    .label_text("startup-detail")
                    .starts_with(r"C:\Shared\Calendar.UrL"));
                if let Some(prefix) = std::env::var_os("TASKMANAGER_LINK_PREVIEW") {
                    h.click("inventory-search");
                    for _ in query.chars() {
                        h.app
                            .on_key_down(agg_gui::Key::Backspace, Default::default());
                    }
                    h.frame();
                    clock::advance(std::time::Duration::from_millis(300));
                    h.frame();
                    let mut fb = agg_gui::Framebuffer::new(800, 600);
                    h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
                    std::fs::write(
                        format!("{}-{language:?}.png", prefix.to_string_lossy()),
                        agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 800, 600)
                            .unwrap(),
                    )
                    .unwrap();
                }
            }
        }
    }
}
