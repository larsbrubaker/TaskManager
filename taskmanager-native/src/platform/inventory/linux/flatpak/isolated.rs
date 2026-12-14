//! Exercise the real Flatpak CLI against data-only local exports. The child
//! process has private data roots so no other test sees these installations.
use super::*;
use std::{env, fs, path::Path};

const APP: &str = "org.example.TaskManagerFixture";
const USER: PackageSource = PackageSource::FlatpakUser;
const SYSTEM: PackageSource = PackageSource::FlatpakSystem;

fn run(dir: &Path, args: &[&str]) -> String {
    let out = Command::new(TOOL)
        .env("FLATPAK_USER_DIR", dir)
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn flatpak_distinguishes_private_installations_and_rechecks_a_changed_commit() {
    if env::var_os("TASKMANAGER_CHECK_FLATPAK").is_none() {
        return;
    }
    if let Some(root) = env::var_os("TASKMANAGER_FLATPAK_FIXTURE") {
        exercise(Path::new(&root));
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let exports = ["user", "system"].map(|dir| root.join(dir).join("exports/share"));
    // Never route a test transaction to the host's privileged helper.
    let result = Command::new("dbus-run-session")
        .args([
            "--",
            "sh",
            "-c",
            r#"DBUS_SYSTEM_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS" exec "$@""#,
            "flatpak-test",
        ])
        .arg(env::current_exe().unwrap())
        .current_dir(&root)
        .env("TASKMANAGER_FLATPAK_FIXTURE", &root)
        .env("HOME", &root)
        .env("XDG_DATA_HOME", root.join("data"))
        .env("XDG_CONFIG_HOME", root.join("config"))
        .env("XDG_CACHE_HOME", root.join("cache"))
        .env("XDG_DATA_DIRS", env::join_paths(exports).unwrap())
        .env("FLATPAK_USER_DIR", root.join("user"))
        .env("FLATPAK_SYSTEM_DIR", root.join("system"))
        .env("LC_ALL", "C")
        .args([
            "--exact",
            std::thread::current().name().unwrap(),
            "--nocapture",
        ])
        .status()
        .unwrap();
    assert!(result.success());
    assert!(root.join("passed").exists());
}

fn exercise(root: &Path) {
    assert_eq!(env::current_dir().unwrap(), root);
    let user = root.join("user");
    let system = root.join("system");
    assert_eq!(env::var_os("FLATPAK_USER_DIR").unwrap(), user);
    assert_eq!(env::var_os("FLATPAK_SYSTEM_DIR").unwrap(), system);
    assert_eq!(env::var_os("HOME").unwrap(), root);
    let arch = run(&user, &["--default-arch"]);
    let arch = arch.trim();
    let reference = format!("app/{APP}/{arch}/stable");
    let desktop = format!("share/applications/{APP}.desktop");
    fs::create_dir_all("app/files/share/applications").unwrap();
    fs::write("app/metadata", format!("[Application]\nname={APP}\nruntime=org.example.Platform/{arch}/stable\nsdk=org.example.Sdk/{arch}/stable\n")).unwrap();
    fs::write(
        Path::new("app/files").join(&desktop),
        "[Desktop Entry]\nType=Application\nName=Fixture\nExec=fixture\n",
    )
    .unwrap();
    fs::write("app/files/data", "first").unwrap();
    run(&user, &["build-finish", "--command=fixture", "app"]);
    run(&user, &["build-export", "repo", "app", "stable"]);
    let install = |dir: &Path| {
        run(
            dir,
            &[
                "install",
                "--user",
                "--noninteractive",
                "--no-deps",
                "--no-related",
                "fixture",
                &reference,
            ],
        );
    };
    // Populate both repositories locally. The second one is
    // subsequently accessed through --system in the private child.
    for dir in [&user, &system] {
        run(
            dir,
            &[
                "remote-add",
                "--user",
                "--no-gpg-verify",
                "fixture",
                &format!("file://{}/repo", root.display()),
            ],
        );
        install(dir);
        assert!(dir.join("exports").join(&desktop).is_file());
    }
    // Only the system installation has artwork for this ID.
    let icons = system.join("exports/share/icons/hicolor/scalable/apps");
    fs::create_dir_all(&icons).unwrap();
    fs::write(icons.join(format!("{APP}.svg")), r#"<svg xmlns="http://www.w3.org/2000/svg" width="32" height="32"><circle cx="16" cy="16" r="12"/></svg>"#).unwrap();
    let list_apps = || super::super::local(super::super::Request::Applications).unwrap();
    let choice = |report: &Report, source| {
        let i = report
            .apps
            .iter()
            .position(|a| a.package_source == source && a.package.as_deref() == Some(&reference))
            .unwrap();
        assert!(report.apps[i].size.unwrap() > 0);
        Removal {
            row: report.rows[i].clone(),
            revision: report.apps[i].revision.unwrap(),
            related: vec![],
        }
    };
    let before = list_apps();
    for source in [USER, SYSTEM] {
        let app = before
            .apps
            .iter()
            .find(|a| a.package_source == source)
            .unwrap();
        assert_eq!(
            app.icon.is_some(),
            source == SYSTEM,
            "artwork crossed installations"
        );
    }
    assert_eq!(
        before.apps.len(),
        2,
        "exported launchers were counted again"
    );
    let stale = choice(&before, USER);
    let untouched = choice(&before, SYSTEM);
    assert_ne!(stale.revision, untouched.revision);
    fs::write("app/files/data", "second").unwrap();
    run(&user, &["build-export", "repo", "app", "stable"]);
    run(
        &user,
        &[
            "update",
            "--user",
            "--noninteractive",
            "--no-deps",
            "--no-related",
            &reference,
        ],
    );
    let fresh = choice(&list_apps(), USER);
    assert_ne!(fresh.revision, stale.revision);
    assert!(super::super::uninstall(stale).is_err());
    let after = super::super::uninstall(fresh).unwrap();
    assert_eq!(after.apps.len(), 1);
    untouched.verify(&after).unwrap();
    assert!(!user.join("exports").join(&desktop).exists());
    assert!(system.join("exports").join(&desktop).is_file());
    // Only opt in on disposable machines where direct system writes are
    // available. Keep the newer user commit installed throughout removal.
    if let Ok(outcome) = env::var("TASKMANAGER_CHECK_SYSTEM_FLATPAK") {
        assert!(matches!(outcome.as_str(), "removed" | "denied"));
        install(&user);
        let both = list_apps();
        untouched.verify(&both).unwrap();
        let preserved = choice(&both, USER);
        let system_export = system.join("exports").join(&desktop);
        if outcome == "denied" {
            let result = super::super::uninstall(choice(&both, SYSTEM));
            assert_eq!(
                result.err().as_deref(),
                Some("Package removal failed. Refresh the application list.")
            );
            let unchanged = list_apps();
            untouched.verify(&unchanged).unwrap();
            preserved.verify(&unchanged).unwrap();
            assert!(system_export.is_file());
        } else {
            let remaining = super::super::uninstall(untouched).unwrap();
            assert_eq!(remaining.apps.len(), 1);
            preserved.verify(&remaining).unwrap();
            assert!(!system_export.exists());
        }
        assert!(user.join("exports").join(&desktop).is_file());
    }
    fs::write("passed", "").unwrap();
}
