//! Exercise Startup Apps through the native worker. A child process gets a
//! disposable HOME so its fixture is invisible to the real login manager.
use super::*;
use crate::platform::{native_platform, tests::ui, NativeServices};
use agg_gui::{clock, widget::find_widget_by_id, App, Framebuffer};
use std::{
    io::Write,
    sync::Arc,
    time::{Duration, Instant},
};
use taskmanager_core::{
    build_app, install_theme_and_fonts,
    platform::inventory::{Reply, Request, Row},
    settings::Motion,
    ActionError, AppState, Page, PlatformServices, ProcessKey,
};

struct Guard {
    native: NativeServices,
    row: Row,
    revision: [u8; 32],
    hosted: bool,
}

impl PlatformServices for Guard {
    fn is_demo(&self) -> bool {
        false
    }
    fn open_url(&self, _: &str) -> Result<(), ActionError> {
        Err(ActionError::Unsupported)
    }
    fn end_process(&self, _: ProcessKey, _: bool) -> Result<(), ActionError> {
        Err(ActionError::Unsupported)
    }
    fn request_inventory(&self, request: Request, reply: Reply) {
        assert_eq!(request, Request::Startup);
        self.native.request_inventory(request, reply);
    }
    fn change_startup(&self, change: StartupChange, reply: Reply) {
        assert_eq!(change.row, self.row);
        assert_eq!(change.revision, self.revision);
        if self.hosted {
            self.native.change_startup(change, reply);
        } else {
            // Local runs exercise stale review only. Even if validation
            // regresses, the callback cannot change any launchd setting.
            reply
                .send(apply(change, read, |_, _| panic!("accepted stale review")))
                .unwrap();
        }
    }
}

fn wait(app: &mut App, fb: &mut Framebuffer, expected: &str) {
    let start = Instant::now();
    loop {
        ui::frame(app, fb);
        if ui::text(app, "inventory-note") == expected {
            return;
        }
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "waiting for {expected}"
        );
        std::thread::sleep(Duration::from_millis(25));
    }
}

fn action(app: &App, expected: &str) {
    let button = find_widget_by_id(app.root(), "startup-toggle").expect("editable selection");
    assert!(button
        .properties()
        .iter()
        .any(|(key, value)| *key == "label" && value == expected));
}

#[test]
fn mac_login_review() {
    let Ok(mode) = std::env::var("TASKMANAGER_CHECK_MAC_REVIEW") else {
        return;
    };
    let hosted = match mode.as_str() {
        "hosted" => {
            assert_eq!(
                std::env::var("RUNNER_ENVIRONMENT").as_deref(),
                Ok("github-hosted")
            );
            assert_eq!(std::env::var("GITHUB_ACTIONS").as_deref(), Ok("true"));
            true
        }
        "read" => false,
        _ => panic!("unknown review mode"),
    };
    let Ok(home) = std::env::var("TASKMANAGER_REVIEW_HOME") else {
        let root = tempfile::Builder::new()
            .prefix("tm-login-")
            .tempdir()
            .unwrap();
        let status = Command::new(std::env::current_exe().unwrap())
            .env("HOME", root.path())
            .env("TASKMANAGER_REVIEW_HOME", root.path())
            .args([
                "--exact",
                std::thread::current().name().unwrap(),
                "--nocapture",
            ])
            .status()
            .unwrap();
        assert!(status.success());
        assert!(root.path().join("verified").is_file());
        return;
    };
    let root = PathBuf::from(home);
    assert_eq!(dirs::home_dir().unwrap(), root);
    assert_eq!(root.parent().unwrap(), std::env::temp_dir());
    assert!(root
        .file_name()
        .unwrap()
        .to_str()
        .unwrap()
        .starts_with("tm-login-"));
    let folder = root.join("Library/LaunchAgents");
    fs::create_dir_all(&folder).unwrap();
    let mut file = tempfile::Builder::new()
        .prefix("review-")
        .suffix(".plist")
        .tempfile_in(folder)
        .unwrap();
    let label = format!(
        "org.taskmanager.{}",
        file.path().file_stem().unwrap().to_str().unwrap()
    );
    // A loaded service can exist without a plist in any scanned directory.
    let jobs = Command::new("/bin/launchctl").arg("list").output().unwrap();
    assert!(jobs.status.success());
    assert!(!String::from_utf8(jobs.stdout)
        .unwrap()
        .lines()
        .any(|line| line.split_whitespace().last() == Some(label.as_str())));
    let domain = domain();
    let setting = || overrides(&domain).expect("GUI domain").get(&label).copied();
    assert_eq!(setting(), None);
    let plist = format!(
        r#"<plist version="1.0"><dict><key>Label</key><string>{label}</string><key>Program</key><string>/usr/bin/true</string></dict></plist>"#
    );
    file.write_all(plist.as_bytes()).unwrap();
    let report = read();
    let row = report.rows.iter().find(|r| r[0] == label).unwrap().clone();
    assert_eq!(PathBuf::from(&row[3]), file.path());
    let item = report.startup[&row[3]];
    assert!(item.editable && item.enabled);
    let ready = &report.note;
    let _clock = clock::scoped_virtual(None);
    agg_gui::ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.set_services(Arc::new(Guard {
        native: native_platform().1,
        row: row.clone(),
        revision: item.revision,
        hosted,
    }));
    state.start_native(Default::default());
    state.edit_settings(|s| s.motion = Motion::Fps60);
    state.set_page(Page::StartupApps);
    let mut app = build_app(&state, &install_theme_and_fonts(1.).unwrap());
    let mut fb = Framebuffer::new(1100, 700);
    wait(&mut app, &mut fb, ready);
    ui::click(&mut app, &mut fb, "inventory-search");
    app.on_text_input(&label);
    clock::advance(Duration::from_secs(1));
    ui::frame(&mut app, &mut fb);
    assert!(ui::text(&app, "inventory-count").starts_with("1 of "));
    let r = agg_gui::widget::find_widget_screen_rect(app.root(), "inventory-search").unwrap();
    let (x, y) = (r.x + 36., 700. - r.y + 158.);
    app.on_mouse_move(x, y);
    app.on_mouse_down(x, y, agg_gui::MouseButton::Left, Default::default());
    app.on_mouse_up(x, y, agg_gui::MouseButton::Left, Default::default());
    ui::frame(&mut app, &mut fb);
    assert!(ui::text(&app, "startup-selection").starts_with(&format!("Disable {label}?")));
    ui::click(&mut app, &mut fb, "startup-cancel");
    action(&app, "Disable");
    assert_eq!(setting(), None);

    // Same visible definition, different bytes between review and confirm.
    ui::click(&mut app, &mut fb, "startup-toggle");
    file.write_all(b"\n").unwrap();
    ui::click(&mut app, &mut fb, "startup-apply");
    wait(
        &mut app,
        &mut fb,
        "Startup entry changed. Refresh and try again.",
    );
    assert_eq!(setting(), None);
    assert!(find_widget_by_id(app.root(), "startup-toggle").is_none());
    assert_eq!(ui::text(&app, "startup-read-only"), "Last known state");
    file.as_file().set_len(plist.len() as u64).unwrap();
    ui::click(&mut app, &mut fb, "inventory-refresh");
    wait(&mut app, &mut fb, ready);
    action(&app, "Disable");
    eprintln!("Verified startup cancellation, stale definition rejection and recovery");
    for (enabled, verb, next) in [(false, "Disable", "Enable"), (true, "Enable", "Disable")] {
        if hosted {
            ui::click(&mut app, &mut fb, "startup-toggle");
            assert!(ui::text(&app, "startup-selection").starts_with(&format!("{verb} {label}?")));
            ui::click(&mut app, &mut fb, "startup-apply");
        } else {
            // Exercise the same animation after an external change to the
            // private fixture. Local tests never send commands to launchd.
            let updated = if enabled {
                plist.clone()
            } else {
                plist.replace("</dict>", "<key>Disabled</key><true/></dict>")
            };
            fs::write(file.path(), updated).unwrap();
            ui::click(&mut app, &mut fb, "inventory-refresh");
        }
        wait(&mut app, &mut fb, ready);
        action(&app, next);
        if hosted {
            assert_eq!(setting(), Some(enabled));
            assert_eq!(fs::read_to_string(file.path()).unwrap(), plist);
        } else {
            assert_eq!(setting(), None);
        }
        // Only sample the switch track, away from the text and card fades.
        let mut track = |ms| {
            clock::advance(Duration::from_millis(ms));
            ui::frame(&mut app, &mut fb);
            let pixels = fb.pixels_flipped();
            pixels[(260 * 1100 + 273) * 4..(260 * 1100 + 303) * 4].to_vec()
        };
        let start = track(0);
        let mid = track(70);
        let end = track(140);
        assert!(
            start != mid && mid != end && start != end,
            "switch skipped its slide"
        );
        assert_eq!(end, track(50));
        ui::click(&mut app, &mut fb, "inventory-refresh");
        wait(&mut app, &mut fb, ready);
        action(&app, next);
        eprintln!("Verified Startup Apps switch motion and refresh, enabled = {enabled}, hosted = {hosted}");
    }
    fs::write(root.join("verified"), []).unwrap();
}
