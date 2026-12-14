//! Run the real provider with private XDG paths in a child test process.
//! The parent never mutates the environment of other tests.
use super::*;
use std::fs;
use taskmanager_core::platform::inventory::{Request, StartupChange};

#[test]
fn isolated_desktop() {
    let temp = tempfile::tempdir().unwrap();
    let base = temp.path().canonicalize().unwrap();
    let user = base.join("user");
    let system = base.join("system");
    let data = base.join("data");
    for d in [
        user.join("autostart"),
        system.join("autostart"),
        data.join("applications"),
        data.join("pixmaps"),
    ] {
        fs::create_dir_all(d).unwrap();
    }
    let entry =
        "[Desktop Entry]\nType=Application\nName=Studio\nExec=/opt/tm-studio\nIcon=tm-studio\n";
    let definition = system.join("autostart/studio.desktop");
    fs::write(&definition, entry).unwrap();
    fs::write(data.join("applications/studio.desktop"), entry).unwrap();
    fs::write(data.join("pixmaps/tm-studio.svg"), r#"<svg xmlns="http://www.w3.org/2000/svg" width="12" height="12"><circle cx="6" cy="6" r="6" fill="blue"/></svg>"#).unwrap();
    let result = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "platform::tests::linux_desktop::xdg_worker",
            "--nocapture",
        ])
        .env("HOME", &base)
        .env("XDG_CONFIG_HOME", &user)
        .env("XDG_CONFIG_DIRS", &system)
        .env("XDG_DATA_HOME", base.join("local"))
        .env("XDG_DATA_DIRS", &data)
        .env("TASKMANAGER_TEST_DESKTOP_ROOT", &base)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(base.join("verified").is_file());
    assert_eq!(fs::read_to_string(definition).unwrap(), entry);
    assert!(!user.join("autostart/studio.desktop").exists());
}

#[test]
fn xdg_worker() {
    let Some(base) = std::env::var_os("TASKMANAGER_TEST_DESKTOP_ROOT") else {
        return;
    };
    let root = std::path::PathBuf::from(base);
    assert_eq!(dirs::config_dir(), Some(root.join("user")));
    let (_, services) = native_platform();
    let mut report = inventory::read(Request::Startup).unwrap();
    for enabled in [false, true] {
        assert_eq!(report.rows.len(), 1);
        let row = report.rows[0].clone();
        assert_eq!(
            std::path::Path::new(&row[3]),
            root.join("system/autostart/studio.desktop")
        );
        let item = report.startup[&row[3]];
        assert_ne!(item.enabled, enabled);
        let (tx, rx) = std::sync::mpsc::channel();
        services.change_startup(
            StartupChange {
                row,
                revision: item.revision,
                enabled,
            },
            tx,
        );
        report = rx.recv_timeout(Duration::from_secs(8)).unwrap().unwrap();
        assert_eq!(report.startup[&report.rows[0][3]].enabled, enabled);
        assert_eq!(
            root.join("user/autostart/studio.desktop").exists(),
            !enabled
        );
    }
    let apps = inventory::read(Request::Applications).unwrap();
    let index = apps.rows.iter().position(|r| r[0] == "Studio").unwrap();
    let expected = apps.apps[index].icon.as_ref().unwrap();
    let icons = services.process_icons().unwrap();
    icons.requests.send("/opt/tm-studio".into()).unwrap();
    let (_, icon) = icons.results.recv_timeout(Duration::from_secs(8)).unwrap();
    assert_eq!(
        icon.expect("custom XDG launcher artwork").pixels(),
        expected.pixels()
    );
    assert!(os::AppClassifier::new().is_application(42, Some("/opt/tm-studio"), "tm-studio"));
    fs::write(root.join("verified"), []).unwrap();
}

#[test]
fn installed_debian_launcher_matches_package_and_process_icon() {
    let Ok(id) = std::env::var("TASKMANAGER_CHECK_DEBIAN_LAUNCHER") else {
        return;
    };
    let apps = inventory::read(Request::Applications).unwrap();
    let index = apps
        .apps
        .iter()
        .position(|app| app.identifier == id)
        .unwrap();
    let app = &apps.apps[index];
    assert!(app.package.is_some() && app.size.is_some());
    let icon = app.icon.as_ref().expect("installed launcher icon");
    let worker = inventory::process_icons().unwrap();
    worker.requests.send(format!("/usr/bin/{id}")).unwrap();
    let (_, found) = worker.results.recv_timeout(Duration::from_secs(8)).unwrap();
    assert_eq!(
        found.expect("installed process icon").pixels(),
        icon.pixels()
    );
    super::artwork::verify(&apps.rows[index][0], &format!("/usr/bin/{id}"));
}
