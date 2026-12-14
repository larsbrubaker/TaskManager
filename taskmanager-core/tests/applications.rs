mod common;
use agg_gui::{clock, ui_thread, Size};
use common::Harness;
use std::time::Duration;
use taskmanager_core::{AppState, Page, ThemeChoice};

fn open() -> Harness {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let s = AppState::new();
    s.start_demo();
    s.set_theme(ThemeChoice::Dark);
    s.set_page(Page::InstalledApps);
    let mut h = Harness::with_state(s);
    h.size = Size::new(1100., 700.);
    h.frame();
    h
}
fn settle(h: &mut Harness) {
    clock::advance(Duration::from_millis(350));
    h.frame();
}
#[test]
fn review_is_explicit_cancelable_and_demo_removal_persists() {
    let _time = clock::scoped_virtual(None);
    let mut h = open();
    h.click("inventory-search");
    h.app.on_text_input("Code Editor");
    h.frame();
    assert_eq!(h.label_text("app-name"), "Code Editor");
    assert!(h.visible("app-related-0"));
    h.click("app-review");
    settle(&mut h);
    assert_eq!(h.label_text("app-removal-count"), "1 item");
    h.click("app-cancel");
    settle(&mut h);
    h.click("app-related-0");
    h.click("app-review");
    settle(&mut h);
    assert_eq!(h.label_text("app-removal-count"), "2 items");
    h.click("app-confirm");
    h.frame();
    assert_eq!(h.label_text("inventory-count"), "0 of 3 shown");
    h.click("inventory-refresh");
    assert_eq!(h.label_text("inventory-count"), "0 of 3 shown");
    h.state.set_page(Page::Summary);
    h.frame();
    h.state.set_page(Page::InstalledApps);
    h.frame();
    assert_eq!(h.label_text("inventory-count"), "3 of 3 shown");
}
#[test]
fn protected_and_recorded_apps_have_no_uninstall_controls() {
    let _time = clock::scoped_virtual(None);
    let mut h = open();
    h.click("status-record");
    h.click("inventory-refresh");
    h.click("inventory-search");
    h.app.on_text_input("Calendar");
    h.frame();
    assert_eq!(h.label_text("app-name"), "Calendar");
    assert!(!h.visible("app-review"));
    clock::advance(Duration::from_secs(1));
    h.state.tick_demo();
    h.frame();
    h.click("status-stop");
    assert!(!h.visible("app-review"));
    assert!(!h.visible("app-confirm"));
    assert!(!h.visible("inventory-refresh"));
    assert!(h.visible("app-name"));
}

#[test]
fn changing_search_clears_review_and_file_selection() {
    let _time = clock::scoped_virtual(None);
    let mut h = open();
    h.click("app-related-0");
    h.click("app-review");
    settle(&mut h);
    assert_eq!(h.label_text("app-removal-count"), "2 items");
    if let Some(path) = std::env::var_os("TASKMANAGER_APPS_PREVIEW") {
        let mut fb = agg_gui::Framebuffer::new(1100, 700);
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        std::fs::write(
            path,
            agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 1100, 700).unwrap(),
        )
        .unwrap();
    }
    h.click("inventory-search");
    h.app.on_text_input("Code Editor");
    settle(&mut h);
    assert!(!h.visible("app-confirm"));
    h.click("app-review");
    settle(&mut h);
    assert_eq!(h.label_text("app-removal-count"), "1 item");
}

#[test]
fn moving_selection_keeps_marks_and_closes_previous_review() {
    use taskmanager_core::settings::Motion;
    let _time = clock::scoped_virtual(None);
    for mode in [Motion::Fps60, Motion::Off] {
        let mut h = open();
        h.state.edit_settings(|s| s.motion = mode);
        h.frame();
        let click = |h: &mut Harness, x, y| {
            h.app.on_mouse_move(x, y);
            h.app
                .on_mouse_down(x, y, agg_gui::MouseButton::Left, Default::default());
            h.app
                .on_mouse_up(x, y, agg_gui::MouseButton::Left, Default::default());
            h.app.on_mouse_move(0., 0.);
            h.frame();
        };
        click(&mut h, 280., 178.);
        let marked = h.label_text("app-marked");
        h.click("app-review");
        settle(&mut h);
        let center = |h: &mut Harness| {
            let mut fb = agg_gui::Framebuffer::new(1100, 700);
            h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
            let pixels = fb.pixels_flipped();
            let ys: Vec<_> = (157..325)
                .filter(|&y| {
                    let start = (1100 * y + 485) * 4;
                    pixels[start + 2] > 100 && pixels[start] < 110
                })
                .collect();
            assert!(
                (36..=42).contains(&ys.len()),
                "{} selected pixels",
                ys.len()
            );
            ys.iter().sum::<usize>() / ys.len()
        };
        let start = center(&mut h);
        click(&mut h, 395., 261.);
        assert!(!h.visible("app-confirm"));
        assert_eq!(h.label_text("app-name"), "Code Editor");
        assert_eq!(h.label_text("app-marked"), marked);
        clock::advance(Duration::from_millis(50));
        h.frame();
        let mid = center(&mut h);
        let title = |h: &mut Harness| {
            let mut fb = agg_gui::Framebuffer::new(1100, 700);
            h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
            fb.pixels_flipped()
                .as_chunks::<{ 1100 * 4 }>()
                .0
                .iter()
                .skip(124)
                .take(60)
                .flat_map(|row| row[670 * 4..930 * 4].iter().copied())
                .collect::<Vec<_>>()
        };
        let before_mark = title(&mut h);
        click(&mut h, 280., 178.);
        assert!(
            title(&mut h) == before_mark,
            "marking jumped to full opacity"
        );
        settle(&mut h);
        assert_eq!(title(&mut h) == before_mark, mode == Motion::Off);
        let end = center(&mut h);
        assert_eq!(end - start, 42);
        if mode == Motion::Off {
            assert_eq!(mid, end)
        } else {
            assert!(start < mid && mid < end, "{start} {mid} {end}")
        }
    }
}

#[test]
fn installer_review_is_explicit_and_never_offers_trash_or_related_files() {
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    use taskmanager_core::{
        platform::inventory::{
            apps::{Application, Removal},
            Reply, Report, Request,
        },
        ActionError, PlatformServices, ProcessKey,
    };
    #[derive(Default)]
    struct Installer(AtomicUsize);
    impl PlatformServices for Installer {
        fn is_demo(&self) -> bool {
            false
        }
        fn end_process(&self, _: ProcessKey, _: bool) -> Result<(), ActionError> {
            Err(ActionError::Unsupported)
        }
        fn open_url(&self, _: &str) -> Result<(), ActionError> {
            Err(ActionError::Unsupported)
        }
        fn request_inventory(&self, _: Request, reply: Reply) {
            let report = Report {
                rows: vec![[
                    "Code Editor".into(),
                    "1.0".into(),
                    "User".into(),
                    "—".into(),
                ]],
                apps: vec![Application {
                    windows_installer: true,
                    identifier: "{A1234567-0000-1234-ABCD-1234567890AB}".into(),
                    publisher: "Studio Tools".into(),
                    size: Some(920_000_000),
                    revision: Some([12; 32]),
                    ..Default::default()
                }],
                ..Default::default()
            };
            reply.send(Ok(report)).unwrap();
        }
        fn uninstall(&self, item: Removal, reply: Reply) {
            assert!(item.related.is_empty());
            assert_eq!(item.row[0], "Code Editor");
            self.0.fetch_add(1, Ordering::SeqCst);
            reply.send(Err("Uninstall cancelled".into())).unwrap();
        }
    }
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _time = clock::scoped_virtual(None);
    let state = AppState::new();
    let provider = Arc::new(Installer::default());
    state.set_services(provider.clone());
    state.set_page(Page::InstalledApps);
    let mut h = Harness::with_state(state);
    h.size = Size::new(1100., 700.);
    h.frame();
    h.click("inventory-search");
    h.app.on_text_input("Code Editor");
    h.frame();
    h.click("app-review");
    settle(&mut h);
    assert_eq!(
        h.property("app-confirm", "label"),
        "Continue in Windows Installer"
    );
    assert!(!h.visible("app-related-0"));
    assert!(!h.visible("app-removal-count"));
    assert_eq!(
        h.label_text("app-product-code"),
        "{A1234567-0000-1234-ABCD-1234567890AB}"
    );
    assert_eq!(h.label_text("app-meta-Publisher"), "Studio Tools");
    let confirm = h.rect("app-confirm");
    assert!(confirm.x + confirm.width <= h.size.width - 10.);
    if let Some(path) = std::env::var_os("TASKMANAGER_MSI_PREVIEW") {
        let mut fb = agg_gui::Framebuffer::new(1100, 700);
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        std::fs::write(
            path,
            agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 1100, 700).unwrap(),
        )
        .unwrap();
    }
    h.click("app-cancel");
    settle(&mut h);
    assert_eq!(provider.0.load(Ordering::SeqCst), 0);
    h.click("app-review");
    settle(&mut h);
    h.click("app-confirm");
    h.frame();
    assert_eq!(provider.0.load(Ordering::SeqCst), 1);
    assert_eq!(h.label_text("inventory-note"), "Uninstall cancelled");
    assert_eq!(h.label_text("app-name"), "Code Editor");
}

#[test]
fn package_review_includes_filtered_siblings_and_preserves_cancel() {
    package_review(false);
}

#[test]
fn rpm_review_includes_filtered_siblings_and_preserves_cancel() {
    package_review(true);
}

fn package_review(rpm: bool) {
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    use taskmanager_core::{
        platform::inventory::{
            apps::{Application, PackageSource, Removal},
            Reply, Report, Request,
        },
        ActionError, PlatformServices, ProcessKey,
    };
    #[derive(Default)]
    struct Packages(AtomicUsize, std::sync::Mutex<Option<Reply>>, bool);
    impl PlatformServices for Packages {
        fn is_demo(&self) -> bool {
            false
        }
        fn end_process(&self, _: ProcessKey, _: bool) -> Result<(), ActionError> {
            Err(ActionError::Unsupported)
        }
        fn open_url(&self, _: &str) -> Result<(), ActionError> {
            Err(ActionError::Unsupported)
        }
        fn request_inventory(&self, _: Request, reply: Reply) {
            let mut data = Report::default();
            for (i, (name, pkg)) in [
                ("Studio Editor", "studio:amd64"),
                ("Studio Viewer", "studio:amd64"),
                ("Calendar", "calendar"),
            ]
            .into_iter()
            .enumerate()
            {
                data.rows.push([
                    name.into(),
                    "3.1".into(),
                    "System".into(),
                    format!("/usr/share/applications/tool{i}.desktop"),
                ]);
                data.apps.push(Application {
                    identifier: format!("tool{i}"),
                    package_source: if self.2 {
                        PackageSource::Rpm
                    } else {
                        PackageSource::Debian
                    },
                    package: Some(if self.2 {
                        pkg.replace(":amd64", ".x86_64")
                    } else {
                        pkg.into()
                    }),
                    size: Some(268435456),
                    revision: (i < 2).then_some([12; 32]),
                    ..Default::default()
                });
            }
            reply.send(Ok(data)).unwrap();
        }
        fn uninstall(&self, item: Removal, reply: Reply) {
            assert_eq!(item.row[0], "Studio Editor");
            assert!(item.related.is_empty());
            self.0.fetch_add(1, Ordering::SeqCst);
            self.1.lock().unwrap().replace(reply);
        }
    }
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _time = clock::scoped_virtual(None);
    let state = AppState::new();
    let provider = Arc::new(Packages(Default::default(), Default::default(), rpm));
    state.set_theme(ThemeChoice::Dark);
    state.set_services(provider.clone());
    state.set_page(Page::InstalledApps);
    let mut h = Harness::with_state(state);
    h.size = Size::new(1100., 700.);
    h.frame();
    h.click("inventory-search");
    h.app.on_text_input("Editor");
    h.frame();
    assert_eq!(h.label_text("inventory-count"), "1 of 3 shown");
    h.click("app-review");
    settle(&mut h);
    assert_eq!(h.label_text("app-package-count"), "2 launchers");
    assert_eq!(h.label_text("app-removal-scope"), "All users");
    assert_eq!(h.property("app-confirm", "label"), "Remove package");
    assert_eq!(
        h.label_text("app-removal-title"),
        if rpm {
            "Remove studio.x86_64?"
        } else {
            "Remove studio:amd64?"
        }
    );
    assert_eq!(h.label_text("package-member-0"), "Studio Editor");
    assert_eq!(h.label_text("package-member-1"), "Studio Viewer");
    assert!(!h.visible("package-member-2"));
    assert!(!h.visible("app-related-0"));
    if let Some(path) = std::env::var_os(if rpm {
        "TASKMANAGER_RPM_PREVIEW"
    } else {
        "TASKMANAGER_PACKAGE_PREVIEW"
    }) {
        let mut fb = agg_gui::Framebuffer::new(1100, 700);
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        std::fs::write(
            path,
            agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 1100, 700).unwrap(),
        )
        .unwrap();
    }
    h.size = Size::new(860., 620.);
    h.frame();
    for id in ["app-package-count", "app-removal-scope"] {
        let label = agg_gui::widget::find_widget_by_id(h.app.root(), id)
            .unwrap()
            .as_any()
            .unwrap()
            .downcast_ref::<agg_gui::Label>()
            .unwrap();
        assert_eq!(label.shown_text(), label.text_str(), "{id}");
    }
    h.size = Size::new(1100., 700.);
    h.frame();
    h.click("app-cancel");
    clock::advance(Duration::from_millis(45));
    h.frame();
    assert!(h.visible("app-package-count"));
    assert!(!h.visible("app-review"));
    settle(&mut h);
    assert_eq!(provider.0.load(Ordering::SeqCst), 0);
    h.click("app-review");
    settle(&mut h);
    h.click("app-confirm");
    h.frame();
    assert_eq!(provider.0.load(Ordering::SeqCst), 1);
    assert_eq!(h.label_text("inventory-note"), "Removing package…");
    assert!(!h.visible("app-review"));
    assert!(h.visible("app-activity"));
    assert!(h.visible("app-package-count"), "review snapped shut");
    clock::advance(Duration::from_millis(90));
    h.frame();
    assert!(h.visible("app-package-count"));
    assert!(!h.visible("app-confirm"));
    let capture = |h: &mut Harness| {
        let mut fb = agg_gui::Framebuffer::new(1100, 700);
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        let rect = h.rect("app-activity");
        let pixels = fb.pixels_flipped();
        let y = 700 - (rect.y + rect.height / 2.) as usize;
        let start = (1100 * y + rect.x as usize) * 4;
        pixels[start..start + rect.width as usize * 4].to_vec()
    };
    let before = capture(&mut h);
    clock::advance(Duration::from_millis(180));
    h.frame();
    assert_ne!(before, capture(&mut h));
    provider
        .1
        .lock()
        .unwrap()
        .take()
        .unwrap()
        .send(Err("Uninstall cancelled".into()))
        .unwrap();
    h.frame();
    h.frame();
    assert!(!h.visible("app-activity"));
    assert!(h.visible("app-review"));
    assert_eq!(h.label_text("inventory-note"), "Uninstall cancelled");
    assert_eq!(h.label_text("app-name"), "Studio Editor");
    if rpm {
        h.click("app-review");
        settle(&mut h);
        h.click("app-confirm");
        let reason = "Would also remove other packages";
        provider
            .1
            .lock()
            .unwrap()
            .take()
            .unwrap()
            .send(Err(reason.into()))
            .unwrap();
        h.size = Size::new(860., 620.);
        settle(&mut h);
        h.frame();
        assert!(h.visible("app-dependency-notice"));
        let note = agg_gui::widget::find_widget_by_id(h.app.root(), "inventory-note")
            .unwrap()
            .as_any()
            .unwrap()
            .downcast_ref::<agg_gui::Label>()
            .unwrap();
        assert_eq!(note.shown_text(), reason);
        if let Some(path) = std::env::var_os("TASKMANAGER_DEPENDENCY_PREVIEW") {
            let mut fb = agg_gui::Framebuffer::new(860, 620);
            h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
            std::fs::write(
                path,
                agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 860, 620).unwrap(),
            )
            .unwrap();
        }
    }
}

#[test]
fn flatpak_review_distinguishes_the_same_app_in_two_scopes() {
    use std::sync::Arc;
    use taskmanager_core::{
        platform::inventory::{
            apps::{Application, PackageSource},
            Reply, Report, Request,
        },
        ActionError, PlatformServices, ProcessKey,
    };
    struct LinuxApps;
    impl PlatformServices for LinuxApps {
        fn is_demo(&self) -> bool {
            false
        }
        fn end_process(&self, _: ProcessKey, _: bool) -> Result<(), ActionError> {
            Err(ActionError::Unsupported)
        }
        fn open_url(&self, _: &str) -> Result<(), ActionError> {
            Err(ActionError::Unsupported)
        }
        fn request_inventory(&self, _: Request, reply: Reply) {
            let mut data = Report::default();
            for (source, label) in [
                (PackageSource::FlatpakUser, "User"),
                (PackageSource::FlatpakSystem, "System"),
            ] {
                let reference = "app/org.example.Editor/x86_64/stable";
                data.rows.push([
                    "Studio Editor".into(),
                    "3.1".into(),
                    label.into(),
                    format!("Flatpak · {label} · {reference}"),
                ]);
                data.apps.push(Application {
                    identifier: "org.example.Editor".into(),
                    package: Some(reference.into()),
                    package_source: source,
                    size: Some(268435456),
                    revision: Some([12; 32]),
                    ..Default::default()
                });
            }
            data.rows.push([
                "Viewer".into(),
                "2.7-1".into(),
                "System".into(),
                "/usr/share/applications/viewer.desktop".into(),
            ]);
            data.apps.push(Application {
                identifier: "viewer".into(),
                package: Some("studio-viewer.x86_64".into()),
                package_source: PackageSource::Rpm,
                publisher: "Studio Tools".into(),
                size: Some(362807296),
                ..Default::default()
            });
            reply.send(Ok(data)).unwrap();
        }
    }
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _time = clock::scoped_virtual(None);
    let state = AppState::new();
    state.set_services(Arc::new(LinuxApps));
    state.set_page(Page::InstalledApps);
    let mut h = Harness::with_state(state);
    h.size = Size::new(1100., 700.);
    h.frame();
    let click = |h: &mut Harness, x, y| {
        h.app.on_mouse_move(x, y);
        h.app
            .on_mouse_down(x, y, agg_gui::MouseButton::Left, Default::default());
        h.app
            .on_mouse_up(x, y, agg_gui::MouseButton::Left, Default::default());
        h.app.on_mouse_move(0., 0.);
        h.frame();
    };
    click(&mut h, 280., 178.);
    click(&mut h, 280., 220.);
    assert!(h.label_text("app-marked").contains("512.0 MB"));
    click(&mut h, 385., 178.);
    h.click("app-review");
    settle(&mut h);
    assert!(!h.visible("flatpak-authorization"));
    assert_eq!(h.label_text("app-removal-scope"), "Current user");
    assert_eq!(h.property("app-confirm", "label"), "Remove Flatpak");
    assert_eq!(
        h.label_text("flatpak-scope"),
        "Removes this app for your account only."
    );
    assert_eq!(
        h.label_text("flatpak-ref"),
        "app/org.example.Editor/x86_64/stable"
    );
    assert_eq!(
        h.label_text("flatpak-retained"),
        "System copy stays installed"
    );
    if let Some(path) = std::env::var_os("TASKMANAGER_FLATPAK_PREVIEW") {
        let mut fb = agg_gui::Framebuffer::new(1100, 700);
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        std::fs::write(
            path,
            agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 1100, 700).unwrap(),
        )
        .unwrap();
    }
    click(&mut h, 385., 220.);
    settle(&mut h);
    assert!(!h.visible("app-confirm"));
    assert_eq!(
        h.label_text("flatpak-scope"),
        "Removes this app for all users."
    );
    assert_eq!(
        h.label_text("flatpak-retained"),
        "Your personal copy stays installed"
    );
    assert_eq!(
        h.label_text("flatpak-authorization"),
        "The system may ask for authorization."
    );
    click(&mut h, 385., 262.);
    settle(&mut h);
    assert!(!h.visible("app-review"));
    assert_eq!(h.label_text("app-meta-Publisher"), "Studio Tools");
}

#[test]
fn confirmation_waits_for_the_last_frame_and_honors_motion_off() {
    let _time = clock::scoped_virtual(None);
    let mut h = open();
    h.click("app-review");
    clock::advance(Duration::from_millis(205));
    h.frame();
    h.click("app-confirm");
    h.frame();
    assert!(h.visible("app-cancel"));
    h.click("app-cancel");
    settle(&mut h);
    h.state
        .edit_settings(|s| s.motion = taskmanager_core::settings::Motion::Off);
    h.frame();
    h.click("app-review");
    h.click("app-confirm");
    h.frame();
    assert_eq!(h.label_text("inventory-count"), "3 of 3 shown");
}

#[test]
fn cancel_fades_the_disabled_actions_before_restoring_uninstall() {
    let _time = clock::scoped_virtual(None);
    let mut h = open();
    h.click("app-review");
    settle(&mut h);
    h.click("app-cancel");
    clock::advance(Duration::from_millis(45));
    h.frame();
    assert!(h.visible("app-confirm"));
    assert!(!h.visible("app-review"));
    h.click("app-confirm");
    clock::advance(Duration::from_millis(85));
    h.frame();
    assert!(!h.visible("app-confirm"));
    assert!(!h.visible("app-review"));
    settle(&mut h);
    assert!(h.visible("app-review"));
    assert_eq!(h.label_text("inventory-count"), "4 of 4 shown");
}

#[test]
fn msix_review_names_current_user_package_and_warns_before_removal() {
    use std::sync::{Arc, Mutex};
    use taskmanager_core::{
        platform::inventory::{
            apps::{Application, PackageSource, Removal},
            Reply, Report, Request,
        },
        ActionError, PlatformServices, ProcessKey,
    };
    const ID: &str = "Studio.Editor_3.2.0.0_x64__8wekyb3d8bbwe";
    #[derive(Default)]
    struct Store(Mutex<Vec<Removal>>);
    impl PlatformServices for Store {
        fn is_demo(&self) -> bool {
            false
        }
        fn end_process(&self, _: ProcessKey, _: bool) -> Result<(), ActionError> {
            Err(ActionError::Unsupported)
        }
        fn open_url(&self, _: &str) -> Result<(), ActionError> {
            Err(ActionError::Unsupported)
        }
        fn request_inventory(&self, _: Request, reply: Reply) {
            reply
                .send(Ok(Report {
                    rows: vec![["Studio Editor", "3.2.0.0", "User", ID].map(str::to_owned)],
                    apps: vec![Application {
                        package_source: PackageSource::Msix,
                        package: Some(ID.into()),
                        identifier: "Studio.Editor".into(),
                        publisher: "Studio Tools".into(),
                        revision: Some([17; 32]),
                        ..Default::default()
                    }],
                    ..Default::default()
                }))
                .unwrap();
        }
        fn uninstall(&self, choice: Removal, reply: Reply) {
            self.0.lock().unwrap().push(choice);
            reply
                .send(Ok(Report {
                    note: "Uninstalled".into(),
                    ..Default::default()
                }))
                .unwrap();
        }
    }
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    let provider = Arc::new(Store::default());
    state.set_services(provider.clone());
    state.set_page(Page::InstalledApps);
    let mut h = Harness::with_state(state);
    h.size = Size::new(800., 600.);
    h.frame();
    h.click("app-review");
    settle(&mut h);
    assert_eq!(h.label_text("app-removal-title"), "Remove Studio Editor?");
    assert_eq!(h.label_text("app-removal-scope"), "Current user");
    assert_eq!(h.label_text("msix-reference").replace('\n', ""), ID);
    assert_eq!(
        h.label_text("msix-warning"),
        "Local app data may be deleted."
    );
    assert_eq!(h.property("app-confirm", "label"), "Remove app");
    assert!(!h.visible("app-package-count"));
    assert!(h.rect("msix-warning").y > 40.);
    assert!(h.rect("app-confirm").x + h.rect("app-confirm").width < h.size.width);
    if let Some(path) = std::env::var_os("TASKMANAGER_MSIX_PREVIEW") {
        let mut fb = agg_gui::Framebuffer::new(800, 600);
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        std::fs::write(
            path,
            agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 800, 600).unwrap(),
        )
        .unwrap();
    }
    h.click("app-cancel");
    settle(&mut h);
    assert!(provider.0.lock().unwrap().is_empty());
    h.click("app-review");
    settle(&mut h);
    h.click("app-confirm");
    h.frame();
    let requests = provider.0.lock().unwrap();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].row[3], ID);
    assert_eq!(requests[0].revision, [17; 32]);
    assert!(requests[0].related.is_empty());
    assert_eq!(h.label_text("inventory-note"), "Uninstalled");
}
