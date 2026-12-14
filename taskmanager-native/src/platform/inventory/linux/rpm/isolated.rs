//! Real RPM ownership, label and dependency checks with a private database.
//! Test packages contain only desktop entries. Never install files on the host.
use super::*;
use std::{fs, path::Path, process::Command};

const SUITE: &str = "taskmanager-test-suite";
const CLIENT: &str = "taskmanager-test-client";
const SPEC: &str = r#"Name: taskmanager-test-suite
Version: 1.2
Release: 3
Epoch: 2
Summary: Local test suite
License: MIT
Vendor: Fixture
BuildArch: noarch

%description
Data only.

%package -n taskmanager-test-client
Summary: Dependent application
Requires: taskmanager-test-suite = 2:1.2-3

%description -n taskmanager-test-client
Data only.

%install
mkdir -p %{buildroot}/usr/share/applications
for app in editor viewer client; do
    printf '[Desktop Entry]\nType=Application\nName=Fixture\nExec=fixture\n' > "%{buildroot}/usr/share/applications/tm-fixture-$app.desktop"
done

%files
/usr/share/applications/tm-fixture-editor.desktop
/usr/share/applications/tm-fixture-viewer.desktop

%files -n taskmanager-test-client
/usr/share/applications/tm-fixture-client.desktop
"#;

fn rpm(root: &Path) -> Command {
    let mut cmd = Command::new(RPM);
    cmd.env("HOME", root)
        .current_dir(root)
        .arg("--dbpath")
        .arg(root.join("db"));
    cmd
}

fn inventory(root: &Path) -> Report {
    let paths = ["editor", "viewer", "client", "absent"]
        .map(|name| format!("/usr/share/applications/tm-fixture-{name}.desktop"));
    let output = query_owners(rpm(root), &paths).unwrap();
    let mut report = Report::default();
    for path in &paths {
        report
            .rows
            .push(["Fixture".into(), "—".into(), "System".into(), path.clone()]);
        report.apps.push(Default::default());
    }
    apply(
        &mut report,
        &paths,
        &String::from_utf8(output.stdout).unwrap(),
    );
    bind(&mut report);
    report
}

fn erase_private(root: &Path, package: &str, version: &str) -> Result<Events, String> {
    erase(package, version, |command| {
        let mut cmd = rpm(root);
        let mut args = command.get_args().peekable();
        if command.get_program() == AUTH {
            // Replace pkexec with the same unprivileged, database-only RPM.
            assert_eq!(args.next().unwrap(), "--disable-internal-agent");
            assert_eq!(args.next().unwrap(), RPM);
        } else {
            assert_eq!(command.get_program(), RPM);
        }
        if args.peek().is_some_and(|a| *a == "--erase") {
            cmd.args(["--justdb", "--noscripts", "--notriggers"]);
        } else {
            assert_eq!(args.peek().unwrap().to_str(), Some("-q"));
        }
        let out = cmd.args(args).output().unwrap();
        Ok((out.status.code(), out.stdout))
    })
}

#[test]
fn rpm_private_database_preserves_shared_launchers_and_refuses_dependency_breakage() {
    if std::env::var_os("TASKMANAGER_CHECK_RPM").is_none() {
        return;
    }
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    fs::write(root.join("fixture.spec"), SPEC).unwrap();
    let build = Command::new("/usr/bin/rpmbuild")
        .current_dir(root)
        .env("HOME", root)
        .arg("--define")
        .arg(format!("_topdir {}", root.display()))
        .args(["-bb", "fixture.spec"])
        .output()
        .unwrap();
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let install = rpm(root)
        .args(["--install", "--justdb", "--noscripts", "--notriggers"])
        .args([SUITE, CLIENT].map(|id| format!("RPMS/noarch/{id}-1.2-3.noarch.rpm")))
        .output()
        .unwrap();
    assert!(
        install.status.success(),
        "{}",
        String::from_utf8_lossy(&install.stderr)
    );
    let report = inventory(root);
    let suite = format!("{SUITE}.noarch");
    assert_eq!(report.apps[0].package.as_ref(), Some(&suite));
    assert_eq!(report.rows[0][1], "2:1.2-3");
    assert_eq!(report.apps[0].publisher, "Fixture");
    assert!(report.apps[0].size.unwrap() > 0);
    let revision = report.apps[0].revision.unwrap();
    assert_eq!(report.apps[1].revision, Some(revision));
    assert!(report.apps[3].package.is_none());
    let choice = || Removal {
        row: report.rows[0].clone(),
        revision,
        related: vec![],
    };
    assert_eq!(erase_private(root, &suite, "1:1.2-3").unwrap_err(), STALE);
    assert_eq!(
        erase_private(root, &suite, "2:1.2-3").unwrap_err(),
        DECLINED
    );
    choice().verify(&inventory(root)).unwrap();
    // RPM subpackages inherit the epoch. Use the same version the
    // inventory would present to the user.
    assert_eq!(report.rows[2][1], "2:1.2-3");
    erase_private(root, &format!("{CLIENT}.noarch"), &report.rows[2][1]).unwrap();
    let id = format!("{SUITE};2:1.2-3;noarch;installed:fixture");
    let after = remove(
        choice(),
        || Ok(inventory(root)),
        |request| match request {
            Request::Resolve(name) => {
                assert_eq!(name, SUITE);
                Ok(if inventory(root).apps[0].package.is_some() {
                    vec![(1, id.clone())]
                } else {
                    vec![]
                })
            }
            Request::Simulate(package) => {
                assert_eq!(package, id);
                Ok(vec![(13, id.clone())])
            }
            Request::Remove(package, version) => erase_private(root, package, version),
        },
    )
    .unwrap();
    assert_eq!(after.note, "Uninstalled");
    assert!(after.apps.iter().all(|a| a.package.is_none()));
}
