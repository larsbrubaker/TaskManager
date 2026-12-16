//! Read-only comparison of current-user application IDs and startup
//! declarations with the independent Windows shell and XML views.
use super::{appx, packaged, Report};
use std::collections::BTreeSet;
use taskmanager_core::platform::inventory::{apps::PackageSource, StartupSource};

fn check(apps: &Report, startup: &Report, reference: &str) {
    let mut lines = reference.trim_start_matches('\u{feff}').lines();
    let counts = lines.next_back().unwrap().split('\t').collect::<Vec<_>>();
    assert_eq!(counts[0], "counts");
    let registrations = counts[1].parse::<usize>().unwrap();
    let unreadable = counts[2].parse::<usize>().unwrap();
    let desktop = counts[3].parse::<usize>().unwrap();
    assert!(unreadable <= registrations);
    let mut visible = BTreeSet::new();
    let mut declared = BTreeSet::new();
    let mut files = BTreeSet::new();
    for line in lines {
        let (kind, id) = line.split_once('\t').unwrap();
        match kind {
            "app" => visible.insert(id.to_owned()),
            "task" => declared.insert(id.to_lowercase()),
            "file" => files.insert(id.to_lowercase()),
            _ => panic!("unknown reference record"),
        };
    }
    assert_eq!(apps.apps.len(), apps.rows.len());
    let mut found = BTreeSet::new();
    for (row, app) in apps.rows.iter().zip(&apps.apps) {
        if app.package_source == PackageSource::Msix {
            assert!(app.package.as_ref() == Some(&row[3]));
            let (name, version, resource) = appx::registration(&row[3]).unwrap();
            if !resource.is_empty() {
                assert!(app.revision.is_none());
            }
            assert!(name == app.identifier && version == row[1]);
            assert!(found.insert(row[3].clone()));
        }
    }
    let qualified = found
        .iter()
        .filter(|id| appx::identity(id).is_none())
        .count();
    eprintln!("Visible resource-qualified packages {qualified}");
    let sources = startup.startup_sources.as_ref().unwrap();
    assert_eq!(sources.len(), startup.rows.len());
    let commands = sources
        .iter()
        .filter(|s| {
            matches!(
                s,
                StartupSource::Registry | StartupSource::Folder | StartupSource::Other
            )
        })
        .count();
    for source in [
        StartupSource::Registry,
        StartupSource::Folder,
        StartupSource::Other,
    ] {
        assert!(!startup.startup_incomplete(source), "Desktop query failed");
    }
    assert_eq!(commands, desktop, "Wrong number of desktop startup entries");
    for (&index, path) in &startup.startup_files {
        assert_eq!(sources[index], StartupSource::Folder);
        assert!(files.contains(&path.to_lowercase()), "Unknown Startup path");
    }
    eprintln!(
        "Matched {} Startup files to Windows commands",
        startup.startup_files.len()
    );
    let mut tasks = BTreeSet::new();
    for (row, source) in startup.rows.iter().zip(sources) {
        if *source == StartupSource::PackagedApp {
            assert!(!startup.startup.contains_key(&row[3]));
            assert!(tasks.insert(row[3].to_lowercase()));
        }
    }
    eprintln!(
        "Windows inventory · registered packages {registrations}, visible apps {}, startup declarations {}, unreadable manifests {unreadable}, desktop commands {desktop}",
        visible.len(), declared.len()
    );
    assert!(visible == found, "Start entries differ from Installed Apps");
    assert!(
        tasks == declared,
        "Manifest entries differ from Startup Apps"
    );
    assert_eq!(
        startup.startup_incomplete(StartupSource::PackagedApp),
        unreadable != 0
    );
}

fn reference(mocks: &str) -> Option<String> {
    let script = format!("{mocks}\n{}", include_str!("package_check.ps1"));
    let out = std::process::Command::new(super::test_shell()?)
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .output()
        .unwrap();
    assert!(out.status.success(), "Windows package reference failed");
    Some(String::from_utf8(out.stdout).unwrap())
}

#[cfg(windows)]
#[test]
fn live_windows_package_inventory() {
    use super::Request;
    if std::env::var_os("TASKMANAGER_CHECK_APPX").is_none() {
        return;
    }
    let reference = reference("").unwrap();
    let apps = super::local(Request::Applications).unwrap();
    assert_ne!(apps.note, "Packaged apps unavailable");
    let startup = super::local(Request::Startup).unwrap();
    check(&apps, &startup, &reference);
}

#[test]
fn package_reference_checks_identity_and_multiple_namespaces() {
    let Some(data) = reference(
        r#"
$fixture = $true
function Get-CimInstance { [pscustomobject]@{Name="Notes"} }
function Get-StartApps { [pscustomobject]@{AppID='Studio.Editor_8wekyb3d8bbwe!Edit'} }
function Get-AppxPackage {
    [pscustomobject]@{PackageFamilyName='Studio.Editor_8wekyb3d8bbwe';PackageFullName='Studio.Editor_3.2.0.0_x64__8wekyb3d8bbwe'}
    [pscustomobject]@{PackageFamilyName='Other';PackageFullName='missing'}
}
function Get-AppxPackageManifest($Package) {
    if ($Package -eq 'missing') { throw 'no manifest' }
    [xml]@'
<Package xmlns:d="http://schemas.microsoft.com/appx/manifest/desktop/windows10" xmlns:u="http://schemas.microsoft.com/appx/manifest/uap/windows10/5">
<Applications><Application Id="Edit"><Extensions>
<d:Extension Category="windows.startupTask"><d:StartupTask TaskId="Sync"/></d:Extension>
<u:Extension Category="windows.startupTask"><u:StartupTask TaskId="Notify"/></u:Extension>
</Extensions></Application></Applications></Package>
'@
}
"#,
    ) else {
        return;
    };
    let apps = appx::parse(
        "Studio.Editor_3.2.0.0_x64__8wekyb3d8bbwe\tEditor\tStudio\tStore\tallow\nTM-END",
    )
    .unwrap();
    let startup = packaged::parse("Notes\tDemo\tNotes.exe\tStartup\nTM-PACKAGES\nEditor\tDemo\tEditor.exe\tStudio.Editor_8wekyb3d8bbwe!Edit · Sync\nEditor\tDemo\tEditor.exe\tStudio.Editor_8wekyb3d8bbwe!Edit · Notify\nTM-PARTIAL").unwrap();
    check(&apps, &startup, &data);
}
