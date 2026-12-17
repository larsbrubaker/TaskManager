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

#[test]
fn extra_triggers_are_inventory_only_even_when_a_sign_in_trigger_is_last() {
    let setup = include_str!("fixture.ps1")
        .split_once("Read-Inventory")
        .unwrap()
        .0;
    let fixture = format!(
        r#"{setup}
$other = [pscustomobject]@{{Type=2; Enabled=$true}}
$definition.Triggers=@($other,$trigger)
$action | Add-Member NoteProperty Arguments "never disclose"
Read-Inventory
try {{ Set-LogonState $job $who $after.Path $after.Revision $true }} catch {{ $rejected=$true }}
if (!$rejected -or $job.Enabled) {{throw 'Multi-trigger task changed'}}
"#
    );
    let Some(report) = run_fixture(&fixture) else {
        return;
    };
    assert_eq!(report.rows.len(), 1);
    assert_eq!(report.rows[0][2], r"C:\Program Files\Sync.exe");
    assert_eq!(report.startup_triggers[&0], 2);
    let item = report.startup[PATH];
    assert!(!item.enabled && !item.editable);
    assert_eq!(item.revision, [0; 32]);
    let mut request = change_request();
    request.enabled = true;
    request.revision = item.revision;
    assert!(apply(
        request,
        || Ok(report.clone()),
        |_| panic!("read-only task reached writer")
    )
    .is_err());
    for invalid in [
        "$trigger.Enabled=$false",
        "$trigger.UserId='Other'",
        "$principal.RunLevel=1",
        "$definition.Settings.Hidden=$true",
        "$definition.Actions=@($action,[pscustomobject]@{Type=5; Path='Other'})",
    ] {
        let fixture = fixture.replace("Read-Inventory", &format!("{invalid}\nRead-Inventory"));
        assert!(run_fixture(&fixture).unwrap().rows.is_empty(), "{invalid}");
    }
}

#[test]
fn a_task_gaining_a_second_trigger_during_readback_is_not_a_verified_change() {
    let mut after = read(false);
    after.startup.get_mut(PATH).unwrap().editable = false;
    let mut answers = [read(true), after].into_iter();
    assert_eq!(
        apply(change_request(), || Ok(answers.next().unwrap()), |_| Ok(()))
            .err()
            .as_deref(),
        Some(UNCERTAIN)
    );
}

#[test]
fn trigger_counts_follow_the_original_index_and_invalid_counts_fail_closed() {
    let desktop = super::super::packaged::parse("TM-PACKAGES\nTM-END").unwrap();
    let input = |count| format!("{PATH}\tPC\\Morgan\tSync.exe\t1\ttriggers={count}\nTM-END");
    for bad in ["", "0", "1", "-3", "2.5", "4294967296", "2x"] {
        assert!(merge(desktop.clone(), &input(bad)).is_err());
    }
    let mixed = merge(read(true), &input("3").replace(PATH, r"\Office\Cloud Sync")).unwrap();
    assert_eq!(mixed.startup_triggers.len(), 1);
    assert_eq!(mixed.startup_triggers[&2], 3);
    assert!(mixed.startup[PATH].editable);
    assert!(!mixed.startup[r"\Office\Cloud Sync"].editable);
}

#[test]
fn any_sign_in_is_visible_but_never_editable_or_eligible_for_readback() {
    let setup = include_str!("fixture.ps1")
        .split_once("Read-Inventory")
        .unwrap()
        .0;
    let fixture = format!(
        r#"{setup}
$trigger.UserId=$null
$action | Add-Member NoteProperty Arguments "private arguments"
Read-Inventory
Assert-Excluded
try {{ Set-LogonState $job $who $after.Path $after.Revision $true }} catch {{ $rejected=$true }}
if (!$rejected -or $job.Enabled) {{throw 'Unscoped task changed'}}
"#
    );
    let Some(report) = run_fixture(&fixture) else {
        return;
    };
    assert_eq!(report.rows.len(), 1);
    assert!(report.startup_any_sign_in.contains(&0));
    assert_eq!(report.rows[0][1], r"PC\Morgan");
    assert_eq!(report.rows[0][2], r"C:\Program Files\Sync.exe");
    assert!(!report.startup[PATH].editable);
    assert_eq!(report.startup[PATH].revision, [0; 32]);
    assert!(!report.startup[PATH].enabled);
    let mut request = change_request();
    request.enabled = true;
    request.revision = [0; 32];
    assert!(apply(
        request,
        || Ok(report.clone()),
        |_| panic!("unexpected write")
    )
    .is_err());
    let mixed = fixture.replace(
        "$trigger.UserId=$null",
        r#"
$trigger.UserId=''
$personal = [pscustomobject]@{Type=9; UserId=$who.Name; Enabled=$true}
$definition.Triggers=@($personal,$trigger)
"#,
    );
    let both = run_fixture(&mixed).unwrap();
    assert!(both.startup_any_sign_in.contains(&0));
    assert_eq!(both.startup_triggers[&0], 2);
    assert!(!both.startup[PATH].editable);
    for invalid in [
        "$trigger.PSObject.Properties.Remove('UserId')",
        "$trigger.Enabled=$false",
        r"$trigger.UserId='PC\Other'",
        r"$principal.UserId='PC\Another'",
        "$principal.RunLevel=1",
        "$definition.Settings.Hidden=$true",
        "$definition.Actions=@($action,[pscustomobject]@{Type=5; Path='Other'})",
    ] {
        let script = fixture.replace("Read-Inventory", &format!("{invalid}\nRead-Inventory"));
        assert!(run_fixture(&script).unwrap().rows.is_empty(), "{invalid}");
    }
}

#[test]
fn any_sign_in_preserves_indices_and_rejects_invalid_counts_and_readback() {
    let input = |count| format!("{PATH}\tPC\\Morgan\tSync.exe\t1\tany-sign-in={count}\nTM-END");
    for bad in ["", "0", "-1", "1.5", "4294967296", "3x"] {
        assert!(merge(Report::default(), &input(bad)).is_err());
    }
    let mixed = merge(read(true), &input("1").replace(PATH, r"\Office\Cloud Sync")).unwrap();
    assert_eq!(
        mixed.startup_any_sign_in.into_iter().collect::<Vec<_>>(),
        [2]
    );
    assert!(mixed.startup_triggers.is_empty());
    assert!(mixed.startup[PATH].editable);
    assert!(!mixed.startup[r"\Office\Cloud Sync"].editable);

    let changed = input("1").replace("Sync.exe\t1", "C:\\Program Files\\Sync.exe\t0");
    let after = merge(Report::default(), &changed).unwrap();
    assert_eq!(after.rows[0], change_request().row);
    let mut answers = [read(true), after].into_iter();
    assert_eq!(
        apply(change_request(), || Ok(answers.next().unwrap()), |_| Ok(()))
            .err()
            .as_deref(),
        Some(UNCERTAIN)
    );
}

#[test]
fn multiple_programs_remain_one_read_only_task_without_arguments() {
    let setup = include_str!("fixture.ps1")
        .split_once("Read-Inventory")
        .unwrap()
        .0;
    let fixture = format!(
        r#"{setup}
$other = [pscustomobject]@{{Type=0; Path='C:\Tools\Second.exe'; Arguments='private'}}
$definition.Actions=@($action,$other)
Assert-Excluded
Read-Inventory
"#
    );
    let Some(report) = run_fixture(&fixture) else {
        return;
    };
    assert_eq!(report.rows.len(), 1);
    let item = report.startup[PATH];
    assert!(!item.editable && item.revision == [0; 32]);
    assert_eq!(report.rows[0][2], r"C:\Program Files\Sync.exe");
    assert_eq!(report.startup_extra_programs[&0], [r"C:\Tools\Second.exe"]);
    assert!(!serde_json::to_string(&report).unwrap().contains("private"));
}

#[test]
fn extra_programs_cannot_carry_an_edit_token_or_hide_a_missing_path() {
    let decode = |tail: &str| {
        merge(
            Report::default(),
            &format!("{PATH}\tPC\\Morgan\tC:\\Program Files\\Sync.exe\t0\t{tail}\nTM-END"),
        )
    };
    for tail in [
        "programs=2,triggers=1",
        "programs=2,triggers=1\t ",
        "programs=3,triggers=1\tSecond.exe",
        "programs=2,triggers=0\tSecond.exe",
        "triggers=2\tSecond.exe",
        &format!("programs=2,{}\tSecond.exe", "a".repeat(64)),
        &format!("{}\tSecond.exe", "a".repeat(64)),
    ] {
        assert!(decode(tail).is_err());
    }
    let report = decode("programs=3,any-sign-in=2\tSecond.exe\tThird.exe").unwrap();
    assert!(report.startup_any_sign_in.contains(&0));
    assert_eq!(report.startup_triggers[&0], 2);
    assert_eq!(
        report.startup_extra_programs[&0],
        ["Second.exe", "Third.exe"]
    );
    assert!(!report.startup[PATH].editable);
    let mut reads = [read(true), report].into_iter();
    assert_eq!(
        apply(change_request(), || Ok(reads.next().unwrap()), |_| Ok(()))
            .err()
            .as_deref(),
        Some(UNCERTAIN)
    );
}
