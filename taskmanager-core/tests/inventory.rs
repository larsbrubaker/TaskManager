//! Delayed reports must not blank the current view or move a selection by index.
mod common;
use agg_gui::{clock, ui_thread, Size};
use common::Harness;
use std::sync::{Arc, Mutex};
use taskmanager_core::{
    platform::inventory::{Reply, Report, Request},
    ActionError, AppState, Page, PlatformServices, ProcessKey,
};

#[derive(Default)]
struct Delayed(Mutex<Option<Reply>>, Mutex<Option<(String, String)>>);
impl PlatformServices for Delayed {
    fn is_demo(&self) -> bool {
        false
    }
    fn refresh_services(&self, manager: &str, name: &str, reply: Reply) {
        self.1
            .lock()
            .unwrap()
            .replace((manager.into(), name.into()));
        self.request_inventory(Request::Services, reply);
    }
    fn request_inventory(&self, _: Request, reply: Reply) {
        self.0.lock().unwrap().replace(reply);
    }
    fn end_process(&self, _: ProcessKey, _: bool) -> Result<(), ActionError> {
        Err(ActionError::Unsupported)
    }
    fn open_url(&self, _: &str) -> Result<(), ActionError> {
        Err(ActionError::Unsupported)
    }
}
impl Delayed {
    fn deliver(&self, names: &[&str]) {
        let rows = names
            .iter()
            .map(|name| {
                [
                    name.to_string(),
                    "User".into(),
                    "tool".into(),
                    format!("/startup/{name}"),
                ]
            })
            .collect();
        self.0
            .lock()
            .unwrap()
            .take()
            .unwrap()
            .send(Ok(Report {
                rows,
                ..Default::default()
            }))
            .unwrap();
    }
}
#[test]
fn refresh_keeps_data_and_tracks_the_selected_definition() {
    let _time = clock::scoped_virtual(None);
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.start_demo();
    let service = Arc::new(Delayed::default());
    state.set_services(service.clone());
    state.set_page(Page::StartupApps);
    let mut h = Harness::with_state(state);
    h.size = Size::new(1100., 700.);
    service.deliver(&["Sync", "Tool"]);
    h.frame();
    let search = h.rect("inventory-search");
    let (x, y) = (search.x + 175., h.size.height - search.y + 158.);
    h.app.on_mouse_move(x, y);
    h.app
        .on_mouse_down(x, y, agg_gui::MouseButton::Left, Default::default());
    h.app
        .on_mouse_up(x, y, agg_gui::MouseButton::Left, Default::default());
    h.frame();
    assert!(h.label_text("startup-selection").starts_with("Sync"));
    h.click("inventory-refresh");
    assert_eq!(h.label_text("inventory-count"), "2 of 2 shown");
    assert!(h.label_text("startup-selection").starts_with("Sync"));
    service.deliver(&["Calendar", "Tool", "Sync"]);
    h.frame();
    assert_eq!(h.label_text("inventory-count"), "3 of 3 shown");
    assert!(h.label_text("startup-selection").starts_with("Sync"));
    h.click("inventory-refresh");
    service.deliver(&["Calendar", "Tool"]);
    h.frame();
    assert!(!h.visible("startup-selection"));
}

#[test]
fn filtered_fraction_moves_while_count_is_exact_and_respects_motion_off() {
    use std::time::Duration;
    use taskmanager_core::settings::Motion;
    let _time = clock::scoped_virtual(None);
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.start_demo();
    state.set_page(Page::StartupApps);
    let mut h = Harness::with_state(state);
    h.size = Size::new(1100., 700.);
    h.frame();
    let pixels = |h: &mut Harness, ms| {
        clock::advance(Duration::from_millis(ms));
        h.frame();
        let r = h.rect("inventory-share-0");
        let mut fb = agg_gui::Framebuffer::new(1100, 700);
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        let frame = fb.pixels_flipped();
        let y = (700. - r.y - r.height) as usize;
        let mut data = Vec::new();
        for line in y..y + r.height as usize {
            let start = (line * 1100 + r.x as usize) * 4;
            data.extend_from_slice(&frame[start..start + r.width as usize * 4]);
        }
        data
    };
    let full = pixels(&mut h, 0);
    h.click("inventory-search");
    h.app.on_text_input("calendar");
    h.frame();
    assert_eq!(h.label_text("inventory-count"), "1 of 3 shown");
    assert_eq!(
        h.tooltip("inventory-share-0").as_deref(),
        Some("1 of 3 · 33.3%")
    );
    let middle = pixels(&mut h, 50);
    for _ in 0..36 {
        clock::advance(Duration::from_millis(20));
        h.frame();
    }
    let end = pixels(&mut h, 0);
    assert!(full != middle && middle != end && end != full);
    h.state.edit_settings(|s| s.motion = Motion::Off);
    h.state.set_page(Page::Services);
    h.frame();
    h.state.set_page(Page::StartupApps);
    h.frame();
    h.click("inventory-search");
    h.app.on_text_input("calendar");
    assert!(pixels(&mut h, 0) == end);
}

fn service_page() -> Harness {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.start_demo();
    state.set_page(Page::Services);
    let mut h = Harness::with_state(state);
    h.size = Size::new(1100., 700.);
    h.frame();
    h
}
fn service_click(h: &mut Harness, button: agg_gui::MouseButton, column: f64) {
    let search = h.rect("inventory-search");
    let (x, y) = (search.x + column, h.size.height - search.y + 158.);
    h.app.on_mouse_move(x, y);
    h.app.on_mouse_down(x, y, button, Default::default());
    h.app.on_mouse_up(x, y, button, Default::default());
    h.frame();
}
#[test]
fn service_transitions_require_confirmation_and_replay_is_read_only() {
    let _time = clock::scoped_virtual(None);
    let mut h = service_page();
    service_click(&mut h, agg_gui::MouseButton::Left, 65.);
    assert!(h.label_text("service-selection").contains("Calendar Agent"));
    let original = h.label_text("service-detail");
    assert!(original.contains("424"));
    h.click("service-restart");
    h.click("service-cancel");
    assert_eq!(h.label_text("service-detail"), original);
    h.click("service-restart");
    h.click("service-apply");
    h.frame();
    assert_ne!(h.label_text("service-detail"), original);
    assert_eq!(h.label_text("Running"), "2");
    service_click(&mut h, agg_gui::MouseButton::Left, 265.);
    assert_eq!(h.property("service-apply", "label"), "Stop");
    h.click("service-apply");
    h.frame();
    assert_eq!(h.label_text("Running"), "1");
    h.click("inventory-refresh");
    assert!(h.visible("service-start"));
    h.click("service-start");
    h.click("service-apply");
    h.frame();
    assert_eq!(h.label_text("Running"), "2");
    h.click("status-record");
    h.click("inventory-refresh");
    clock::advance(std::time::Duration::from_secs(1));
    h.state.tick_demo();
    h.frame();
    h.click("status-stop");
    service_click(&mut h, agg_gui::MouseButton::Left, 265.);
    assert!(h.visible("service-selection"));
    for id in [
        "service-apply",
        "service-restart",
        "service-stop",
        "service-start",
    ] {
        assert!(!h.visible(id));
    }
}
#[test]
fn right_click_selects_the_job_and_opens_its_actions() {
    let _time = clock::scoped_virtual(None);
    let mut h = service_page();
    h.state.set_theme(taskmanager_core::ThemeChoice::Dark);
    h.frame();
    service_click(&mut h, agg_gui::MouseButton::Right, 65.);
    assert!(h
        .label_text("service-selection")
        .starts_with("Calendar Agent"));
    assert!(agg_gui::widget::active_modal_path(h.app.root()).is_some());

    if let Some(path) = std::env::var_os("TASKMANAGER_SERVICE_PREVIEW") {
        let mut fb = agg_gui::Framebuffer::new(1100, 700);
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        std::fs::write(
            path,
            agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 1100, 700).unwrap(),
        )
        .unwrap();
    }
    let r = h.rect("inventory-search");
    let (x, y) = (r.x + 96., h.size.height - r.y + 174.);
    h.app.on_mouse_move(x, y);
    h.app
        .on_mouse_down(x, y, agg_gui::MouseButton::Left, Default::default());
    h.app
        .on_mouse_up(x, y, agg_gui::MouseButton::Left, Default::default());
    h.frame();
    assert_eq!(h.property("service-apply", "label"), "Stop");
    assert_eq!(h.label_text("Running"), "2");
}

#[test]
fn live_icon_is_upright_in_list_and_detail_and_does_not_follow_another_row() {
    use taskmanager_core::platform::inventory::apps::{AppIcon, Application};
    let _time = clock::scoped_virtual(None);
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.start_demo();
    let service = Arc::new(Delayed::default());
    state.set_services(service.clone());
    state.set_page(Page::InstalledApps);
    let mut h = Harness::with_state(state);
    h.size = Size::new(1100., 700.);
    let mut pixels = vec![0; AppIcon::LEN];
    let top = [255, 0, 145, 255];
    let bottom = [32, 255, 7, 255];
    for (i, px) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        px.copy_from_slice(if i < AppIcon::LEN / 8 { &top } else { &bottom });
    }
    service
        .0
        .lock()
        .unwrap()
        .take()
        .unwrap()
        .send(Ok(Report {
            rows: ["Alpha", "Beta"]
                .map(|s| [s.into(), "1".into(), "User".into(), format!("/{s}")])
                .to_vec(),
            apps: vec![
                Application {
                    icon: AppIcon::new(pixels),
                    ..Default::default()
                },
                Application::default(),
            ],
            ..Default::default()
        }))
        .unwrap();
    h.frame();
    let paint = |h: &mut Harness| {
        let mut fb = agg_gui::Framebuffer::new(1100, 700);
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        fb.pixels_flipped()
    };
    let image = paint(&mut h);
    for (x, y) in [(312, 178), (699, 154)] {
        for (dy, color) in [(-8i32, top), (8, bottom)] {
            let start = ((y + dy) * 1100 + x) as usize * 4;
            assert_eq!(&image[start..start + 4], &color, "at {x}, {y}, {dy}");
        }
    }
    h.click("inventory-search");
    h.app.on_text_input("Beta");
    h.frame();
    assert_eq!(h.label_text("app-name"), "Beta");
    assert!(!paint(&mut h).as_chunks::<4>().0.contains(&top));
}

#[test]
fn marks_made_while_refreshing_cannot_move_to_different_apps() {
    let _time = clock::scoped_virtual(None);
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.start_demo();
    let service = Arc::new(Delayed::default());
    state.set_services(service.clone());
    state.set_page(Page::InstalledApps);
    let mut h = Harness::with_state(state);
    h.size = Size::new(1100., 700.);
    service.deliver(&["First"]);
    h.frame();
    h.click("inventory-refresh");
    let search = h.rect("inventory-search");
    let (x, y) = (search.x + 26., h.size.height - search.y + 74.);
    h.app.on_mouse_move(x, y);
    h.app
        .on_mouse_down(x, y, agg_gui::MouseButton::Left, Default::default());
    h.app
        .on_mouse_up(x, y, agg_gui::MouseButton::Left, Default::default());
    h.frame();
    assert!(h.visible("app-marked"));
    service.deliver(&["Second"]);
    h.frame();
    assert_eq!(h.label_text("app-name"), "Second");
    assert!(!h.visible("app-marked"));
}

#[test]
fn failed_refresh_retains_selection_and_recorded_rows_until_recovery() {
    use taskmanager_core::platform::inventory::StartupItem;
    let _time = clock::scoped_virtual(None);
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.start_demo();
    let service = Arc::new(Delayed::default());
    state.set_services(service.clone());
    state.set_page(Page::StartupApps);
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(1100., 700.);
    let send = |result| {
        service
            .0
            .lock()
            .unwrap()
            .take()
            .unwrap()
            .send(result)
            .unwrap()
    };
    let report = Report {
        rows: vec![
            [
                "Music".into(),
                "User".into(),
                "player".into(),
                "/Music".into(),
            ],
            ["Unknown".into(), "User".into(), "—".into(), "/Other".into()],
        ],
        startup: [(
            "/Music".into(),
            StartupItem {
                enabled: true,
                editable: true,
                revision: [1; 32],
            },
        )]
        .into(),
        ..Default::default()
    };
    send(Ok(report.clone()));
    h.frame();
    h.click("status-record");
    h.click("inventory-refresh");
    send(Ok(report.clone()));
    h.frame();
    service_click(&mut h, agg_gui::MouseButton::Left, 180.);
    assert!(h.visible("startup-toggle"));
    h.click("inventory-filter-4");
    assert_eq!(h.label_text("inventory-count"), "1 of 2 shown");
    h.click("inventory-filter-0");
    clock::advance(std::time::Duration::from_secs(1));
    state.tick_demo();
    h.frame();
    h.click("inventory-refresh");
    send(Err("Offline".into()));
    h.frame();
    assert_eq!(h.label_text("inventory-count"), "2 of 2 shown");
    assert!(h.label_text("startup-selection").starts_with("Music"));
    assert!(h.label_text("inventory-note").contains("Offline"));
    assert!(!h.visible("startup-toggle"));
    assert!(h.visible("startup-read-only"));
    h.click("status-stop");
    h.frame();
    assert_eq!(h.label_text("inventory-count"), "2 of 2 shown");
    assert_eq!(h.label_text("startup-enabled"), "1");
    assert!(!h.visible("inventory-filter-4"));
}

#[test]
fn inventory_cards_sync_with_menu_and_cancel_pending_actions() {
    let _time = clock::scoped_virtual(None);
    let mut h = service_page();
    service_click(&mut h, agg_gui::MouseButton::Left, 265.);
    assert!(h.visible("service-apply"));
    h.click("inventory-filter-1");
    assert!(!h.visible("service-apply"));
    assert_eq!(h.label_text("inventory-count"), "2 of 4 shown");
    assert_eq!(h.property("inventory-filter", "selected"), "1");
    h.click("inventory-filter-1");
    assert_eq!(h.label_text("inventory-count"), "4 of 4 shown");
    h.state.set_page(Page::StartupApps);
    h.frame();
    h.click("inventory-filter-3");
    assert_eq!(h.label_text("inventory-count"), "0 of 3 shown");
    assert_eq!(h.property("inventory-filter", "selected"), "3");
    h.click("inventory-filter");
    h.app.on_key_down(agg_gui::Key::ArrowUp, Default::default());
    h.app.on_key_down(agg_gui::Key::Enter, Default::default());
    h.frame();
    assert_eq!(h.label_text("inventory-count"), "1 of 3 shown");
    h.click("inventory-filter-0");
    assert_eq!(h.property("inventory-filter", "selected"), "0");
    assert_eq!(h.label_text("inventory-count"), "3 of 3 shown");
}

#[test]
fn startup_and_service_row_highlights_move_and_settle() {
    let _time = clock::scoped_virtual(None);
    let mut h = service_page();
    for page in [Page::Services, Page::StartupApps] {
        h.state.set_page(page);
        h.frame();
        service_click(&mut h, agg_gui::MouseButton::Left, 180.);
        let r = h.rect("inventory-search");
        let (x, y) = (r.x + 180., h.size.height - r.y + 220.);
        h.app.on_mouse_move(x, y);
        h.app
            .on_mouse_down(x, y, agg_gui::MouseButton::Left, Default::default());
        h.app
            .on_mouse_up(x, y, agg_gui::MouseButton::Left, Default::default());
        h.app.on_mouse_move(0., 0.);
        let mut patch = |ms| {
            clock::advance(std::time::Duration::from_millis(ms));
            h.frame();
            let mut fb = agg_gui::Framebuffer::new(1100, 700);
            h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
            fb.pixels_flipped()
                .as_chunks::<4400>()
                .0
                .iter()
                .skip(y as usize - 80)
                .take(100)
                .flat_map(|line| line[985 * 4..1030 * 4].iter().copied())
                .collect::<Vec<_>>()
        };
        let start = patch(0);
        let mid = patch(67);
        let end = patch(180);
        assert!(start != mid && mid != end && start != end, "{page:?}");
        assert!(end == patch(200));
    }
}

#[test]
fn failed_refresh_suspends_live_actions_until_a_successful_retry() {
    use taskmanager_core::platform::inventory::{apps::Application, ServiceInfo};
    let _time = clock::scoped_virtual(None);
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    for (page, action, title, spanish) in [
        (
            Page::Services,
            "service-restart",
            "service-selection",
            false,
        ),
        (Page::Services, "service-restart", "service-selection", true),
        (Page::InstalledApps, "app-review", "app-name", false),
    ] {
        let state = AppState::new();
        state.start_demo();
        if spanish {
            state.edit_settings(|s| s.language = taskmanager_core::language::Language::Spanish);
        }
        let service = Arc::new(Delayed::default());
        state.set_services(service.clone());
        state.set_page(page);
        let mut h = Harness::with_state(state);
        h.size = Size::new(1100., 700.);
        let send = |result| {
            service
                .0
                .lock()
                .unwrap()
                .take()
                .unwrap()
                .send(result)
                .unwrap()
        };
        let mut report = Report::default();
        if page == Page::Services {
            report
                .rows
                .push(["Sync".into(), "Running".into(), "123".into(), "User".into()]);
            report.services.push(ServiceInfo {
                description: "Sync files".into(),
                revision: Some([1; 32]),
            });
        } else {
            report
                .rows
                .push(["Sync".into(), "1".into(), "User".into(), "/Sync".into()]);
            report.apps.push(Application {
                revision: Some([1; 32]),
                ..Default::default()
            });
        }
        send(Ok(report.clone()));
        h.frame();
        if page == Page::Services {
            service_click(&mut h, agg_gui::MouseButton::Left, 60.);
        }
        assert!(h.visible(action), "{page:?}");
        h.click("inventory-refresh");
        let error = if spanish {
            "Incomplete Windows service listing"
        } else {
            "Offline"
        };
        send(Err(error.into()));
        h.frame();
        if spanish {
            assert_eq!(h.label_text("inventory-note"), "Error al actualizar. Se muestran los resultados anteriores. · Lista de servicios de Windows incompleta");
        }
        assert!(h.label_text(title).contains("Sync"));
        assert!(!h.visible(action));
        h.click("inventory-refresh");
        send(Ok(report));
        h.frame();
        assert!(h.visible(action));
    }
}

#[test]
fn windows_startup_sources_filter_distinct_commands_at_the_same_location() {
    use taskmanager_core::platform::inventory::StartupSource::*;
    let _time = clock::scoped_virtual(None);
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.start_demo();
    let service = Arc::new(Delayed::default());
    state.set_services(service.clone());
    state.set_page(Page::StartupApps);
    let mut h = Harness::with_state(state);
    let report = Report {
        rows: vec![
            ["Notes", "User", "Notes.exe", "HKCU\\Run"].map(String::from),
            ["Calendar", "User", "Calendar.exe", "HKCU\\Run"].map(String::from),
            ["Editor", "User", "Editor.exe", "Startup"].map(String::from),
        ],
        startup_sources: Some(vec![Registry, Registry, Folder]),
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
    assert_eq!(h.label_text("Registry"), "2");
    assert_eq!(h.label_text("Startup folder"), "1");
    assert!(!h.visible("startup-enabled"));
    h.click("inventory-filter-1");
    assert_eq!(h.label_text("inventory-count"), "2 of 3 shown");
    assert_eq!(h.property("inventory-filter", "selected"), "1");
    h.click("inventory-filter");
    h.app
        .on_key_down(agg_gui::Key::ArrowDown, Default::default());
    h.app.on_key_down(agg_gui::Key::Enter, Default::default());
    h.frame();
    assert_eq!(h.label_text("inventory-count"), "1 of 3 shown");
    let r = h.rect("inventory-search");
    let (x, y) = (r.x + 28., h.size.height - r.y + 158.);
    h.app.on_mouse_move(x, y);
    h.app
        .on_mouse_down(x, y, agg_gui::MouseButton::Left, Default::default());
    h.app
        .on_mouse_up(x, y, agg_gui::MouseButton::Left, Default::default());
    h.frame();
    assert!(h.label_text("startup-selection").starts_with("Editor"));
    assert!(!h.visible("startup-apply"));
}

#[path = "inventory/windows.rs"]
mod windows;

#[test]
fn startup_and_service_filters_reverse_from_the_displayed_tint() {
    use std::time::Duration;
    use taskmanager_core::settings::Motion;
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let mut h = service_page();
    for page in [Page::Services, Page::StartupApps] {
        h.state.set_page(page);
        h.state.edit_settings(|s| s.motion = Motion::Fps60);
        h.frame();
        let tint = |h: &mut Harness, ms| {
            clock::advance(Duration::from_millis(ms));
            h.frame();
            let r = h.rect("inventory-filter-1");
            let mut fb = agg_gui::Framebuffer::new(1100, 700);
            h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
            let pixels = fb.pixels_flipped();
            let x = (r.x + r.width / 2.) as usize;
            let y = (700. - r.y - 6.) as usize;
            pixels[(1100 * y + x) * 4..(1100 * y + x) * 4 + 4].to_vec()
        };
        let idle = tint(&mut h, 300);
        h.click("inventory-filter-1");
        assert_eq!(tint(&mut h, 0), idle);
        let partial = tint(&mut h, 50);
        assert_ne!(partial, idle);
        clock::advance(Duration::from_millis(45));
        h.click("inventory-filter-2");
        assert_eq!(tint(&mut h, 0), partial);
        assert_eq!(tint(&mut h, 250), idle);
        h.state.edit_settings(|s| s.motion = Motion::Off);
        h.click("inventory-filter-1");
        let active = tint(&mut h, 0);
        assert_ne!(active, idle);
        assert_eq!(active, tint(&mut h, 250));
    }
}

#[path = "inventory/selection.rs"]
mod selection;

#[test]
fn shared_windows_startup_accounts_are_searchable_without_translating_user_names() {
    use taskmanager_core::{language::Language, platform::parse::reports::windows_startup};
    let _time = clock::scoped_virtual(None);
    for (lang, label) in [
        (Language::English, "Shared"),
        (Language::Spanish, "Compartido"),
    ] {
        ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
        let state = AppState::new();
        state.start_demo();
        state.edit_settings(|s| s.language = lang);
        let service = Arc::new(Delayed::default());
        state.set_services(service.clone());
        state.set_page(Page::StartupApps);
        let mut h = Harness::with_state(state);
        h.size = Size::new(800., 600.);
        let report = windows_startup(concat!(
            "Calendar\t\tCal.exe\thklm\\Software\\Microsoft\\Windows\\CurrentVersion\\Run\n",
            "Notes\t\tNotes.lnk\tCommon Startup\n",
            "Photos\t\tPhotos.exe\tHKEY_LOCAL_MACHINE\\Software\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Run\n",
            "Mail\t\tMail.exe\tHKCU\\Run\n",
            "Aster\tUser\tEditor.exe\tStartup\n",
            "Music\tMorgan\tMusic.exe\tHKLM\\Run"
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
        service_click(&mut h, agg_gui::MouseButton::Left, 55.);
        assert_eq!(h.label_text("startup-selection"), "Aster   ·   User");
        // The Account header should order by the translated scope. Compartido
        // sorts before Morgan, while Shared sorts after it.
        let search = h.rect("inventory-search");
        let (x, y) = (search.x + 320., h.size.height - search.y + 125.);
        h.app.on_mouse_move(x, y);
        h.app
            .on_mouse_down(x, y, agg_gui::MouseButton::Left, Default::default());
        h.app
            .on_mouse_up(x, y, agg_gui::MouseButton::Left, Default::default());
        h.frame();
        service_click(&mut h, agg_gui::MouseButton::Left, 55.);
        assert!(h
            .label_text("startup-selection")
            .ends_with(if lang == Language::Spanish {
                label
            } else {
                "Morgan"
            }));
        h.click("inventory-search");
        h.app.on_text_input(label);
        h.frame();
        assert!(h.label_text("inventory-count").starts_with("3 "));
        service_click(&mut h, agg_gui::MouseButton::Left, 55.);
        clock::advance(std::time::Duration::from_secs(1));
        h.frame();
        assert_eq!(
            h.label_text("startup-selection"),
            format!("Calendar   ·   {label}")
        );
        assert!(h.visible("startup-read-only"));
        if let Some(prefix) = std::env::var_os("TASKMANAGER_SCOPE_PREVIEW") {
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

#[test]
fn run_once_is_searchable_as_both_a_schedule_and_a_registry_entry() {
    use taskmanager_core::{language::Language, platform::parse::reports::windows_startup};
    let _time = clock::scoped_virtual(None);
    for (lang, schedule, category, note) in [
        (
            Language::English,
            "Run once",
            "Registry",
            "Registered to run once at sign-in.",
        ),
        (
            Language::Spanish,
            "Una vez",
            "Registro",
            "Configurado para ejecutarse una vez al iniciar sesión.",
        ),
    ] {
        for (query, expected) in [(schedule, 1), (category, 2)] {
            ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
            let state = AppState::new();
            state.start_demo();
            state.edit_settings(|s| s.language = lang);
            let service = Arc::new(Delayed::default());
            state.set_services(service.clone());
            state.set_page(Page::StartupApps);
            let mut h = Harness::with_state(state);
            h.size = Size::new(800., 600.);
            let report = windows_startup(concat!(
                "Calendar\t\tCal.exe\tHKLM\\Software\\Microsoft\\Windows\\CurrentVersion\\RUNONCE\n",
                "Notes\tMorgan\tNotes.exe\tHKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run\n",
                "Mail\tMorgan\tMail.lnk\tStartup"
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
            h.click("inventory-search");
            h.app.on_text_input(query);
            h.frame();
            assert!(h
                .label_text("inventory-count")
                .starts_with(&format!("{expected} ")));
            service_click(&mut h, agg_gui::MouseButton::Left, 55.);
            clock::advance(std::time::Duration::from_secs(1));
            h.frame();
            assert_eq!(h.label_text("inventory-note"), note);
            assert!(h.visible("startup-read-only"));
            assert!(!h.visible("startup-toggle"));
            if let Some(prefix) = std::env::var_os("TASKMANAGER_ONCE_PREVIEW") {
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
}

#[path = "inventory/policy.rs"]
mod policy;

#[path = "inventory/batch.rs"]
mod batch;

#[path = "inventory/links.rs"]
mod links;
#[path = "inventory/logon_tasks.rs"]
mod logon_tasks;
