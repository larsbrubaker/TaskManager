//! Windows settings handoff with a captured request and a simulated host response.
use super::*;
use std::time::Duration;

#[derive(Default)]
struct WindowsInventory(
    Mutex<Option<std::sync::mpsc::Sender<bool>>>,
    Mutex<Option<Request>>,
);

impl PlatformServices for WindowsInventory {
    fn is_demo(&self) -> bool {
        false
    }
    fn request_inventory(&self, request: Request, reply: Reply) {
        self.1.lock().unwrap().replace(request);
        if request == Request::Applications {
            use taskmanager_core::platform::inventory::apps::Application;
            reply
                .send(Ok(Report {
                    rows: ["Calendar", "Notes"]
                        .map(|name| [name.into(), "2.1".into(), "User".into(), "—".into()])
                        .into(),
                    apps: vec![
                        Application {
                            publisher: "Example Software".into(),
                            size: Some(12 * 1024 * 1024),
                            ..Default::default()
                        },
                        Application {
                            windows_installer: true,
                            revision: Some([4; 32]),
                            ..Default::default()
                        },
                    ],
                    ..Default::default()
                }))
                .unwrap();
            return;
        }
        assert_eq!(request, Request::Startup);
        let listing=concat!(
            "Audio Console\tAll users\tC:\\Audio\\Console.exe\tHKLM\\Software\\Microsoft\\Windows\\CurrentVersion\\Run\n",
            "Calendar\tMorgan\tC:\\Apps\\Calendar.exe\tStartup\n",
            "Cloud Sync\tMorgan\tC:\\Apps\\Cloud Sync.exe\tHKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run\n",
            "Display Manager\tAll users\tC:\\Display\\Manager.exe\tCommon Startup\n",
            "Notes\tMorgan\tC:\\Apps\\Notes.exe\tStartup\n",
        );
        reply
            .send(taskmanager_core::platform::parse::reports::windows_startup(
                listing,
            ))
            .unwrap();
    }
    fn supports_inventory_settings(&self, page: Request) -> bool {
        matches!(page, Request::Startup | Request::Applications)
    }
    fn open_inventory_settings(&self, page: Request, reply: std::sync::mpsc::Sender<bool>) {
        assert_eq!(Some(page), *self.1.lock().unwrap());
        assert!(self.0.lock().unwrap().replace(reply).is_none());
    }
    fn end_process(&self, _: ProcessKey, _: bool) -> Result<(), ActionError> {
        unreachable!()
    }
    fn open_url(&self, _: &str) -> Result<(), ActionError> {
        unreachable!()
    }
}

#[test]
fn windows_settings_handoff_handles_failure_retry_and_replay() {
    let _clock = clock::scoped_virtual(None);
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.start_demo();
    let service = Arc::new(WindowsInventory::default());
    state.set_services(service.clone());
    state.set_page(Page::StartupApps);
    let mut h = Harness::with_state(state);
    h.size = Size::new(1100., 700.);
    h.frame();
    assert!(h.visible("startup-settings"));
    let respond = |ok| service.0.lock().unwrap().take().unwrap().send(ok).unwrap();
    h.click("startup-settings");
    h.click("startup-settings");
    assert!(h.label_text("inventory-note").starts_with("Opening"));
    respond(false);
    h.frame();
    assert!(h.label_text("inventory-note").contains("Apps → Startup"));
    h.click("startup-settings");
    respond(true);
    h.frame();
    assert_eq!(h.label_text("Registry"), "2");
    assert_eq!(h.label_text("Startup folder"), "3");
    if let Some(path) = std::env::var_os("TASKMANAGER_WINDOWS_STARTUP_PREVIEW") {
        let mut fb = agg_gui::Framebuffer::new(1100, 700);
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        std::fs::write(
            path,
            agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 1100, 700).unwrap(),
        )
        .unwrap();
    }
    h.click("status-record");
    h.click("inventory-refresh");
    clock::advance(Duration::from_secs(1));
    h.state.tick_demo();
    h.frame();
    h.click("status-stop");
    assert!(h.state.replaying());
    assert!(!h.visible("startup-settings"));
    h.click("inventory-filter-2");
    assert_eq!(h.label_text("inventory-count"), "3 of 5 shown");
}

#[test]
fn unverified_windows_apps_open_settings_without_offering_direct_removal() {
    let _clock = clock::scoped_virtual(None);
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.start_demo();
    let service = Arc::new(WindowsInventory::default());
    state.set_services(service.clone());
    state.set_page(Page::InstalledApps);
    let mut h = Harness::with_state(state);
    h.size = Size::new(1100., 700.);
    h.frame();
    assert!(h.visible("app-review"));
    assert!(!h.visible("apps-settings"));
    h.click("inventory-search");
    h.app.on_text_input("Calendar");
    h.frame();
    assert_eq!(h.label_text("app-name"), "Calendar");
    assert!(!h.visible("app-review"));
    assert!(h.visible("apps-settings"));
    let _clipboard = agg_gui::clipboard::simulate();
    assert!(h.label_text("app-meta-Estimated size").contains("12"));
    assert!(!h.visible("app-meta-Last opened"));
    h.click("app-copy-name");
    assert_eq!(agg_gui::clipboard::get_text().as_deref(), Some("Calendar"));
    assert!(h.label_text("inventory-note").contains("copied"));
    h.click("apps-settings");
    h.click("apps-settings");
    assert!(h.label_text("inventory-note").starts_with("Opening"));
    drop(service.0.lock().unwrap().take().unwrap());
    h.frame();
    assert!(h.label_text("inventory-note").contains("Installed apps"));
    h.click("apps-settings");
    service
        .0
        .lock()
        .unwrap()
        .take()
        .unwrap()
        .send(true)
        .unwrap();
    h.frame();
    assert!(h.label_text("inventory-note").contains("Refresh"));
    if let Some(path) = std::env::var_os("TASKMANAGER_WINDOWS_APPS_PREVIEW") {
        let mut fb = agg_gui::Framebuffer::new(1100, 700);
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        std::fs::write(
            path,
            agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 1100, 700).unwrap(),
        )
        .unwrap();
    }
    h.click("inventory-refresh");
    h.frame();
    assert!(!h.label_text("inventory-note").contains("Refresh"));
    h.click("status-record");
    h.click("inventory-refresh");
    clock::advance(std::time::Duration::from_secs(1));
    h.state.tick_demo();
    h.frame();
    h.click("status-stop");
    assert!(h.state.replaying());
    assert!(h.visible("app-name"));
    assert!(!h.visible("apps-settings"));
    assert!(!h.visible("app-review"));
}

#[test]
fn spanish_app_actions_fit_a_narrow_window() {
    let _clock = clock::scoped_virtual(None);
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.start_demo();
    state.set_services(Arc::new(WindowsInventory::default()));
    state.set_page(Page::InstalledApps);
    state.edit_settings(|p| {
        p.language = taskmanager_core::language::Language::Spanish;
        p.theme = taskmanager_core::ThemeChoice::Dark;
    });
    let mut h = Harness::with_state(state);
    h.size = Size::new(860., 600.);
    h.frame();
    h.click("inventory-search");
    h.app.on_text_input("Calendar");
    h.frame();
    let open = h.rect("apps-settings");
    let copy = h.rect("app-copy-name");
    assert!(copy.x + copy.width < open.x && (copy.y - open.y).abs() < 1.);
    assert!(
        open.x >= h.rect("app-name").x - 70. && open.x + open.width <= 840.,
        "{open:?}"
    );
    assert!(h.tooltip("apps-settings").unwrap().contains("Gestiona"));
    h.click("apps-settings");
    assert!(h.label_text("inventory-note").starts_with("Abriendo"));
    if let Some(path) = std::env::var_os("TASKMANAGER_WINDOWS_APPS_ES") {
        let mut fb = agg_gui::Framebuffer::new(860, 600);
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        std::fs::write(
            path,
            agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 860, 600).unwrap(),
        )
        .unwrap();
    }
}

#[test]
fn windows_logon_switch_requires_confirmation_and_preserves_source_filters() {
    use taskmanager_core::platform::inventory::{StartupChange, StartupItem, StartupSource};
    #[derive(Default)]
    struct Login(Mutex<Vec<StartupChange>>);
    fn mixed(enabled: bool) -> Report {
        let mut report = taskmanager_core::platform::parse::reports::windows_startup(
            "Notes\tMorgan\tNotes.exe\tHKCU\\Run\n",
        )
        .unwrap();
        let key = r"\Studio\Cloud Sync";
        report
            .rows
            .push(["Cloud Sync", r"PC\Morgan", r"C:\Apps\Sync.exe", key].map(String::from));
        report
            .startup_sources
            .as_mut()
            .unwrap()
            .push(StartupSource::LogonTask);
        report.startup.insert(
            key.into(),
            StartupItem {
                enabled,
                editable: true,
                revision: [8; 32],
            },
        );
        report
    }
    impl PlatformServices for Login {
        fn is_demo(&self) -> bool {
            false
        }
        fn request_inventory(&self, _: Request, reply: Reply) {
            reply.send(Ok(mixed(true))).unwrap();
        }
        fn supports_inventory_settings(&self, page: Request) -> bool {
            page == Request::Startup
        }
        fn change_startup(&self, change: StartupChange, reply: Reply) {
            assert!(change.matches(&mixed(true)));
            self.0.lock().unwrap().push(change);
            reply.send(Ok(mixed(false))).unwrap();
        }
        fn end_process(&self, _: ProcessKey, _: bool) -> Result<(), ActionError> {
            unreachable!()
        }
        fn open_url(&self, _: &str) -> Result<(), ActionError> {
            unreachable!()
        }
    }
    let _clock = clock::scoped_virtual(None);
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.start_demo();
    let service = Arc::new(Login::default());
    state.set_services(service.clone());
    state.set_page(Page::StartupApps);
    let mut h = Harness::with_state(state);
    h.size = Size::new(1100., 700.);
    h.frame();
    assert!(h.visible("startup-settings"));
    assert_eq!(h.label_text("Logon tasks"), "1");
    h.click("inventory-filter-4");
    assert_eq!(h.label_text("inventory-count"), "1 of 2 shown");
    let select_first = |h: &mut Harness| {
        let r = h.rect("inventory-search");
        let (x, y) = (r.x + 26., h.size.height - r.y + 158.);
        h.app.on_mouse_move(x, y);
        h.app
            .on_mouse_down(x, y, agg_gui::MouseButton::Left, Default::default());
        h.app
            .on_mouse_up(x, y, agg_gui::MouseButton::Left, Default::default());
        h.frame();
    };
    select_first(&mut h);
    assert!(h
        .label_text("startup-selection")
        .starts_with("Disable Cloud Sync?"));
    assert!(h.label_text("inventory-note").contains("sign-in"));
    h.click("startup-cancel");
    assert!(service.0.lock().unwrap().is_empty());
    h.click("startup-toggle");
    clock::advance(std::time::Duration::from_millis(300));
    h.frame();
    if let Some(path) = std::env::var_os("TASKMANAGER_LOGON_PREVIEW") {
        let mut fb = agg_gui::Framebuffer::new(1100, 700);
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        std::fs::write(
            path,
            agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 1100, 700).unwrap(),
        )
        .unwrap();
    }
    h.size = Size::new(800., 600.);
    h.frame();
    assert!(h.rect("startup-apply").x + h.rect("startup-apply").width < h.size.width);
    assert_eq!(h.property("inventory-count", "ellipsis_active"), "false");
    if let Some(path) = std::env::var_os("TASKMANAGER_LOGON_COMPACT") {
        let mut fb = agg_gui::Framebuffer::new(800, 600);
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        std::fs::write(
            path,
            agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 800, 600).unwrap(),
        )
        .unwrap();
    }
    h.click("startup-apply");
    h.frame();
    assert_eq!(service.0.lock().unwrap().len(), 1);
    assert_eq!(h.property("startup-toggle", "label"), "Enable");
    h.click("inventory-filter-1");
    assert!(!h.visible("startup-toggle"));
    select_first(&mut h);
    assert!(h.visible("startup-read-only"));
    assert!(!h.visible("startup-apply"));
    h.size = Size::new(1100., 700.);
    h.frame();
    h.click("status-record");
    h.click("inventory-refresh");
    clock::advance(std::time::Duration::from_secs(1));
    h.state.tick_demo();
    h.frame();
    h.click("status-stop");
    assert!(h.state.replaying());
    assert!(!h.visible("startup-settings"));
    h.click("inventory-filter-4");
    assert_eq!(h.label_text("inventory-count"), "1 of 2 shown");
    select_first(&mut h);
    assert!(h.label_text("startup-selection").starts_with("Cloud Sync"));
    assert!(h.visible("startup-read-only"));
    assert!(!h.visible("startup-toggle") && !h.visible("startup-apply"));
    assert_eq!(service.0.lock().unwrap().len(), 1);
}

#[test]
fn packaged_startup_filter_is_read_only_and_keeps_distinct_tasks_on_refresh() {
    use taskmanager_core::platform::inventory::StartupSource;
    let _time = clock::scoped_virtual(None);
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.start_demo();
    let service = Arc::new(Delayed::default());
    state.set_services(service.clone());
    state.set_page(Page::StartupApps);
    let mut h = Harness::with_state(state);
    let source = StartupSource::PackagedApp;
    let send = |reverse: bool| {
        let mut report = taskmanager_core::platform::parse::reports::windows_startup(
            "Notes\tMorgan\tNotes.exe\tStartup\nStudio\tMorgan\tStudio.exe\tHKCU\\Run",
        )
        .unwrap();
        for id in ["Backup", "Calendar"] {
            report.rows.push([
                format!("Studio Creative Collection · {id}"),
                "Morgan".into(),
                r"Tools\Studio.exe".into(),
                format!("Studio.CreativeCollection_abc!App · {id}"),
            ]);
            report.startup_sources.as_mut().unwrap().push(source);
        }
        if reverse {
            report.rows.reverse();
            report.startup_sources.as_mut().unwrap().reverse();
        }
        service
            .0
            .lock()
            .unwrap()
            .take()
            .unwrap()
            .send(Ok(report))
            .unwrap();
    };
    send(false);
    h.size = Size::new(800., 600.);
    h.frame();
    assert_eq!(h.label_text("MSIX / AppX"), "2");
    h.click("inventory-filter-5");
    assert_eq!(h.label_text("inventory-count"), "2 of 4 shown");
    assert_eq!(h.property("inventory-filter", "selected"), "5");
    let row_name = |h: &mut Harness, ms| {
        clock::advance(Duration::from_millis(ms));
        h.frame();
        let r = h.rect("inventory-search");
        let mut fb = agg_gui::Framebuffer::new(800, 600);
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        let x = (r.x as usize + 148) * 4;
        fb.pixels_flipped()
            .as_chunks::<3200>()
            .0
            .iter()
            .skip((600. - r.y) as usize + 143)
            .take(26)
            .flat_map(|line| line[x..x + 320].iter().copied())
            .collect::<Vec<_>>()
    };
    let first = row_name(&mut h, 0);
    let middle = row_name(&mut h, 60);
    h.click("inventory-filter-0");
    h.click("inventory-filter-5");
    assert!(middle == row_name(&mut h, 0), "rapid filter change flashed");
    let end = row_name(&mut h, 150);
    assert!(first != middle && middle != end, "row did not fade");
    assert_eq!(end, row_name(&mut h, 100));
    let r = h.rect("inventory-search");
    let (x, y) = (r.x + 35., h.size.height - r.y + 158.);
    h.app.on_mouse_move(x, y);
    h.app
        .on_mouse_down(x, y, agg_gui::MouseButton::Left, Default::default());
    h.app
        .on_mouse_up(x, y, agg_gui::MouseButton::Left, Default::default());
    h.frame();
    let detail = h.label_text("startup-detail");
    assert!(detail.contains("Studio.CreativeCollection_abc!App"));
    assert!(h.visible("startup-read-only"));
    assert!(!h.visible("startup-toggle") && !h.visible("startup-apply"));
    assert!(h.label_text("inventory-note").contains("Windows Settings"));
    h.click("inventory-refresh");
    send(true);
    h.frame();
    clock::advance(Duration::from_millis(350));
    h.frame();
    assert_eq!(h.label_text("startup-detail"), detail);
    if let Some(path) = std::env::var_os("TASKMANAGER_PACKAGED_STARTUP") {
        let mut fb = agg_gui::Framebuffer::new(800, 600);
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        std::fs::write(
            path,
            agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 800, 600).unwrap(),
        )
        .unwrap();
    }
    assert_eq!(h.label_text("startup-program"), r"Tools\Studio.exe");
    h.click("inventory-filter-2");
    clock::advance(Duration::from_millis(55));
    h.frame();
    h.click("inventory-filter-5");
    clock::advance(Duration::from_millis(220));
    h.frame();
    assert_eq!(h.label_text("inventory-count"), "2 of 4 shown");
    h.state
        .edit_settings(|s| s.motion = taskmanager_core::settings::Motion::Off);
    h.frame();
    h.click("inventory-filter-1");
    h.click("inventory-filter-5");
    assert_eq!(row_name(&mut h, 0), row_name(&mut h, 240));
    h.click("status-record");
    h.click("inventory-refresh");
    send(false);
    h.frame();
    clock::advance(Duration::from_secs(1));
    h.state.tick_demo();
    h.frame();
    h.click("status-stop");
    assert!(h.state.replaying());
    assert_eq!(h.label_text("MSIX / AppX"), "2");
    assert!(!h.visible("startup-settings") && !h.visible("startup-toggle"));
    for lang in [
        taskmanager_core::language::Language::English,
        taskmanager_core::language::Language::Spanish,
    ] {
        h.state.edit_settings(|s| s.language = lang);
        h.frame();
        for slot in 0..=5 {
            let id = format!("inventory-caption-{slot}");
            assert_eq!(
                h.property(&id, "ellipsis_active"),
                "false",
                "{id} in {lang:?}"
            );
        }
        for id in [
            "inventory-count",
            "MSIX / AppX",
            "Registry",
            "Startup folder",
            "Other",
            "Logon tasks",
        ] {
            assert_eq!(
                h.property(id, "ellipsis_active"),
                "false",
                "{id} in {lang:?}"
            );
        }
    }
}

#[test]
fn incomplete_startup_counts_distinguish_missing_partial_and_zero() {
    use taskmanager_core::platform::inventory::StartupSource::{LogonTask, PackagedApp};
    use taskmanager_core::platform::parse::reports::windows_startup;
    let _time = clock::scoped_virtual(None);
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.start_demo();
    let service = Arc::new(Delayed::default());
    state.set_services(service.clone());
    state.set_page(Page::StartupApps);
    let mut h = Harness::with_state(state);
    h.size = Size::new(800., 600.);
    let send = |report: Report| {
        let json = serde_json::to_string(&report).unwrap();
        service
            .0
            .lock()
            .unwrap()
            .take()
            .unwrap()
            .send(Ok(serde_json::from_str(&json).unwrap()))
            .unwrap();
    };
    // Existing recordings had just a note to identify failed providers.
    let mut old = windows_startup("Notes\tMorgan\tNotes.exe\tStartup").unwrap();
    old.note = "Some packaged startup entries could not be read.".into();
    send(old);
    h.frame();
    assert_eq!(h.label_text(PackagedApp.label()), "—");
    assert_eq!(h.label_text(LogonTask.label()), "0");
    assert!(!h.visible("inventory-share-5"));
    h.click("inventory-refresh");
    let mut partial = windows_startup("Notes\tMorgan\tNotes.exe\tStartup").unwrap();
    partial.rows.push([
        "Mail".into(),
        "Morgan".into(),
        "Mail.exe".into(),
        "Mail_xyz!App · Sync".into(),
    ]);
    partial.startup_sources.as_mut().unwrap().push(PackagedApp);
    partial.incomplete_startup_sources = vec![PackagedApp, LogonTask];
    send(partial.clone());
    h.frame();
    assert_eq!(h.label_text("inventory-caption-0"), "Partial list");
    assert_eq!(h.label_text(PackagedApp.label()), "1+");
    assert!(h.visible("inventory-incomplete-5"));
    assert!(h.visible("inventory-incomplete-4"));
    assert!(!h.visible("inventory-incomplete-2"));
    assert_eq!(h.label_text(LogonTask.label()), "—");
    assert_eq!(h.label_text("Startup folder"), "1");
    for i in 0..=5 {
        assert!(!h.visible(&format!("inventory-share-{i}")));
    }
    h.click("inventory-filter-5");
    assert_eq!(h.label_text("inventory-count"), "1 of 2 shown");
    if let Some(path) = std::env::var_os("TASKMANAGER_INCOMPLETE_STARTUP") {
        let mut fb = agg_gui::Framebuffer::new(800, 600);
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        std::fs::write(
            path,
            agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 800, 600).unwrap(),
        )
        .unwrap();
    }
    h.click("inventory-refresh");
    partial.incomplete_startup_sources.clear();
    send(partial);
    h.frame();
    assert_eq!(h.label_text(PackagedApp.label()), "1");
    assert!(h.visible("inventory-share-5"));
    assert!(!h.visible("inventory-incomplete-5"));
    h.click("inventory-refresh");
    send(windows_startup("").unwrap());
    h.frame();
    assert_eq!(h.label_text(PackagedApp.label()), "0");
    assert_eq!(h.label_text(LogonTask.label()), "0");
}

#[test]
fn recovery_frames_fade_in_exact_shares_and_cancel_when_the_total_is_lost() {
    use agg_gui::widget::find_widget_by_id;
    use taskmanager_core::{platform::inventory::StartupSource, settings::Motion};
    let _time = clock::scoped_virtual(None);
    for mode in [Motion::Fps30, Motion::Fps60, Motion::Fps120, Motion::Off] {
        ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
        let state = AppState::new();
        state.start_demo();
        state.edit_settings(|s| s.motion = mode);
        let service = Arc::new(Delayed::default());
        state.set_services(service.clone());
        state.set_page(Page::StartupApps);
        let mut h = Harness::with_state(state);
        h.size = Size::new(800., 600.);
        let deliver = |h: &mut Harness, partial| {
            let mut report = taskmanager_core::platform::parse::reports::windows_startup(
                "Mail\tMorgan\tMail.exe\tStartup\nNotes\tMorgan\tNotes.exe\tHKCU\\Run",
            )
            .unwrap();
            if partial {
                report
                    .incomplete_startup_sources
                    .push(StartupSource::PackagedApp);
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
        };
        deliver(&mut h, true);
        clock::advance(Duration::from_secs(1));
        h.frame();
        let count_origin = |h: &Harness| {
            let rect = h.rect("Registry");
            (rect.x, rect.y)
        };
        let origin = count_origin(&h);
        let mut preview = std::env::var_os("TASKMANAGER_RECOVERY_PREVIEW")
            .filter(|_| mode == Motion::Fps60)
            .map(|path| {
                let mut encoder = png::Encoder::new(std::fs::File::create(path).unwrap(), 800, 600);
                encoder.set_color(png::ColorType::Rgba);
                encoder.set_animated(15, 0).unwrap();
                encoder.write_header().unwrap()
            });
        let mut capture = |h: &mut Harness, delay| {
            let mut fb = agg_gui::Framebuffer::new(800, 600);
            h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
            let pixels = fb.pixels_flipped();
            if let Some(writer) = preview.as_mut().filter(|_| delay != 0) {
                writer.set_frame_delay(delay, 60).unwrap();
                writer.write_image_data(&pixels).unwrap();
            }
            pixels
        };
        capture(&mut h, 48);
        let panel = |h: &Harness| {
            find_widget_by_id(h.app.root(), "inventory-filter-1")
                .unwrap()
                .next_draw_deadline()
        };
        h.click("inventory-refresh");
        deliver(&mut h, false);
        let start = clock::now();
        let mut frames = 0;
        let ring = h.rect("inventory-share-1");
        let region = |pixels: &[u8]| {
            let left = ring.x as usize * 4;
            pixels
                .as_chunks::<3200>()
                .0
                .iter()
                .skip((600. - ring.y - ring.height) as usize)
                .take(ring.height as usize)
                .flat_map(|row| row[left..left + ring.width as usize * 4].iter().copied())
                .collect::<Vec<_>>()
        };
        let first = region(&capture(&mut h, 1));
        let mut middle = None;
        while let Some(next) = panel(&h) {
            assert!(next > clock::now());
            assert_eq!(h.label_text("Registry"), "1");
            assert_eq!(
                h.tooltip("inventory-share-1").as_deref(),
                Some("1 of 2 · 50.0%")
            );
            clock::advance(next - clock::now());
            h.frame();
            frames += 1;
            assert!(frames <= 26);
            assert_eq!(ring, h.rect("inventory-share-1"));
            if mode == Motion::Fps60 || frames == 2 {
                let delay = if panel(&h).is_none() { 60 } else { 1 };
                let pixels = capture(&mut h, delay);
                if frames == 2 {
                    middle = Some(region(&pixels));
                }
            }
        }
        if let Some(mid) = middle {
            let end = region(&capture(&mut h, 0));
            assert!(first != mid && mid != end && first != end);
        }
        assert_eq!(
            frames,
            (0.21 * f64::from(mode.fps())).ceil() as usize,
            "{mode:?}"
        );
        assert_eq!(
            clock::since(start),
            Duration::from_millis(if mode == Motion::Off { 0 } else { 210 })
        );
        for partial in [true, false, true] {
            h.click("inventory-refresh");
            deliver(&mut h, partial);
            assert_eq!(h.visible("inventory-share-1"), !partial);
            assert_eq!(origin, count_origin(&h));
            assert_eq!(panel(&h).is_some(), !partial && mode != Motion::Off);
            clock::advance(Duration::from_millis(60));
            h.frame();
        }
    }
}

#[test]
fn desktop_failure_keeps_folder_results_and_verified_zeroes_in_both_languages() {
    use taskmanager_core::{
        language::Language,
        platform::{inventory::StartupSource::*, parse::reports::windows_startup},
    };
    let _time = clock::scoped_virtual(None);
    for lang in [Language::English, Language::Spanish] {
        ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
        let state = AppState::new();
        state.start_demo();
        state.edit_settings(|s| s.language = lang);
        let service = Arc::new(Delayed::default());
        state.set_services(service.clone());
        state.set_page(Page::StartupApps);
        let mut h = Harness::with_state(state);
        h.size = Size::new(800., 600.);
        let mut report = windows_startup("Notes.lnk\t\tC:\\Shared\\Notes.lnk\tCommon Startup\nReader.exe\tMorgan\tC:\\Apps\\Reader.exe\tStartup").unwrap();
        report.incomplete_startup_sources = vec![Registry, Folder, Other];
        report.note = "Desktop startup list incomplete. Refresh to retry.".into();
        service
            .0
            .lock()
            .unwrap()
            .take()
            .unwrap()
            .send(Ok(report))
            .unwrap();
        h.frame();
        h.click("inventory-filter-2");
        clock::advance(std::time::Duration::from_secs(1));
        h.frame();
        assert_eq!(h.label_text("Startup folder"), "2+");
        let middle = |id: &str| {
            let rect = h.rect(id);
            rect.y + rect.height / 2.
        };
        for slot in 1..=5 {
            let caption = format!("inventory-caption-{slot}");
            assert!((middle("inventory-caption-0") - middle(&caption)).abs() <= 1.);
        }
        assert!((middle("inventory-count") - middle("Startup folder")).abs() <= 1.);
        let hint = h.tooltip("inventory-incomplete-2").unwrap();
        assert_eq!(hint, h.tooltip("Startup folder").unwrap());
        assert!(
            hint.contains(lang.text("There may be more files. Only distinct entries are counted."))
        );
        assert!(hint.contains(if lang == Language::Spanish {
            "más"
        } else {
            "more"
        }));
        assert_ne!(hint, h.tooltip("inventory-incomplete-1").unwrap());
        assert!(!h.visible("inventory-incomplete-4"));
        for source in [Registry, Other] {
            assert_eq!(h.label_text(source.label()), "—");
        }
        for source in [LogonTask, PackagedApp] {
            assert_eq!(h.label_text(source.label()), "0");
        }
        assert!(!h.visible("startup-toggle") && !h.visible("inventory-share-2"));
        if let Some(prefix) = std::env::var_os("TASKMANAGER_DESKTOP_PREVIEW") {
            let mut fb = agg_gui::Framebuffer::new(800, 600);
            h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
            std::fs::write(
                format!("{}-{lang:?}.png", prefix.to_string_lossy()),
                agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 800, 600).unwrap(),
            )
            .unwrap();
        }
        assert_eq!(h.property("inventory-note", "ellipsis_active"), "false");
        assert!(h
            .label_text("inventory-note")
            .contains(if lang == Language::Spanish {
                "incompleta"
            } else {
                "incomplete"
            }));
    }
}
