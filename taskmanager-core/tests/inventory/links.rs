//! Windows folder entries are local file references, never resolved targets.
use super::*;
use taskmanager_core::{language::Language, platform::parse::reports::windows_startup};

fn listing(language: Language, rows: &str) -> Harness {
    with_report(language, windows_startup(rows).unwrap())
}

fn with_report(language: Language, report: Report) -> Harness {
    let state = AppState::new();
    state.start_demo();
    state.edit_settings(|s| s.language = language);
    let service = Arc::new(Delayed::default());
    state.set_services(service.clone());
    state.set_page(Page::StartupApps);
    let mut h = Harness::with_state(state);
    h.size = Size::new(800., 600.);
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
    h
}

fn folder(language: Language) -> Harness {
    let h = listing(
        language,
        concat!(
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
        ),
    );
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

#[test]
fn startup_folder_scripts_are_searchable_by_format_without_opening_the_file() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _time = clock::scoped_virtual(None);
    let rows = concat!(
        "Audit report.VbS\t\tC:\\Shared\\Audit report.VbS\tCommon Startup\n",
        "Daily.Js\tMorgan\t\"C:\\My files\\Daily.JS\"\tStartup\n",
        "Jobs.wSf\tMorgan\t\\\\Server\\Team folder\\Jobs.wSf\tUser Startup\n",
        "Weekly.vBE\tMorgan\tC:\\Personal\\Weekly.vBE\tStartup\n",
        "Team.Jse\tMorgan\tC:\\Personal\\Team.Jse\tStartup\n",
        "Old.js.bak\tMorgan\tC:\\Personal\\Old.js.bak\tStartup\n",
        "Viewer.lnk\tMorgan\tC:\\Apps\\Viewer.vbs\tStartup\n",
        "Tools.vbs\tMorgan\tC:\\Apps\\Host.JS Docs\\Tools.vbs\tStartup\n",
        "Backup.js\tMorgan\tC:\\Personal\\Backup.js\tHKCU\\Run"
    );
    for (lang, query, note) in [
        (
            Language::English,
            "Windows script",
            "Windows script in the Startup folder. Its enabled state is unknown.",
        ),
        (
            Language::Spanish,
            "Script de Windows",
            "Script de Windows en la carpeta Inicio. Se desconoce si está habilitado.",
        ),
    ] {
        let mut h = listing(lang, rows);
        for (term, expected) in [
            (query, "5 "),
            ("VBScript", "2 "),
            ("JScript", "2 "),
            ("WSF", "1 "),
        ] {
            h.click("inventory-search");
            h.app.on_text_input(term);
            h.frame();
            let count = h.label_text("inventory-count");
            assert!(count.starts_with(expected), "{term} {count}");
            service_click(&mut h, agg_gui::MouseButton::Left, 55.);
            clock::advance(std::time::Duration::from_millis(300));
            h.frame();
            assert_eq!(h.label_text("inventory-note"), note);
            assert_eq!(h.property("inventory-note", "ellipsis_active"), "false");
            assert!(h.visible("startup-read-only") && !h.visible("startup-toggle"));
            assert!(h.label_text("startup-selection").starts_with(match term {
                "JScript" => "Daily.Js",
                "WSF" => "Jobs.wSf",
                _ => "Audit report.VbS",
            }));
            if term == query {
                if let Some(prefix) = std::env::var_os("TASKMANAGER_SCRIPT_PREVIEW") {
                    let mut fb = agg_gui::Framebuffer::new(800, 600);
                    h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
                    std::fs::write(
                        format!("{}-{lang:?}.png", prefix.to_string_lossy()),
                        agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 800, 600)
                            .unwrap(),
                    )
                    .unwrap();
                }
            }
            h.click("inventory-search");
            for _ in term.chars() {
                h.app
                    .on_key_down(agg_gui::Key::Backspace, Default::default());
            }
            h.frame();
        }
    }
}

#[test]
fn long_folder_selection_keeps_the_extension_and_scope_at_minimum_width() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _time = clock::scoped_virtual(None);
    let file = "Customer support workstation configuration and network drive inventory.VBS";
    let mut h = listing(
        Language::Spanish,
        &format!("{file}\t\tC:\\Shared\\{file}\tCommon Startup"),
    );
    service_click(&mut h, agg_gui::MouseButton::Left, 55.);
    clock::advance(std::time::Duration::from_millis(300));
    h.frame();
    let label = agg_gui::widget::find_widget_by_id(h.app.root(), "startup-selection")
        .unwrap()
        .as_any()
        .unwrap()
        .downcast_ref::<agg_gui::Label>()
        .unwrap();
    let shown = label.shown_text();
    assert!(
        shown.starts_with("Customer") && shown.ends_with(".VBS   ·   Compartido"),
        "{shown}"
    );
    assert_eq!(
        h.tooltip("startup-selection").unwrap(),
        format!("{file}   ·   Compartido")
    );
}

#[test]
fn copy_only_direct_startup_files_and_keep_the_full_path() {
    use agg_gui::clipboard;
    let _clip = clipboard::simulate();
    let _time = clock::scoped_virtual(None);
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    for (lang, status, confirmation) in [
        (Language::English, "Executable", "Path copied."),
        (Language::Spanish, "Ejecutable", "Ruta copiada."),
    ] {
        for (name, command, kind) in [
            (
                "Legacy.CoM",
                r#""C:\Shared tools\Legacy.COM""#,
                Some(status),
            ),
            ("Job.WsH", r"\\Server\Team files\Job.WsH", Some("WSH")),
            ("Viewer.lnk", r"C:\Tools\Viewer.exe", None),
            ("News.url", r"C:\Tools\Reader.JSE Docs\News.url", None),
            ("Old.com.txt", r"C:\Shared\Old.com.txt", None),
        ] {
            let mut h = listing(lang, &format!("{name}\t\t{command}\tCommon Startup"));
            if let Some(query) = kind {
                h.click("inventory-search");
                h.app.on_text_input(query);
                h.frame();
                assert!(h.label_text("inventory-count").starts_with("1 "), "{name}");
            }
            service_click(&mut h, agg_gui::MouseButton::Left, 55.);
            h.frame();
            assert!(h.visible("startup-read-only"));
            assert!(!h.visible("startup-toggle"));
            assert_eq!(h.visible("startup-copy-path"), kind.is_some(), "{command}");
            if kind.is_some() {
                h.click("startup-copy-path");
                assert_eq!(
                    clipboard::get_text().as_deref(),
                    Some(command.trim_matches('"'))
                );
                assert_eq!(h.label_text("inventory-note"), confirmation);
                assert_eq!(
                    h.tooltip("startup-copy-path").as_deref(),
                    Some(command.trim_matches('"'))
                );
                h.click("inventory-search");
                h.app
                    .on_key_down(agg_gui::Key::Backspace, Default::default());
                h.frame();
                assert_ne!(h.label_text("inventory-note"), confirmation);
            }
        }
    }
}

#[test]
fn resolved_startup_shortcut_preserves_both_file_and_command() {
    let _clip = agg_gui::clipboard::simulate();
    let _time = clock::scoped_virtual(None);
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let file = r"C:\Users\Morgan\Startup\Desk.lnk";
    let command = r#""C:\Programs\Desk.exe" --background"#;
    let report = windows_startup(&format!(
        "Desk\t\tOther.exe\tCommon Startup\nDesk\tMorgan\t{command}\tUser Startup"
    ))
    .unwrap();
    let mut json = serde_json::to_value(report).unwrap();
    assert!(json.get("startup_files").is_none());
    json["startup_files"] = serde_json::json!({"1":file});
    for lang in [Language::English, Language::Spanish] {
        let mut h = with_report(lang, serde_json::from_value(json.clone()).unwrap());
        h.click("inventory-search");
        h.app.on_text_input("Desk.lnk");
        h.frame();
        assert!(
            h.label_text("inventory-count").starts_with("1 "),
            "missing shortcut path"
        );
        service_click(&mut h, agg_gui::MouseButton::Left, 55.);
        let wait = |ms| clock::advance(std::time::Duration::from_millis(ms));
        wait(300);
        h.frame();
        assert!(h.label_text("startup-selection").starts_with("Desk.lnk"));
        assert!(h.label_text("startup-detail").starts_with(file));
        assert!(h
            .label_text("inventory-note")
            .contains(lang.text("Shortcut")));
        let heading = h.rect("startup-selection");
        let button = h.rect("startup-show-command");
        h.click("startup-show-command");
        wait(65);
        h.frame();
        assert!(h.label_text("startup-detail").starts_with(file));
        h.click("startup-show-command");
        wait(150);
        h.frame();
        assert!(h.label_text("startup-detail").starts_with(file));
        h.click("startup-show-command");
        wait(240);
        h.frame();
        assert!(h.label_text("startup-detail").starts_with(command));
        assert_eq!(h.rect("startup-selection"), heading);
        assert_eq!(h.rect("startup-show-command"), button);
        assert_eq!(h.tooltip("startup-copy-path").as_deref(), Some(file));
        if let Some(prefix) = std::env::var_os("TASKMANAGER_SHORTCUT_PREVIEW") {
            let mut fb = agg_gui::Framebuffer::new(800, 600);
            h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
            std::fs::write(
                format!("{}-{lang:?}.png", prefix.to_string_lossy()),
                agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 800, 600).unwrap(),
            )
            .unwrap();
        }
        h.click("startup-copy-path");
        assert_eq!(agg_gui::clipboard::get_text().as_deref(), Some(file));
        h.state
            .edit_settings(|s| s.motion = taskmanager_core::settings::Motion::Off);
        h.frame();
        h.click("startup-show-command");
        assert!(h.label_text("startup-detail").starts_with(file));
    }
}
