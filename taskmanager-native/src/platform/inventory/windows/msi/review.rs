//! Run the real search, review and registration recheck. The final callback
//! can only return cancellation and never starts the system uninstaller.
use super::{remove, Removal, Report};
use crate::platform::tests::ui;
use agg_gui::{ui_thread, Framebuffer};
use std::sync::Arc;
use taskmanager_core::{
    build_app, install_theme_and_fonts,
    platform::inventory::{Reply, Request},
    settings::Motion,
    ActionError, AppState, Page, PlatformServices, ProcessKey,
};

struct Review {
    report: Report,
    id: String,
    refresh: fn() -> Result<Report, String>,
}

impl PlatformServices for Review {
    fn is_demo(&self) -> bool {
        false
    }
    fn end_process(&self, _: ProcessKey, _: bool) -> Result<(), ActionError> {
        Err(ActionError::Unsupported)
    }
    fn open_url(&self, _: &str) -> Result<(), ActionError> {
        Err(ActionError::Unsupported)
    }
    fn request_inventory(&self, request: Request, reply: Reply) {
        assert_eq!(request, Request::Applications);
        reply.send(Ok(self.report.clone())).unwrap();
    }
    fn uninstall(&self, choice: Removal, reply: Reply) {
        let result = remove(choice, self.refresh, |id| {
            assert!(self.id.eq_ignore_ascii_case(id));
            Ok(1602)
        });
        reply.send(result).unwrap();
    }
}

fn exercise(report: Report, refresh: fn() -> Result<Report, String>) {
    assert_eq!(report.rows.len(), report.apps.len());
    let index = report
        .apps
        .iter()
        .position(|a| a.windows_installer && a.revision.is_some())
        .expect("need a unique Windows Installer product with a matching name and version");
    let id = report.apps[index].identifier.clone();
    let name = report.rows[index][0].clone();
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.set_services(Arc::new(Review {
        report,
        id: id.clone(),
        refresh,
    }));
    state.edit_settings(|p| p.motion = Motion::Off);
    state.set_page(Page::InstalledApps);
    let mut app = build_app(&state, &install_theme_and_fonts(1.).unwrap());
    let mut fb = Framebuffer::new(1100, 700);
    ui::frame(&mut app, &mut fb);
    ui::click(&mut app, &mut fb, "inventory-search");
    app.on_text_input(&id);
    ui::frame(&mut app, &mut fb);
    assert_eq!(ui::text(&app, "app-name"), name);
    assert_eq!(ui::text(&app, "app-product-code"), id);
    ui::click(&mut app, &mut fb, "app-review");
    ui::click(&mut app, &mut fb, "app-confirm");
    ui::frame(&mut app, &mut fb);
    assert_eq!(ui::text(&app, "inventory-note"), "Uninstall cancelled");
    assert_eq!(ui::text(&app, "app-name"), name);
}

#[cfg(windows)]
#[test]
fn live_installer_registration_reaches_review_and_recheck() {
    if std::env::var_os("TASKMANAGER_CHECK_MSI").is_none() {
        return;
    }
    let (send, receive) = std::sync::mpsc::channel();
    crate::platform::native_platform()
        .1
        .request_inventory(Request::Applications, send);
    let report = receive
        .recv_timeout(std::time::Duration::from_secs(90))
        .unwrap()
        .unwrap();
    exercise(report, || super::super::local(Request::Applications));
}

#[test]
fn installer_review_finds_the_product_even_when_install_locations_are_empty() {
    fn read() -> Result<Report, String> {
        let text = "First\t1\tShared\t\tOne\t\tFirst\t\t-\nSecond\t2\tUser\t\tTwo\t\t{A1234567-0000-1234-ABCD-1234567890AB}\t\tMSI";
        let mut report = super::super::application_rows(text, "test")?;
        super::match_products(&mut report, |_, name, version, _| {
            name == "Second" && version == "2"
        });
        Ok(report)
    }
    exercise(read().unwrap(), read);
}

/// Only scripts/check-installer.ps1 supplies this randomly generated
/// product and scope. Use the real asynchronous service for both reviews.
#[cfg(windows)]
#[test]
fn hosted_interactive_installer() {
    use std::time::{Duration, Instant};
    let Ok(code) = std::env::var("TASKMANAGER_CI_PRODUCT") else {
        return;
    };
    assert_eq!(std::env::var("GITHUB_ACTIONS").as_deref(), Ok("true"));
    assert_eq!(
        std::env::var("RUNNER_ENVIRONMENT").as_deref(),
        Ok("github-hosted")
    );
    assert!(super::valid_code(&code));
    let scope = std::env::var("TASKMANAGER_CI_SCOPE").unwrap();
    assert!(matches!(scope.as_str(), "User" | "Shared"));
    let name = format!("TaskManager CI {}", &code[1..37]);
    let inventory = || super::super::local(Request::Applications).unwrap();
    let check = |report: &Report| {
        let mut matches = report
            .apps
            .iter()
            .enumerate()
            .filter(|(_, a)| a.identifier.eq_ignore_ascii_case(&code));
        let (i, app) = matches.next().expect("disposable MSI");
        eprintln!(
            "Found fixture in {} scope, verified = {}",
            report.rows[i][2], app.windows_installer
        );
        assert!(matches.next().is_none() && app.windows_installer && app.revision.is_some());
        assert_eq!(app.publisher, "TaskManager CI");
        assert_eq!(report.rows[i][0], name);
        assert_eq!(report.rows[i][1], "1.0.0");
        assert_eq!(report.rows[i][2], scope);
    };
    check(&inventory());
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.set_services(Arc::new(crate::platform::native_platform().1));
    state.edit_settings(|p| p.motion = Motion::Off);
    state.set_page(Page::InstalledApps);
    let mut app = build_app(&state, &install_theme_and_fonts(1.).unwrap());
    let mut fb = Framebuffer::new(1100, 700);
    ui::frame(&mut app, &mut fb);
    ui::click(&mut app, &mut fb, "inventory-search");
    app.on_text_input(&code);
    let wait = |app: &mut agg_gui::App, fb: &mut Framebuffer, pending: &str| {
        let start = Instant::now();
        loop {
            ui::frame(app, fb);
            let note = ui::text(app, "inventory-note");
            if note != pending {
                return note;
            }
            assert!(
                start.elapsed() < Duration::from_secs(45),
                "stalled at {pending}"
            );
            std::thread::sleep(Duration::from_millis(80));
        }
    };
    wait(&mut app, &mut fb, "Reading inventory…");
    for expected in ["Uninstall cancelled", "Uninstalled"] {
        assert_eq!(ui::text(&app, "app-product-code"), code);
        assert_eq!(ui::text(&app, "app-name"), name);
        ui::click(&mut app, &mut fb, "app-review");
        assert_eq!(
            ui::text(&app, "app-removal-title"),
            format!("Uninstall {name}?")
        );
        ui::click(&mut app, &mut fb, "app-confirm");
        assert_eq!(
            wait(&mut app, &mut fb, "Waiting for Windows Installer…"),
            expected
        );
        eprintln!("Task Manager review returned {expected}");
        if expected == "Uninstall cancelled" {
            check(&inventory());
        }
    }
    assert!(ui::text(&app, "inventory-count").starts_with("0 of "));
    assert!(!inventory()
        .apps
        .iter()
        .any(|a| a.identifier.eq_ignore_ascii_case(&code)));
}

#[test]
fn user_install_properties_supply_missing_products_without_overriding_restrictions() {
    let Some(shell) = super::super::test_shell() else {
        return;
    };
    let mocks = r#"
function Get-ItemProperty {
    param($Path)
    if ($Path -like 'HKLM:*Uninstall*') {
        [pscustomobject]@{DisplayName='Machine';PSChildName='HKEY_CURRENT_USER Tools';PSPath='HKLM:\Uninstall\HKEY_CURRENT_USER Tools'}
    }
    if ($Path -like 'HKCU:*Uninstall*') {
        [pscustomobject]@{DisplayName='Existing';PSChildName='{12345678-ABCD-1234-5678-1234567890AB}';DisplayVersion='2';PSPath='HKCU:\Uninstall\Existing';WindowsInstaller=1;NoRemove=1}
    }
    if ($Path -is [string] -and $Path -like '*InstallProperties') {
        if ($Path -notlike '*UserData\CurrentUser\Products\*\InstallProperties') { throw 'Wrong scope' }
        foreach ($entry in '87654321DCBA432165872143658709BA','87654321DCBA432165872143658709BB','87654321DCBA432165872143658709BC','invalid') {
            [pscustomobject]@{DisplayName='Fixture';DisplayVersion='1.0.0';Publisher='Example';PSParentPath="HKLM:\Products\$entry";WindowsInstaller=1;NoRemove=$entry.EndsWith('BC')}
        }
    }
}
"#;
    let query = include_str!("../applications.ps1").replace(
        "[Security.Principal.WindowsIdentity]::GetCurrent().User.Value",
        "'CurrentUser'",
    );
    let script = format!("{}\n{mocks}\n{query}", super::super::PRELUDE);
    let out = std::process::Command::new(shell)
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let mut report =
        super::super::application_listing(&String::from_utf8(out.stdout).unwrap(), "fixture")
            .unwrap();
    assert_eq!(report.rows[2][2], "UserData");
    super::match_products(&mut report, |_, _, _, scope| scope == "User");
    assert_eq!(report.rows[0][0], "Machine");
    assert_eq!(report.rows[0][2], "Shared");
    assert_eq!(report.rows[1][0], "Existing");
    assert_eq!(report.rows[1][2], "User");
    assert!(!report.apps[1].windows_installer);
    assert_eq!(report.rows.len(), 4);
    assert_eq!(
        report.apps[2].identifier,
        "{12345678-ABCD-1234-5678-1234567890BB}"
    );
    assert_eq!(report.rows[2][2], "User");
    assert!(report.apps[2].windows_installer);
    assert!(!report.apps[3].windows_installer);
}
