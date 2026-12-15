//! No test connects to the host scheduler. Fixture objects have only the
//! properties needed for inventory, approval and readback.
use super::*;
const PATH: &str = r"\Studio\Cloud Sync";
fn read(enabled: bool) -> Report {
    let desktop = taskmanager_core::platform::parse::reports::windows_startup(
        "Notes\tMorgan\tNotes.exe\tHKCU\\Run",
    )
    .unwrap();
    let text = format!(
        "{PATH}\tPC\\Morgan\tC:\\Program Files\\Sync.exe\t{}\t{}\r\nTM-END\r\n",
        u8::from(enabled),
        "ab".repeat(32)
    );
    merge(desktop, &text).unwrap()
}
fn change_request() -> StartupChange {
    StartupChange {
        row: read(true).rows[1].clone(),
        enabled: false,
        revision: [0xab; 32],
    }
}
#[test]
fn merge_preserves_sources_and_requires_complete_distinct_entries() {
    let r = read(true);
    assert_eq!(
        r.startup_sources.unwrap(),
        [StartupSource::Registry, StartupSource::LogonTask]
    );
    assert_eq!(r.rows[1][0], "Cloud Sync");
    assert_eq!(r.startup.len(), 1);
    let line = format!("{PATH}\tPC\\Morgan\tSync.exe\t1\t{}\n", "ab".repeat(32));
    for bad in [
        line.clone(),
        format!("{line}{line}TM-END"),
        format!("{}TM-END", line.replace(PATH, "HKCU\\Run")),
        format!("{}TM-END", line.replace("abab", "xxxx")),
        format!("{}TM-END", line.replace("\t1\t", "\t?\t")),
    ] {
        assert!(merge(Report::default(), &bad).is_err());
    }
}
#[test]
fn stale_choices_never_reach_the_scheduler_and_success_requires_readback() {
    let mut old = change_request();
    old.revision = [1; 32];
    assert!(apply(old, || Ok(read(true)), |_| panic!()).is_err());
    assert!(apply(change_request(), || Ok(read(false)), |_| panic!()).is_err());
    let mut mismatch = read(true);
    mismatch.startup_sources.as_mut().unwrap()[1] = StartupSource::Registry;
    assert!(apply(change_request(), || Ok(mismatch.clone()), |_| panic!()).is_err());
    let mut replies = [Ok(read(true)), Err("unavailable".into())].into_iter();
    assert_eq!(
        apply(change_request(), || replies.next().unwrap(), |_| Ok(()))
            .err()
            .as_deref(),
        Some(UNCERTAIN)
    );
    assert!(apply(change_request(), || Ok(read(true)), |_| Ok(())).is_err());
    assert!(apply(
        change_request(),
        || Ok(read(true)),
        |_| Err("denied".into())
    )
    .is_err());
    let mut answers = [read(true), read(false)].into_iter();
    let r = apply(
        change_request(),
        || Ok(answers.next().unwrap()),
        |change| {
            assert_eq!(change.row[3], PATH);
            assert!(!change.enabled);
            Ok(())
        },
    )
    .unwrap();
    assert!(!r.startup[PATH].enabled);
}
#[test]
fn scheduler_fixture_exercises_policy_before_switching() {
    let Some(report) = run_fixture(include_str!("fixture.ps1")) else {
        return;
    };
    assert!(!report.startup_incomplete(StartupSource::LogonTask));
    assert_eq!(report.rows.len(), 1);
    assert!(!report.startup[PATH].enabled);
}

#[test]
fn incomplete_startup_keeps_both_failures_across_the_scheduler_merge() {
    let desktop = super::super::packaged::parse("TM-PACKAGES\nTM-PARTIAL").unwrap();
    assert_eq!(
        desktop.incomplete_startup_sources,
        [StartupSource::PackagedApp]
    );
    let both = combine(desktop.clone(), Err("unavailable".into()));
    assert_eq!(
        both.incomplete_startup_sources,
        [StartupSource::PackagedApp, StartupSource::LogonTask]
    );
    let recovered = combine(desktop, Ok("TM-END".into()));
    assert!(!recovered.startup_incomplete(StartupSource::LogonTask));
    assert!(recovered.startup_incomplete(StartupSource::PackagedApp));
}

#[test]
fn scheduler_retains_readable_jobs_when_a_sibling_folder_denies_access() {
    let fixture = include_str!("fixture.ps1").replace(
        "Read-Inventory",
        r#"
$denied = [pscustomobject]@{Path='\Hidden'}
$denied | Add-Member ScriptMethod GetTasks { throw [System.UnauthorizedAccessException]::new() }
$root | Add-Member ScriptMethod GetFolders { @($denied,$this.Child) } -Force
Read-Inventory
"#,
    );
    let Some(report) = run_fixture(&fixture) else {
        return;
    };
    assert_eq!(report.rows.len(), 1);
    assert!(report.startup_incomplete(StartupSource::LogonTask));
    assert!(!report.startup[PATH].enabled);
}

fn run_fixture(fixture: &str) -> Option<Report> {
    let shell = super::super::test_shell()?;
    let code = include_str!("tasks.ps1").to_owned() + "\n" + fixture;
    let out = std::process::Command::new(shell)
        .args(["-NoProfile", "-NonInteractive", "-Command", &code])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    Some(merge(Report::default(), &String::from_utf8(out.stdout).unwrap()).unwrap())
}

#[test]
fn desktop_failure_survives_successful_and_incomplete_task_reads() {
    use StartupSource::*;
    let line = format!("{PATH}\tPC\\Morgan\tSync.exe\t1\t{}\n", "ab".repeat(32));
    for end in ["TM-END", "TM-PARTIAL"] {
        let input = format!("TM-DESKTOP-PARTIAL\nTM-PACKAGES\n{end}");
        let desktop = super::super::packaged::parse(&input).unwrap();
        let report = combine(desktop.clone(), Ok(format!("{line}{end}")));
        assert!(report.startup[PATH].editable);
        assert_eq!(report.note, super::super::packaged::DESKTOP_PARTIAL);
        let unavailable = combine(desktop, Err("denied".into()));
        assert_eq!(unavailable.note, super::super::packaged::DESKTOP_PARTIAL);
        for source in [Registry, Folder, Other] {
            assert!(report.startup_incomplete(source));
            assert!(unavailable.startup_incomplete(source));
        }
        assert!(unavailable.startup_incomplete(LogonTask));
        assert_eq!(report.startup_incomplete(PackagedApp), end == "TM-PARTIAL");
        assert_eq!(report.startup_incomplete(LogonTask), end == "TM-PARTIAL");
    }
}

#[test]
fn folder_access_failure_stays_visible_when_other_sources_are_partial() {
    use StartupSource::*;
    for end in ["TM-PARTIAL", ""] {
        let desktop =
            super::super::packaged::parse(&format!("TM-FOLDER-PARTIAL\nTM-PACKAGES\n{end}"))
                .unwrap();
        for tasks in [Ok("TM-PARTIAL".to_string()), Err("denied".into())] {
            let report = combine(desktop.clone(), tasks);
            assert_eq!(
                report.incomplete_startup_sources,
                [Folder, PackagedApp, LogonTask]
            );
            assert_eq!(report.note, super::super::packaged::DESKTOP_PARTIAL);
        }
    }
}
