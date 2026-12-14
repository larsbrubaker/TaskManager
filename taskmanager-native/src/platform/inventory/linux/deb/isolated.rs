//! Real dpkg operations in a private, unprivileged installation. Only the
//! authorization boundary is substituted. Never use the host package database.
use super::*;
use std::{fs, process::Output};

const SUITE: &str = "taskmanager-test-suite";
const CLIENT: &str = "taskmanager-test-client";

struct Sandbox(tempfile::TempDir);
impl Sandbox {
    fn command(&self, tool: &str) -> Command {
        let root = self.0.path();
        let mut cmd = if tool == DPKG {
            dpkg_command()
        } else {
            Command::new(tool)
        };
        cmd.current_dir(root)
            .arg(format!("--root={}", root.display()));
        if tool == DPKG {
            cmd.arg(format!("--log={}/dpkg.log", root.display()));
        }
        cmd
    }
    fn run(&self, tool: &str, args: &[&str]) -> Output {
        self.command(tool).args(args).output().unwrap()
    }
    fn query(&self, args: &[&str]) -> String {
        let out = self.run(QUERY, args);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    }
    fn install(&self, id: &str, depends: &str, apps: &[&str]) {
        let dir = self.0.path().join(id);
        fs::create_dir_all(dir.join("DEBIAN")).unwrap();
        let dependency = if depends.is_empty() {
            String::new()
        } else {
            format!("Depends: {depends}\n")
        };
        fs::write(dir.join("DEBIAN/control"),format!("Package: {id}\nVersion: 1.2-3\nArchitecture: all\nMaintainer: Test <test@example.invalid>\nPriority: optional\nInstalled-Size: 16\n{dependency}Description: Isolated launcher fixture\n")).unwrap();
        let launchers = dir.join("usr/share/applications");
        fs::create_dir_all(&launchers).unwrap();
        for app in apps {
            fs::write(
                launchers.join(format!("{app}.desktop")),
                format!("[Desktop Entry]\nType=Application\nName={app}\nExec=/bin/true\n"),
            )
            .unwrap();
        }
        let archive = format!("{id}.deb");
        let build = Command::new("/usr/bin/dpkg-deb")
            .current_dir(self.0.path())
            .args(["--build", id, &archive])
            .output()
            .unwrap();
        assert!(
            build.status.success(),
            "{}",
            String::from_utf8_lossy(&build.stderr)
        );
        let out = self.run(DPKG, &["--force-not-root", "--install", &archive]);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    fn list(&self) -> Result<Report, String> {
        let root = self.0.path();
        let mut report = Report::default();
        super::super::launchers(&[root.join("usr/share")], None, &mut report);
        for row in &mut report.rows {
            row[3] = format!(
                "/{}",
                Path::new(&row[3]).strip_prefix(root).unwrap().display()
            );
        }
        let owners = self.query(&["-S", "/usr/share/applications/*.desktop"]);
        let status = self.query(&["-W", FIELDS]);
        assert!(attach(&mut report, &owners, &status, true));
        Ok(report)
    }
    fn remove(&self, id: &str) -> Result<Report, String> {
        let before = self.list()?;
        let index = before
            .apps
            .iter()
            .position(|a| a.package.as_deref() == Some(id))
            .unwrap();
        assert_eq!(before.apps[index].size, Some(16 * 1024));
        assert_eq!(before.rows[index][1], "1.2-3");
        let choice = Removal {
            row: before.rows[index].clone(),
            revision: before.apps[index].revision.unwrap(),
            related: vec![],
        };
        remove(
            choice,
            || self.list(),
            |pkg| dry_run(self.command(DPKG), pkg),
            |pkg| {
                assert_eq!(pkg, id);
                let out = self.run(DPKG, &["--force-not-root", "--remove", pkg]);
                assert!(
                    out.status.success(),
                    "{}",
                    String::from_utf8_lossy(&out.stderr)
                );
                Ok(0)
            },
            |pkg| removal_confirmed(&self.query(&["-W", FIELDS]), pkg),
        )
    }
}

#[test]
fn dpkg_dependency_check_and_verified_removal_in_private_root() {
    if std::env::var_os("TASKMANAGER_CHECK_DPKG").is_none() {
        return;
    }
    let test = Sandbox(tempfile::tempdir().unwrap());
    let db = test.0.path().join("var/lib/dpkg");
    fs::create_dir_all(db.join("updates")).unwrap();
    fs::create_dir_all(db.join("info")).unwrap();
    fs::write(db.join("status"), "").unwrap();
    test.install(SUITE, "", &["Editor", "Viewer"]);
    test.install(CLIENT, SUITE, &["Client"]);
    test.install("taskmanager-test-other", "", &["Calendar"]);
    let blocked = test
        .remove(SUITE)
        .err()
        .expect("dependency must block removal");
    assert_eq!(blocked, "Another installed package depends on this one.");
    assert_eq!(test.list().unwrap().apps.len(), 4);
    assert_eq!(test.remove(CLIENT).unwrap().note, "Uninstalled");
    let remaining = test.remove(SUITE).unwrap();
    assert_eq!(remaining.note, "Uninstalled");
    assert_eq!(remaining.rows.len(), 1);
    assert_eq!(remaining.rows[0][0], "Calendar");
}
