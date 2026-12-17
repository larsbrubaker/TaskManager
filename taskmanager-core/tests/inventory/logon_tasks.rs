//! Keep the folder, executable and scope of similar Windows tasks distinct.
use super::*;
use taskmanager_core::{
    language::Language,
    platform::inventory::{StartupItem, StartupSource},
};

fn listing(language: Language) -> Harness {
    task_listing(language, false, false)
}

fn task_listing(language: Language, any: bool, multiple: bool) -> Harness {
    let state = AppState::new();
    state.start_demo();
    state.edit_settings(|s| s.language = language);
    let service = Arc::new(Delayed::default());
    state.set_services(service.clone());
    state.set_page(Page::StartupApps);
    let mut h = Harness::with_state(state);
    h.size = Size::new(800., 600.);
    let mut report = taskmanager_core::platform::parse::reports::windows_startup(
        "Notes\tMorgan\tNotes.exe\tHKCU\\Run\n",
    )
    .unwrap();
    for (path, editable) in [(r"\Studio\Sync", false), (r"\Office\Sync", true)] {
        report.rows.push(
            [
                "Sync",
                r"PC\Morgan",
                r"C:\Program Files\Example\Desktop\Media\Tools\Cloud Sync.exe",
                path,
            ]
            .map(str::to_owned),
        );
        report
            .startup_sources
            .as_mut()
            .unwrap()
            .push(StartupSource::LogonTask);
        report.startup.insert(
            path.into(),
            StartupItem {
                enabled: true,
                editable,
                revision: if editable { [5; 32] } else { [0; 32] },
            },
        );
    }
    let legacy = serde_json::to_value(&report).unwrap();
    assert!(legacy.get("startup_triggers").is_none());
    assert!(serde_json::from_value::<Report>(legacy)
        .unwrap()
        .startup_triggers
        .is_empty());
    if any {
        report.startup_any_sign_in.insert(1);
    } else {
        report.startup_triggers.insert(1, 3);
    }
    if multiple {
        report
            .startup_extra_programs
            .insert(1, vec![r"C:\Tools\Backup.exe".into()]);
    }
    let saved = serde_json::to_vec(&report).unwrap();
    let decoded: Report = serde_json::from_slice(&saved).unwrap();
    assert_eq!(
        decoded.startup_extra_programs,
        report.startup_extra_programs
    );
    assert_eq!(decoded.startup_triggers, report.startup_triggers);
    assert_eq!(decoded.startup_any_sign_in, report.startup_any_sign_in);
    assert!(decoded
        .startup
        .values()
        .all(|item| item.revision == [0; 32]));
    h.frame();
    h.click("status-record");
    service
        .0
        .lock()
        .unwrap()
        .take()
        .unwrap()
        .send(Ok(report))
        .unwrap();
    h.frame();
    h.click("inventory-filter-4");
    assert!(h.label_text("inventory-count").starts_with("2 "));
    h
}

#[test]
fn same_name_shows_the_task_folder_and_executable_separately_before_confirmation() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let mut h = listing(Language::English);
    service_click(&mut h, agg_gui::MouseButton::Left, 36.);
    assert!(h.visible("startup-apply"));
    assert_eq!(h.label_text("startup-detail"), r"\Office\Sync");
    assert!(h.label_text("startup-program").ends_with("Cloud Sync.exe"));
    assert!(
        h.rect("startup-program").x + h.rect("startup-program").width < h.rect("startup-detail").x
    );
}

#[test]
fn additional_triggers_are_searchable_and_read_only_after_filtering_and_replay() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    for (language, query, notice) in [
        (Language::English, "triggers", "Task Scheduler"),
        (
            Language::Spanish,
            "desencadenadores",
            "Programador de tareas",
        ),
    ] {
        let mut h = listing(language);
        h.click("inventory-search");
        h.app.on_text_input(query);
        h.frame();
        assert!(h.label_text("inventory-count").starts_with("1 "));
        service_click(&mut h, agg_gui::MouseButton::Left, 36.);
        clock::advance(std::time::Duration::from_millis(300));
        h.frame();
        assert!(!h.visible("startup-toggle") && !h.visible("startup-apply"));
        assert!(h
            .label_text("startup-read-only")
            .contains(&format!("3 {query}")));
        assert!(h.label_text("inventory-note").contains(notice));
        assert_eq!(h.property("inventory-note", "ellipsis_active"), "false");
        assert_eq!(h.label_text("startup-detail"), r"\Studio\Sync");
        if let Some(prefix) = std::env::var_os("TASKMANAGER_TRIGGERS_PREVIEW") {
            let mut fb = agg_gui::Framebuffer::new(800, 600);
            h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
            std::fs::write(
                format!("{}-{language:?}.png", prefix.to_string_lossy()),
                agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 800, 600).unwrap(),
            )
            .unwrap();
        }
        clock::advance(std::time::Duration::from_secs(1));
        h.state.tick_demo();
        h.frame();
        h.click("status-stop");
        assert!(h.state.replaying());
        h.click("inventory-search");
        h.app.on_text_input(query);
        h.frame();
        assert!(h.label_text("inventory-count").starts_with("1 "));
        service_click(&mut h, agg_gui::MouseButton::Left, 36.);
        assert_eq!(h.label_text("startup-detail"), r"\Studio\Sync");
        assert!(h
            .label_text("startup-read-only")
            .contains(&format!("3 {query}")));
        assert!(!h.visible("startup-toggle") && !h.visible("startup-apply"));
    }
}

#[test]
fn any_sign_in_preserves_the_running_account_and_scope_in_replay() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    for (language, scope, notice) in [
        (Language::English, "Any sign-in", "Any user"),
        (Language::Spanish, "Cualquier inicio", "Cualquier usuario"),
    ] {
        let mut h = task_listing(language, true, false);
        for replay in [false, true] {
            if replay {
                clock::advance(std::time::Duration::from_secs(1));
                h.state.tick_demo();
                h.frame();
                h.click("status-stop");
                assert!(h.state.replaying());
            }
            h.click("inventory-search");
            h.app.on_text_input(&scope.to_lowercase());
            h.frame();
            assert!(h.label_text("inventory-count").starts_with("1 "));
            service_click(&mut h, agg_gui::MouseButton::Left, 36.);
            clock::advance(std::time::Duration::from_millis(300));
            h.frame();
            assert!(h.label_text("startup-read-only").contains(scope));
            assert!(h.label_text("startup-selection").contains(r"PC\Morgan"));
            assert_eq!(h.label_text("startup-detail"), r"\Studio\Sync");
            assert!(!h.visible("startup-toggle") && !h.visible("startup-apply"));
            if !replay {
                assert!(h.label_text("inventory-note").contains(notice));
                assert_eq!(h.property("inventory-note", "ellipsis_active"), "false");
                if let Some(prefix) = std::env::var_os("TASKMANAGER_SIGN_IN_PREVIEW") {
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
fn multiple_programs_are_searchable_and_browsable_in_one_read_only_row() {
    use agg_gui::{Key, Modifiers};
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    for language in [Language::English, Language::Spanish] {
        let mut h = task_listing(language, true, true);
        for replay in [false, true] {
            if replay {
                clock::advance(std::time::Duration::from_secs(1));
                h.state.tick_demo();
                h.frame();
                h.click("status-stop");
                assert!(h.state.replaying());
            }
            h.click("inventory-search");
            h.app.on_text_input("backup.exe");
            h.frame();
            assert!(h.label_text("inventory-count").starts_with("1 "));
            service_click(&mut h, agg_gui::MouseButton::Left, 36.);
            clock::advance(std::time::Duration::from_millis(300));
            h.frame();
            assert_eq!(h.property("startup-programs", "options"), "2");
            assert_eq!(h.property("startup-programs", "selected"), "1");
            assert_eq!(h.label_text("startup-detail"), r"\Studio\Sync");
            assert!(h.label_text("startup-selection").contains(r"PC\Morgan"));
            assert!(!h.visible("startup-toggle") && !h.visible("startup-apply"));
            if !replay {
                if let Some(prefix) = std::env::var_os("TASKMANAGER_PROGRAMS_PREVIEW") {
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
            h.click("startup-programs");
            h.app.on_key_down(Key::ArrowUp, Modifiers::default());
            h.app.on_key_down(Key::Enter, Modifiers::default());
            h.frame();
            assert_eq!(h.property("startup-programs", "selected"), "0");
        }
    }
}
