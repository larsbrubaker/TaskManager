//! Follow a live job through the read-only Services view and refresh.
//! This test never issues a service command or logs names from the listing.
use super::{
    ui::{click, frame, text},
    *,
};
use agg_gui::{
    widget::{find_widget_by_id, find_widget_screen_rect},
    App, Framebuffer, MouseButton,
};
use taskmanager_core::{build_app, install_theme_and_fonts, AppState, Page};

#[cfg(target_os = "macos")]
const NOTE: &str = "Jobs visible to the current launchd session";
#[cfg(windows)]
const NOTE: &str = "Windows services";

fn report_ready(note: &str) -> Result<bool, &'static str> {
    if note == NOTE {
        return Ok(true);
    }
    if note == "Reading inventory…" {
        return Ok(false);
    }
    // The raw provider error can include paths and service names.
    let error = note
        .strip_prefix("Refresh failed. Showing previous results. · ")
        .unwrap_or(note);
    Err(match error {
        "Inventory worker stopped" => "worker stopped",
        "Incomplete Windows service listing" => "incomplete listing",
        "Unrecognized Windows service listing" => "malformed listing",
        "Duplicate Windows service name" => "ambiguous listing",
        _ => "provider error",
    })
}

#[test]
fn service_report_status_distinguishes_failures_from_a_slow_read() {
    assert_eq!(report_ready("Reading inventory…"), Ok(false));
    assert_eq!(report_ready(NOTE), Ok(true));
    for prefix in ["", "Refresh failed. Showing previous results. · "] {
        assert_eq!(
            report_ready(&format!("{prefix}Incomplete Windows service listing")),
            Err("incomplete listing")
        );
        assert_eq!(
            report_ready(&format!("{prefix}private provider output")),
            Err("provider error")
        );
    }
}

fn wait(app: &mut App, fb: &mut Framebuffer, phase: &str) {
    let start = Instant::now();
    loop {
        frame(app, fb);
        let elapsed = start.elapsed();
        match report_ready(&text(app, "inventory-note")) {
            Ok(true) => {
                eprintln!("Services {phase} completed in {elapsed:?}");
                return;
            }
            Ok(false) => {}
            Err(reason) => panic!("Services {phase} failed after {elapsed:?} ({reason})"),
        }
        assert!(
            elapsed < Duration::from_secs(20),
            "Services {phase} still reading after {elapsed:?}"
        );
        sleep(Duration::from_millis(30));
    }
}

#[test]
fn live_services_selection_survives_refresh() {
    if std::env::var_os("TASKMANAGER_CHECK_SERVICES").is_none() {
        return;
    }
    let (job, pid) = running_job();
    agg_gui::ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let (_, services) = native_platform();
    let state = AppState::new();
    state.set_services(Arc::new(services));
    state.start_native(Default::default());
    state.set_page(Page::Services);
    let mut app = build_app(&state, &install_theme_and_fonts(1.).unwrap());
    let mut fb = Framebuffer::new(1100, 700);
    wait(&mut app, &mut fb, "initial load");
    click(&mut app, &mut fb, "inventory-search");
    app.on_text_input(job);
    frame(&mut app, &mut fb);
    assert!(text(&app, "inventory-count").starts_with("1 of "));
    let r = find_widget_screen_rect(app.root(), "inventory-search").unwrap();
    let (x, y) = (r.x + 65., 700. - r.y + 158.);
    app.on_mouse_move(x, y);
    app.on_mouse_down(x, y, MouseButton::Left, Default::default());
    app.on_mouse_up(x, y, MouseButton::Left, Default::default());
    frame(&mut app, &mut fb);
    let verify = |app: &App| {
        let title = text(app, "service-selection");
        assert!(title.ends_with("Running"));
        #[cfg(target_os = "macos")]
        assert!(title.starts_with(job));
        #[cfg(windows)]
        assert!(text(app, "service-detail").starts_with(job));
        assert!(text(app, "service-detail").contains(&format!("PID {pid}   ·")));
        for id in [
            "service-start",
            "service-stop",
            "service-restart",
            "service-apply",
        ] {
            assert!(find_widget_by_id(app.root(), id).is_none());
        }
    };
    verify(&app);
    click(&mut app, &mut fb, "inventory-refresh");
    wait(&mut app, &mut fb, "refresh");
    verify(&app);
    agg_gui::ui_thread::unbind_current_thread();
}

#[cfg(target_os = "macos")]
fn running_job() -> (&'static str, u32) {
    let listing = Command::new("/bin/launchctl").arg("list").output().unwrap();
    assert!(listing.status.success());
    let text_rows = String::from_utf8(listing.stdout).unwrap();
    [
        "com.apple.Dock.agent",
        "com.apple.Finder",
        "com.apple.SystemUIServer.agent",
    ]
    .into_iter()
    .find_map(|label| {
        let mut matches = text_rows.lines().filter(|line| line.contains(label));
        let mut fields = matches.next()?.split_whitespace();
        let pid = fields.next()?.parse::<u32>().ok()?;
        (fields.nth(1) == Some(label) && matches.next().is_none()).then_some((label, pid))
    })
    .expect("need a running Dock, Finder or SystemUIServer in the GUI session")
}

#[cfg(windows)]
fn running_job() -> (&'static str, u32) {
    // Compare the CIM report with the process hosting Remote Procedure Call.
    // Its internal name is independent of the Windows display language.
    let tool = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap())
        .join("System32")
        .join("tasklist.exe");
    let output = Command::new(tool)
        .args(["/fi", "SERVICES eq RpcSs", "/fo", "csv", "/nh"])
        .output()
        .unwrap();
    assert!(output.status.success());
    let rows = String::from_utf8_lossy(&output.stdout);
    let mut matches = rows.lines().filter(|line| !line.is_empty());
    let pid = matches
        .next()
        .unwrap()
        .split(',')
        .nth(1)
        .unwrap()
        .trim_matches('"')
        .parse::<u32>()
        .unwrap();
    assert!(pid > 0 && matches.next().is_none());
    ("RpcSs", pid)
}
