//! Exercise the native worker through Services on a disposable Linux runner.
//! scripts/check-systemd.sh supplies the runtime-only job and owns cleanup.
use crate::platform::tests::ui::{click, frame, text};
use agg_gui::{ui_thread, widget::find_widget_screen_rect, App, Framebuffer, MouseButton};
use std::{
    process::Command,
    sync::Arc,
    thread::sleep,
    time::{Duration, Instant},
};
use taskmanager_core::{build_app, install_theme_and_fonts, AppState, Page};

fn wait(app: &mut App, fb: &mut Framebuffer) -> String {
    let start = Instant::now();
    loop {
        frame(app, fb);
        let note = text(app, "inventory-note");
        if !matches!(
            note.as_str(),
            "Reading inventory…" | "Waiting for the service manager…"
        ) {
            return note;
        }
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "stalled at {note}"
        );
        sleep(Duration::from_millis(30));
    }
}

#[test]
fn hosted_user_service_controls() {
    let Ok(name) = std::env::var("TASKMANAGER_CI_UNIT") else {
        return;
    };
    assert_eq!(
        std::env::var("RUNNER_ENVIRONMENT").as_deref(),
        Ok("github-hosted")
    );
    let suffix = name.strip_prefix("taskmanager-ci-").unwrap();
    assert!(suffix.len() == 8 && suffix.bytes().all(|c| c.is_ascii_alphanumeric()));
    let unit = format!("{name}.service");
    let property = |field| {
        super::output(
            "/usr/bin/systemctl",
            &["--user", "show", "--value", "--property", field, &unit],
        )
        .unwrap()
        .trim()
        .to_owned()
    };
    assert_eq!(
        property("FragmentPath"),
        format!(
            "/run/user/{}/systemd/user/{unit}",
            super::output("/usr/bin/id", &["-u"]).unwrap().trim()
        )
    );
    assert_eq!(property("UnitFileState"), "static");
    let pid = || property("MainPID").parse::<u32>().unwrap();
    let initial = pid();
    assert_ne!(initial, 0);
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.set_services(Arc::new(crate::platform::native_platform().1));
    state.start_native(Default::default());
    state.set_page(Page::Services);
    let mut app = build_app(&state, &install_theme_and_fonts(1.).unwrap());
    let mut fb = Framebuffer::new(1100, 700);
    let ready = wait(&mut app, &mut fb);
    assert_eq!(
        ready,
        "User and system services · Controls apply to user jobs"
    );
    click(&mut app, &mut fb, "inventory-search");
    app.on_text_input(&name);
    frame(&mut app, &mut fb);
    assert!(text(&app, "inventory-count").starts_with("1 of "));
    let r = find_widget_screen_rect(app.root(), "inventory-search").unwrap();
    let (x, y) = (r.x + 65., 700. - r.y + 158.);
    app.on_mouse_move(x, y);
    app.on_mouse_down(x, y, MouseButton::Left, Default::default());
    app.on_mouse_up(x, y, MouseButton::Left, Default::default());
    frame(&mut app, &mut fb);
    let verify = |app: &App, expected: u32| {
        let state = if expected == 0 { "Stopped" } else { "Running" };
        let value = if expected == 0 {
            "—".into()
        } else {
            expected.to_string()
        };
        assert_eq!(
            text(app, "service-selection"),
            format!("{name}   ·   {state}")
        );
        assert!(text(app, "service-detail")
            .starts_with(&format!("systemd · user   ·   PID {value}   ·")));
    };
    verify(&app, initial);
    click(&mut app, &mut fb, "service-stop");
    click(&mut app, &mut fb, "service-cancel");
    assert_eq!(pid(), initial);

    // Replacing the process while its confirmation is open must leave the
    // replacement running and refresh the displayed identity.
    click(&mut app, &mut fb, "service-stop");
    assert!(Command::new("/usr/bin/systemctl")
        .args(["--user", "restart", &unit])
        .status()
        .unwrap()
        .success());
    let replacement = pid();
    assert_ne!(replacement, initial);
    click(&mut app, &mut fb, "service-apply");
    assert_eq!(
        wait(&mut app, &mut fb),
        "Service changed. Refresh and try again."
    );
    assert_eq!(pid(), replacement);
    verify(&app, replacement);
    eprintln!("Cancellation and stale confirmation preserved the user job");

    let mut previous = replacement;
    for button in ["service-restart", "service-stop", "service-start"] {
        click(&mut app, &mut fb, button);
        click(&mut app, &mut fb, "service-apply");
        assert_eq!(wait(&mut app, &mut fb), ready);
        let current = pid();
        assert_eq!(current == 0, button == "service-stop");
        assert_ne!(current, previous);
        verify(&app, current);
        eprintln!("{button} verified against systemctl, PID {current}");
        previous = current;
        sleep(Duration::from_millis(250));
        frame(&mut app, &mut fb);
        if current == 0 {
            // The manager can collect the idle job between the action and
            // a manual refresh. The next Start must use the fresh revision.
            let loaded = super::output(
                "/usr/bin/systemctl",
                &["--user", "--all", "--no-legend", "list-units", "*.service"],
            )
            .unwrap()
            .contains(&unit);
            click(&mut app, &mut fb, "inventory-refresh");
            assert_eq!(wait(&mut app, &mut fb), ready);
            verify(&app, 0);
            assert_eq!(pid(), 0);
            eprintln!("Refresh preserved the stopped job, previously loaded = {loaded}");
        }
    }
    assert_eq!(property("UnitFileState"), "static");
    ui_thread::unbind_current_thread();
}
