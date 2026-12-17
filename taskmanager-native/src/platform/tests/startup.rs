//! Read-only, opt-in check against the host's actual startup definitions.
//! Only clicks summary cards and the filter menu. No paths or names are logged.
use super::ui::{click, frame, text};
use super::*;
use agg_gui::{widget::find_widget_by_id, App, Framebuffer, Key};
use taskmanager_core::{
    build_app, install_theme_and_fonts, platform::inventory::Request, AppState, Page,
};

#[test]
fn live_startup_filters_match_host_definitions() {
    if std::env::var_os("TASKMANAGER_CHECK_STARTUP").is_none() {
        return;
    }
    agg_gui::ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let report = inventory::read(Request::Startup).unwrap();
    let total = report.rows.len();
    let known = report.startup.len();
    let enabled = report.startup.values().filter(|item| item.enabled).count();
    let editable = report.startup.values().filter(|item| item.editable).count();
    assert_eq!(report.startup_sources.is_some(), cfg!(windows));
    let ready = if report.startup_sources.is_some() {
        "Registry"
    } else {
        assert!(known > 0 && known <= total);
        "startup-enabled"
    };
    let (_, services) = native_platform();
    let state = AppState::new();
    state.set_services(Arc::new(services));
    state.start_native(Default::default());
    state.set_page(Page::StartupApps);
    let mut app = build_app(&state, &install_theme_and_fonts(1.).unwrap());
    let mut fb = Framebuffer::new(1100, 700);
    let start = Instant::now();
    loop {
        frame(&mut app, &mut fb);
        if find_widget_by_id(app.root(), ready).is_some() {
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(15),
            "no live startup results"
        );
        sleep(Duration::from_millis(30));
    }
    let check = |app: &App, n| {
        assert_eq!(
            text(app, "inventory-count"),
            format!("{n} of {total} shown")
        )
    };
    check(&app, total);
    if let Some(sources) = &report.startup_sources {
        use taskmanager_core::platform::inventory::StartupSource;
        assert_eq!(sources.len(), total);
        if std::env::var("TASKMANAGER_CHECK_STARTUP").as_deref() == Ok("packaged") {
            assert!(
                sources.contains(&StartupSource::PackagedApp),
                "no packaged startup declarations"
            );
            assert!(!report.startup_incomplete(StartupSource::PackagedApp));
        }
        assert!(!report.note.starts_with("Logon tasks unavailable"));
        for (i, (row, source)) in report.rows.iter().zip(sources).enumerate() {
            let task = report.startup.get(&row[3]);
            assert_eq!(task.is_some(), *source == StartupSource::LogonTask);
            if let Some(item) = task {
                if report.startup_any_sign_in.contains(&i)
                    || report.startup_extra_programs.contains_key(&i)
                {
                    assert!(!item.editable && item.revision == [0; 32]);
                } else if let Some(count) = report.startup_triggers.get(&i) {
                    assert!(*count > 1 && !item.editable && item.revision == [0; 32]);
                } else {
                    assert!(item.editable && item.revision != [0; 32]);
                }
            }
        }
        assert!(find_widget_by_id(app.root(), "startup-settings").is_some());
        for (i, source) in StartupSource::ALL.into_iter().enumerate() {
            let n = sources.iter().filter(|&&s| s == source).count();
            let expected = match (report.startup_incomplete(source), n) {
                (true, 0) => "—".to_owned(),
                (true, n) => format!("{n}+"),
                (false, n) => n.to_string(),
            };
            eprintln!("Startup {} = {expected}", source.label());
            assert_eq!(text(&app, source.label()), expected);
            click(&mut app, &mut fb, &format!("inventory-filter-{}", i + 1));
            check(&app, n);
        }
        return;
    }
    assert_eq!(text(&app, "startup-enabled"), enabled.to_string());
    for (slot, n) in [(1, enabled), (2, known - enabled), (3, total - known)] {
        click(&mut app, &mut fb, &format!("inventory-filter-{slot}"));
        check(&app, n);
    }
    click(&mut app, &mut fb, "inventory-filter");
    app.on_key_down(Key::ArrowDown, Default::default());
    app.on_key_down(Key::Enter, Default::default());
    frame(&mut app, &mut fb);
    check(&app, editable);
    click(&mut app, &mut fb, "inventory-filter-0");
    check(&app, total);
    eprintln!("Startup: {total} entries, {known} known, {enabled} enabled, {editable} editable");
}
