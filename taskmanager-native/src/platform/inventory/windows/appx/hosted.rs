//! Exercise cancellation and actual removal only for the signed, one-use
//! package built by scripts/check-msix.ps1 on a disposable Windows runner.
use crate::platform::tests::ui;
use agg_gui::{ui_thread, Framebuffer};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use taskmanager_core::{build_app, install_theme_and_fonts, settings::Motion, AppState, Page};

#[test]
fn hosted_msix_review_and_removal() {
    let Ok(nonce) = std::env::var("TASKMANAGER_CI_MSIX") else {
        return;
    };
    assert_eq!(std::env::var("GITHUB_ACTIONS").as_deref(), Ok("true"));
    assert_eq!(
        std::env::var("RUNNER_ENVIRONMENT").as_deref(),
        Ok("github-hosted")
    );
    assert_eq!(nonce.len(), 32);
    assert!(nonce.bytes().all(|c| c.is_ascii_hexdigit()));
    let name = format!("TaskManager.CI.{nonce}");
    let title = format!("TaskManager CI {}", &nonce[..8]);
    let id = std::env::var("TASKMANAGER_CI_MSIX_ID").unwrap();
    assert_eq!(super::identity(&id), Some((name.as_str(), "1.0.0.0")));
    let verify = || {
        let report = super::list().unwrap();
        let mut matching = report
            .apps
            .iter()
            .enumerate()
            .filter(|(_, app)| app.identifier == name);
        let (i, app) = matching.next().expect("fixture must have a Start entry");
        assert!(matching.next().is_none() && app.revision.is_some());
        assert_eq!(app.publisher, format!("CN={name}"));
        assert_eq!(
            report.rows[i],
            [title.as_str(), "1.0.0.0", "User", id.as_str()].map(String::from)
        );
    };
    verify();
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.set_services(Arc::new(crate::platform::native_platform().1));
    state.edit_settings(|p| p.motion = Motion::Off);
    state.set_page(Page::InstalledApps);
    let mut app = build_app(&state, &install_theme_and_fonts(1.).unwrap());
    let mut fb = Framebuffer::new(1100, 700);
    ui::frame(&mut app, &mut fb);
    ui::click(&mut app, &mut fb, "inventory-search");
    app.on_text_input(&name);
    let wait = |app: &mut agg_gui::App, fb: &mut Framebuffer, pending: &str| {
        let start = Instant::now();
        loop {
            ui::frame(app, fb);
            let note = ui::text(app, "inventory-note");
            if note != pending {
                return note;
            }
            assert!(
                start.elapsed() < Duration::from_secs(60),
                "stalled at {pending}"
            );
            std::thread::sleep(Duration::from_millis(80));
        }
    };
    wait(&mut app, &mut fb, "Reading inventory…");
    for button in ["app-cancel", "app-confirm"] {
        assert_eq!(ui::text(&app, "app-name"), title);
        ui::click(&mut app, &mut fb, "app-review");
        assert_eq!(ui::text(&app, "app-removal-scope"), "Current user");
        assert_eq!(ui::text(&app, "msix-reference").replace('\n', ""), id);
        assert_eq!(
            ui::text(&app, "msix-warning"),
            "Local app data may be deleted."
        );
        ui::click(&mut app, &mut fb, button);
        if button == "app-cancel" {
            verify();
            eprintln!("Cancelled MSIX review and verified the original registration");
        }
    }
    assert_eq!(wait(&mut app, &mut fb, "Removing package…"), "Uninstalled");
    assert!(ui::text(&app, "inventory-count").starts_with("0 of "));
    eprintln!("Confirmed MSIX removal and verified the refreshed list");
}
