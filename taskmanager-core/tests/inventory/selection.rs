//! Selection changes animate the data, while refreshes keep the same job
//! selected without carrying an old action over to a different process.
use super::*;
use agg_gui::{Framebuffer, GfxCtx, MouseButton};
use std::time::Duration;
use taskmanager_core::{platform::inventory::ServiceInfo, settings::Motion};

fn select(h: &mut Harness, row: usize) {
    let r = h.rect("inventory-search");
    let (x, y) = (r.x + 180., 700. - r.y + 158. + 31. * row as f64);
    h.app.on_mouse_move(x, y);
    h.app
        .on_mouse_down(x, y, MouseButton::Left, Default::default());
    h.app
        .on_mouse_up(x, y, MouseButton::Left, Default::default());
    h.frame();
}

fn crop(h: &mut Harness, id: &str, ms: u64) -> Vec<u8> {
    clock::advance(Duration::from_millis(ms));
    h.frame();
    let r = h.rect(id);
    let mut fb = Framebuffer::new(1100, 700);
    h.app.paint(&mut GfxCtx::new(&mut fb));
    let x = r.x as usize * 4;
    fb.pixels_flipped()
        .as_chunks::<4400>()
        .0
        .iter()
        .skip((700. - r.y - r.height) as usize)
        .take(r.height as usize)
        .flat_map(|row| row[x..x + 4 * (r.width as usize).min(120)].iter().copied())
        .collect()
}

#[test]
fn selection_titles_ease_without_restarting_or_dimming_actions() {
    let _clock = clock::scoped_virtual(None);
    for (page, id, button) in [
        (Page::Services, "service-selection", "service-stop"),
        (Page::StartupApps, "startup-selection", "startup-toggle"),
    ] {
        let mut h = service_page();
        h.state.set_page(page);
        h.state.edit_settings(|p| p.motion = Motion::Fps60);
        h.frame();
        select(&mut h, 0);
        assert!(h.rect(id).width > 400.);
        let first = crop(&mut h, id, 0);
        assert_eq!(first, crop(&mut h, id, 250));
        select(&mut h, 1);
        let start = crop(&mut h, id, 0);
        let action = crop(&mut h, button, 0);
        let mid = crop(&mut h, id, 70);
        assert!(start != mid, "title did not ease on {page:?}");
        select(&mut h, 1);
        assert!(
            mid == crop(&mut h, id, 0),
            "repeat click restarted the fade"
        );
        select(&mut h, 0);
        select(&mut h, 1);
        assert!(
            mid == crop(&mut h, id, 0),
            "rapid selection flashed on {page:?}"
        );
        let end = crop(&mut h, id, 140);
        assert!(mid != end);
        assert!(end == crop(&mut h, id, 120));
        assert!(action == crop(&mut h, button, 0));
        h.state.edit_settings(|p| p.motion = Motion::Off);
        select(&mut h, 0);
        assert!(first == crop(&mut h, id, 0));
        assert!(first == crop(&mut h, id, 220));
    }
}

#[test]
fn service_refresh_keeps_unique_job_but_cancels_the_previous_confirmation() {
    let _clock = clock::scoped_virtual(None);
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.start_demo();
    let service = Arc::new(Delayed::default());
    state.set_services(service.clone());
    state.set_page(Page::Services);
    let mut h = Harness::with_state(state);
    h.size = Size::new(1100., 700.);
    let deliver = |h: &mut Harness, rows: Vec<[&str; 4]>| {
        let report = Report {
            services: vec![
                ServiceInfo {
                    description: "Worker".into(),
                    revision: Some([7; 32])
                };
                rows.len()
            ],
            rows: rows.into_iter().map(|row| row.map(String::from)).collect(),
            ..Default::default()
        };
        service
            .0
            .lock()
            .unwrap()
            .take()
            .unwrap()
            .send(Ok(report))
            .unwrap();
        h.frame();
    };
    let old = ["Sync", "Running", "72", "user"];
    let other = ["Sync", "Running", "81", "system"];
    let idle = ["Sync", "Idle", "—", "user"];
    deliver(&mut h, vec![old, other]);
    select(&mut h, 0);
    h.click("service-stop");
    assert!(h.visible("service-apply"));
    h.click("inventory-refresh");
    let refreshed = || service.1.lock().unwrap().take();
    assert_eq!(refreshed(), Some(("user".into(), "Sync".into())));
    deliver(&mut h, vec![other, idle]);
    assert!(h.visible("service-selection"));
    assert!(h.label_text("service-selection").ends_with("Idle"));
    assert!(h.label_text("service-detail").starts_with("user"));
    assert!(!h.visible("service-apply"));
    assert!(h.visible("service-start"));
    h.click("inventory-refresh");
    assert_eq!(refreshed(), Some(("user".into(), "Sync".into())));
    deliver(&mut h, vec![other, ["Sync", "Running", "97", "user"]]);
    assert!(h.label_text("service-detail").contains("PID 97"));
    h.click("inventory-refresh");
    assert_eq!(refreshed(), Some(("user".into(), "Sync".into())));
    deliver(&mut h, vec![old, idle, other]);
    assert!(!h.visible("service-selection"));
    h.click("inventory-refresh");
    assert_eq!(refreshed(), None);
    deliver(&mut h, vec![other]);
    assert!(!h.visible("service-selection"));
}

#[test]
fn refreshed_switches_follow_each_job_through_reordering_and_reversal() {
    use taskmanager_core::platform::inventory::StartupItem;
    let _clock = clock::scoped_virtual(None);
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    for (page, logon) in [
        (Page::Services, false),
        (Page::StartupApps, false),
        (Page::StartupApps, true),
    ] {
        let state = AppState::new();
        state.start_demo();
        state.set_page(page);
        let provider = Arc::new(Delayed::default());
        state.set_services(provider.clone());
        let mut h = Harness::with_state(state);
        h.size = Size::new(1100., 700.);
        let deliver = |h: &mut Harness, flip: bool| {
            let mut report = Report::default();
            for (name, on) in [("Alpha", !flip), ("Beta", flip)] {
                if page == Page::Services {
                    report.rows.push(
                        [
                            name,
                            if on { "Running" } else { "Idle" },
                            if on { "94" } else { "—" },
                            "user",
                        ]
                        .map(String::from),
                    );
                    report.services.push(ServiceInfo {
                        description: name.into(),
                        revision: Some([1; 32]),
                    });
                } else {
                    report
                        .rows
                        .push([name, "User", "tool", name].map(String::from));
                    report.startup.insert(
                        name.into(),
                        StartupItem {
                            editable: true,
                            enabled: on,
                            revision: [1; 32],
                        },
                    );
                }
            }
            if logon {
                report.startup_sources =
                    Some(vec![taskmanager_core::platform::inventory::StartupSource::LogonTask; 2]);
            }
            if flip {
                report.rows.reverse();
                report.services.reverse();
            }
            provider
                .0
                .lock()
                .unwrap()
                .take()
                .unwrap()
                .send(Ok(report))
                .unwrap();
            h.frame();
        };
        let switches = |h: &mut Harness, ms| {
            clock::advance(Duration::from_millis(ms));
            h.frame();
            let r = h.rect("inventory-search");
            let x = (r.x + if page == Page::Services { 232. } else { 10. }) as usize;
            let y = (700. - r.y + 148.) as usize;
            let mut fb = Framebuffer::new(1100, 700);
            h.app.paint(&mut GfxCtx::new(&mut fb));
            let pixels = fb.pixels_flipped();
            [0, 31].map(|dy| {
                pixels
                    .as_chunks::<4400>()
                    .0
                    .iter()
                    .skip(y + dy)
                    .take(21)
                    .flat_map(|row| row[x * 4..(x + 30) * 4].iter().copied())
                    .collect::<Vec<_>>()
            })
        };
        deliver(&mut h, false);
        let initial = switches(&mut h, 300);
        h.click("inventory-refresh");
        deliver(&mut h, true);
        assert!(
            switches(&mut h, 0) == initial,
            "refresh snapped on {page:?}"
        );
        let mid = switches(&mut h, 60);
        for i in 0..2 {
            assert!(initial[i] != mid[i]);
        }
        h.click("inventory-refresh");
        clock::advance(Duration::from_millis(45));
        deliver(&mut h, false);
        assert!(switches(&mut h, 0) == mid, "reversal jumped on {page:?}");
        assert!(switches(&mut h, 240) == initial);
        h.state.edit_settings(|s| s.motion = Motion::Off);
        h.frame();
        h.click("inventory-refresh");
        deliver(&mut h, true);
        let instant = switches(&mut h, 0);
        assert!(instant != initial);
        assert!(instant == switches(&mut h, 240));
    }
}

#[test]
fn session_refresh_keeps_current_record_until_success() {
    let _clock = clock::scoped_virtual(None);
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.start_demo();
    let service = Arc::new(Delayed::default());
    state.set_services(service.clone());
    state.set_page(Page::Users);
    let mut h = Harness::with_state(state);
    h.size = Size::new(800., 600.);
    service.deliver(&["Alex", "Kai"]);
    h.frame();
    h.click("session-next");
    assert!(h.label_text("session-detail").starts_with("Kai"));
    h.click("session-refresh");
    assert!(h.label_text("session-detail").starts_with("Kai"));
    service
        .0
        .lock()
        .unwrap()
        .take()
        .unwrap()
        .send(Err("Busy".into()))
        .unwrap();
    h.frame();
    assert!(h.label_text("session-detail").starts_with("Kai"));
    assert!(h.label_text("session-note").contains("Busy"));
    h.click("session-refresh");
    service.deliver(&["New login", "Alex"]);
    h.frame();
    assert!(h.label_text("session-detail").starts_with("New login"));
}

#[test]
fn session_details_ease_across_samples_and_stop_when_motion_is_disabled() {
    let _clock = clock::scoped_virtual(None);
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.start_interactive_demo();
    state.set_page(Page::Users);
    let mut h = Harness::with_state(state);
    h.size = Size::new(1100., 700.);
    h.frame();
    let first = crop(&mut h, "session-detail", 0);
    h.click("session-next");
    let start = crop(&mut h, "session-detail", 0);
    let mid = crop(&mut h, "session-detail", 70);
    assert!(start != mid, "session change snapped");
    h.state.tick_demo();
    assert!(
        mid == crop(&mut h, "session-detail", 0),
        "sample restarted reveal"
    );
    let end = crop(&mut h, "session-detail", 150);
    assert!(mid != end);
    assert!(end == crop(&mut h, "session-detail", 100));
    h.click("session-prev");
    assert!(first != crop(&mut h, "session-detail", 40));
    h.state.edit_settings(|s| s.motion = Motion::Off);
    assert!(first == crop(&mut h, "session-detail", 0));
    h.click("session-next");
    assert!(end == crop(&mut h, "session-detail", 0));
}

#[test]
fn disconnected_session_is_distinct_and_controls_stay_put_at_double_digits() {
    let _clock = clock::scoped_virtual(None);
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.start_demo();
    state.edit_settings(|s| {
        s.motion = Motion::Off;
        s.language = taskmanager_core::language::Language::Spanish;
    });
    let service = Arc::new(Delayed::default());
    state.set_services(service.clone());
    state.set_page(Page::Users);
    let mut h = Harness::with_state(state);
    h.size = Size::new(1100., 700.);
    let rows = (1..=10)
        .map(|i| {
            [
                "Test session owner".to_owned(),
                if i == 10 { "Disconnected" } else { "Active" }.into(),
                format!("ID {i}"),
                String::new(),
            ]
        })
        .collect();
    service
        .0
        .lock()
        .unwrap()
        .take()
        .unwrap()
        .send(Ok(Report {
            rows,
            ..Default::default()
        }))
        .unwrap();
    h.frame();
    let active = crop(&mut h, "session-detail", 0);
    h.click("session-prev");
    assert!(h.label_text("session-detail").ends_with("Desconectada"));
    assert!(
        active != crop(&mut h, "session-detail", 0),
        "disconnected record still has active tint"
    );
    h.size = Size::new(800., 600.);
    h.frame();
    let controls =
        |h: &Harness| ["session-prev", "session-next", "session-refresh"].map(|id| h.rect(id));
    let last = controls(&h);
    assert!(last[0].x >= h.rect("session-count").x + h.rect("session-count").width);
    assert!(last[2].x + last[2].width < h.size.width);
    h.click("session-next");
    assert_eq!(controls(&h), last);
    assert!(h.label_text("session-detail").ends_with("Activa"));
}

#[test]
fn appearance_preserves_one_outstanding_request_and_discards_it_on_navigation() {
    use taskmanager_core::{language::Language, ThemeChoice};
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _time = clock::scoped_virtual(None);
    for page in [
        Page::StartupApps,
        Page::Services,
        Page::Drivers,
        Page::Connections,
        Page::InstalledApps,
    ] {
        let state = AppState::new();
        state.start_demo();
        state.set_theme(ThemeChoice::Light);
        state.set_page(page);
        let provider = Arc::new(Delayed::default());
        state.set_services(provider.clone());
        let mut h = Harness::with_state(state);
        let take = || provider.0.lock().unwrap().take();
        let original = take().unwrap();
        h.state.set_theme(ThemeChoice::Dark);
        h.frame();
        assert!(
            take().is_none(),
            "{page:?} issued a second request after theme change"
        );
        h.state.edit_settings(|s| s.language = Language::Spanish);
        h.frame();
        assert!(
            take().is_none(),
            "{page:?} issued another request after language change"
        );
        original.send(Ok(Report::default())).unwrap();
        h.frame();
        h.click("inventory-refresh");
        let stale = take().unwrap();
        h.state.set_page(Page::Summary);
        h.state.set_page(page);
        h.frame();
        assert!(
            stale.send(Ok(Report::default())).is_err(),
            "{page:?} old report retained"
        );
        assert!(take().is_some());
    }
}

#[test]
fn appearance_keeps_selection_animation_without_restoring_confirmations() {
    use taskmanager_core::ThemeChoice;
    let _time = clock::scoped_virtual(None);
    for (page, id, button, apply) in [
        (
            Page::Services,
            "service-selection",
            "service-stop",
            "service-apply",
        ),
        (
            Page::StartupApps,
            "startup-selection",
            "startup-toggle",
            "startup-apply",
        ),
    ] {
        let mut h = service_page();
        h.state.set_page(page);
        h.state.set_theme(ThemeChoice::Light);
        h.frame();
        clock::advance(Duration::from_secs(1));
        h.frame();
        select(&mut h, 0);
        select(&mut h, 1);
        let before = crop(&mut h, id, 60);
        let name = h.label_text(id);
        h.state.set_theme(ThemeChoice::Dark);
        h.frame();
        assert!(h.visible(id), "{page:?} lost selection");
        assert_eq!(h.label_text(id), name);
        h.state.set_theme(ThemeChoice::Light);
        assert!(before == crop(&mut h, id, 0), "{page:?} fade changed");
        assert!(before != crop(&mut h, id, 160), "{page:?} fade stopped");
        h.click(button);
        assert!(h.visible(apply));
        h.state.set_theme(ThemeChoice::Dark);
        h.frame();
        assert!(!h.visible(apply));
        assert_eq!(h.label_text(id), name);
    }
}

#[test]
fn appearance_refresh_keeps_prior_results_and_rechecks_localized_search() {
    use taskmanager_core::{language::Language, ThemeChoice};
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _time = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_demo();
    state.set_page(Page::StartupApps);
    state.set_theme(ThemeChoice::Light);
    let provider = Arc::new(Delayed::default());
    state.set_services(provider.clone());
    let mut h = Harness::with_state(state);
    h.size = Size::new(1100., 700.);
    provider.deliver(&["Calendar", "Reader"]);
    h.frame();
    select(&mut h, 1);
    h.click("inventory-refresh");
    let reply = provider.0.lock().unwrap().take().unwrap();
    h.state.set_theme(ThemeChoice::Dark);
    h.frame();
    assert_eq!(h.label_text("inventory-count"), "2 of 2 shown");
    assert!(h.label_text("startup-selection").contains("Reader"));
    reply
        .send(Ok(
            taskmanager_core::platform::parse::reports::windows_startup(
                "Calendar.url\t\tC:\\Shared\\Calendar.url\tCommon Startup",
            )
            .unwrap(),
        ))
        .unwrap();
    h.frame();
    assert_eq!(h.label_text("inventory-count"), "1 of 1 shown");
    h.click("inventory-search");
    h.app.on_text_input("Web link");
    h.frame();
    select(&mut h, 0);
    assert!(h.visible("startup-selection"));
    h.state.edit_settings(|s| s.language = Language::Spanish);
    h.frame();
    assert_eq!(h.label_text("inventory-count"), "0 de 1 visibles");
    assert!(!h.visible("startup-selection"));
    h.state.edit_settings(|s| s.language = Language::English);
    h.frame();
    assert_eq!(h.label_text("inventory-count"), "1 of 1 shown");
    assert!(provider.0.lock().unwrap().is_none());
}

#[test]
fn failed_startup_change_keeps_the_selection_read_only_until_refresh() {
    use taskmanager_core::platform::inventory::StartupItem;
    let _time = clock::scoped_virtual(None);
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.start_demo();
    let provider = Arc::new(Delayed::default());
    state.set_services(provider.clone());
    state.set_page(Page::StartupApps);
    let mut h = Harness::with_state(state);
    h.size = Size::new(1100., 700.);
    let deliver = |enabled| {
        let row = ["Sync", "User", "Sync Tool", "/startup/Sync.plist"].map(String::from);
        let mut report = Report::default();
        report.startup.insert(
            row[3].clone(),
            StartupItem {
                enabled,
                editable: true,
                revision: [5; 32],
            },
        );
        report.rows.push(row);
        provider
            .0
            .lock()
            .unwrap()
            .take()
            .unwrap()
            .send(Ok(report))
            .unwrap();
    };
    deliver(true);
    h.frame();
    assert_eq!(h.label_text("Editable"), "1");
    h.click("inventory-filter-4");
    select(&mut h, 0);
    h.click("startup-toggle");
    h.click("startup-apply");
    h.frame();
    assert_eq!(
        h.label_text("inventory-note"),
        "Startup changes unavailable"
    );
    assert_eq!(h.label_text("startup-read-only"), "Last known state");
    assert_eq!(h.label_text("Editable"), "0");
    assert!(!h.visible("startup-toggle"));
    assert!(h.label_text("startup-selection").starts_with("Sync"));
    h.state
        .edit_settings(|s| s.language = taskmanager_core::language::Language::Spanish);
    h.size = Size::new(800., 600.);
    clock::advance(Duration::from_millis(300));
    h.frame();
    assert_eq!(h.label_text("startup-read-only"), "Último estado conocido");
    if let Some(path) = std::env::var_os("TASKMANAGER_STALE_STARTUP_PREVIEW") {
        let mut fb = Framebuffer::new(800, 600);
        h.app.paint(&mut GfxCtx::new(&mut fb));
        std::fs::write(
            path,
            agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 800, 600).unwrap(),
        )
        .unwrap();
    }
    h.state
        .edit_settings(|s| s.language = taskmanager_core::language::Language::English);
    h.frame();
    assert_eq!(h.label_text("startup-enabled"), "1");
    service_click(&mut h, MouseButton::Left, 25.);
    assert!(!h.visible("startup-apply"));
    h.click("inventory-refresh");
    deliver(false);
    h.frame();
    assert_eq!(h.property("startup-toggle", "label"), "Enable");
    assert_eq!(h.label_text("startup-enabled"), "0");
    assert_eq!(h.label_text("Editable"), "1");
    h.click("inventory-filter-4");
    h.click("inventory-refresh");
    provider
        .0
        .lock()
        .unwrap()
        .take()
        .unwrap()
        .send(Err("Offline".into()))
        .unwrap();
    h.frame();
    assert_eq!(h.label_text("Editable"), "0");
    assert!(h.label_text("startup-selection").starts_with("Sync"));
    h.click("inventory-filter-4");
    assert_eq!(h.label_text("inventory-count"), "0 of 1 shown");
}

#[test]
fn long_login_agent_keeps_its_distinct_suffix_during_confirmation() {
    use taskmanager_core::{language::Language, platform::inventory::StartupItem};
    let _time = clock::scoped_virtual(None);
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    for language in [Language::English, Language::Spanish] {
        let state = AppState::new();
        state.start_demo();
        state.edit_settings(|s| s.language = language);
        let service = Arc::new(Delayed::default());
        state.set_services(service.clone());
        state.set_page(Page::StartupApps);
        let mut h = Harness::with_state(state);
        h.size = Size::new(800., 600.);
        let mut report = Report::default();
        for suffix in ["cloud", "local"] {
            let name = format!("org.example.desktop.background.synchronization.{suffix}");
            let path = format!("/Users/Example/Library/LaunchAgents/{name}.plist");
            report.startup.insert(
                path.clone(),
                StartupItem {
                    enabled: true,
                    editable: true,
                    revision: [1; 32],
                },
            );
            report.rows.push([
                name,
                "User".into(),
                "/Applications/Example.app/Contents/MacOS/Sync".into(),
                path,
            ]);
        }
        service
            .0
            .lock()
            .unwrap()
            .take()
            .unwrap()
            .send(Ok(report))
            .unwrap();
        h.frame();
        service_click(&mut h, MouseButton::Left, 36.);
        clock::advance(Duration::from_millis(300));
        h.frame();
        let shown = |id| {
            agg_gui::widget::find_widget_by_id(h.app.root(), id)
                .unwrap()
                .as_any()
                .unwrap()
                .downcast_ref::<agg_gui::Label>()
                .unwrap()
                .shown_text()
                .to_string()
        };
        let title = shown("startup-selection");
        assert!(
            title.starts_with(language.text("Disable")) && title.contains(".cloud?"),
            "{title}"
        );
        let program = shown("startup-program");
        assert!(program.ends_with("/Sync"), "{program}");
        assert!(
            h.rect("startup-program").x + h.rect("startup-program").width
                < h.rect("startup-detail").x
        );
        let detail = shown("startup-detail");
        assert!(detail.contains(".cloud.plist"), "{detail}");
        assert!(h
            .tooltip("startup-selection")
            .unwrap()
            .contains("background.synchronization.cloud"));
        assert!(h
            .tooltip("startup-detail")
            .unwrap()
            .contains("/Library/LaunchAgents/"));
        if let Some(prefix) = std::env::var_os("TASKMANAGER_LOGIN_PREVIEW") {
            let mut fb = Framebuffer::new(800, 600);
            h.app.paint(&mut GfxCtx::new(&mut fb));
            std::fs::write(
                format!("{}-{language:?}.png", prefix.to_string_lossy()),
                agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 800, 600).unwrap(),
            )
            .unwrap();
        }
    }
}
