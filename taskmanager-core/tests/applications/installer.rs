//! Windows Installer confirmation stays readable and usable after a resize.
use super::*;
use taskmanager_core::language::Language;

#[test]
fn installer_review_is_explicit_and_never_offers_trash_or_related_files() {
    check(Language::English);
}

#[test]
fn installer_review_in_spanish_fits_the_compact_window() {
    check(Language::Spanish);
}

fn check(language: Language) {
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
    state.edit_settings(|s| s.language = language);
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
        language.text("Continue in Windows Installer")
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
    if language == Language::English {
        capture(&mut h, "TASKMANAGER_MSI_PREVIEW");
    }
    h.size = Size::new(800., 600.);
    h.frame();
    capture(
        &mut h,
        if language == Language::English {
            "TASKMANAGER_MSI_COMPACT"
        } else {
            "TASKMANAGER_MSI_SPANISH"
        },
    );
    let warning = h.rect("app-installer-warning");
    assert!(warning.height > 25. && warning.y > 40., "{warning:?}");
    assert!(h.rect("app-product-code").y > warning.y);
    assert!(h.rect("app-cancel").y > h.rect("app-confirm").y);
    let compact = h.rect("app-confirm");
    assert!(
        compact.x + compact.width <= h.size.width - 34.,
        "{compact:?}"
    );
    assert!(
        compact.width >= confirm.width,
        "clipped installer button {compact:?}"
    );
    h.click("app-cancel");
    settle(&mut h);
    assert_eq!(provider.0.load(Ordering::SeqCst), 0);
    h.click("app-review");
    settle(&mut h);
    h.click("app-confirm");
    h.frame();
    assert_eq!(provider.0.load(Ordering::SeqCst), 1);
    assert_eq!(
        h.label_text("inventory-note"),
        language.text("Uninstall cancelled")
    );
    assert_eq!(h.label_text("app-name"), "Code Editor");
}

fn capture(h: &mut Harness, key: &str) {
    if let Some(path) = std::env::var_os(key) {
        let (w, height) = (h.size.width as u32, h.size.height as u32);
        let mut fb = agg_gui::Framebuffer::new(w, height);
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        std::fs::write(
            path,
            agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), w, height).unwrap(),
        )
        .unwrap();
    }
}
