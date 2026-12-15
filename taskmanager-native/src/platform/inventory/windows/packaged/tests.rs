//! Exercise the real manifest reader against in-memory documents. No
//! application registrations or user preferences are changed.
use super::*;

#[test]
fn incomplete_package_listing_preserves_the_desktop_and_never_invents_state() {
    let header = "\u{feff}Notes\tMorgan\tNotes.exe\tStartup\r\nTM-PACKAGES\r\n";
    let row = "Mail\tMorgan\tMail.exe\tMail_xyz!App · Sync\r\n";
    for end in ["", "TM-PARTIAL", "TM-END"] {
        let report = parse(&format!("{header}{row}{row}{end}")).unwrap();
        assert_eq!(report.rows.len(), if end.is_empty() { 1 } else { 2 });
        assert_eq!(report.note == PARTIAL, end != "TM-END");
        assert_eq!(report.startup_sources.unwrap().len(), report.rows.len());
        assert!(report.startup.is_empty());
    }
    let report = parse(&format!("{header}Invalid\tMorgan\tx\t\\Other\\Job\nTM-END")).unwrap();
    assert_eq!(report.rows.len(), 1);
    assert_eq!(report.note, PARTIAL);
    assert!(parse("TM-END").is_err());
}

#[test]
fn powershell_reads_packaged_startup_tasks_with_distinct_ids_and_partial_access() {
    let Some(exe) = super::super::test_shell() else {
        return;
    };
    let mocks = r#"
function Get-CimInstance { [pscustomobject]@{Name='Desktop';User='Morgan';Command='Desk.exe';Location='Startup'} }
function Get-StartApps { [pscustomobject]@{AppID='Mail_xyz!Main'; Name='Mail & Calendar'} }
function Get-AppxPackage {
    foreach ($id in 'inaccessible','readable') {
        [pscustomobject]@{PackageFullName=$id; PackageFamilyName='Mail_xyz'; Name='Mail'}
    }
}
function Get-AppxPackageManifest($Package) {
    if ($Package -eq 'inaccessible') { throw 'Fixture access denied' }
    [xml]@'
<Package xmlns="http://schemas.microsoft.com/appx/manifest/foundation/windows10"
 xmlns:d="http://schemas.microsoft.com/appx/manifest/desktop/windows10"
 xmlns:u="http://schemas.microsoft.com/appx/manifest/uap/windows10/5"
 xmlns:x="urn:example">
 <Applications>
  <Application Id="Main" Executable="Mail.exe">
   <Extensions>
    <d:Extension Category="windows.startupTask" Executable="Tray.exe">
     <d:StartupTask TaskId="Tray" DisplayName="Café&#9;Tray" Enabled="false"/>
     <d:StartupTask TaskId="Other" DisplayName="ms-resource:Title" Enabled="true"/>
    </d:Extension>
    <x:Extension Category="windows.startupTask"><x:StartupTask TaskId="Ignore"/></x:Extension>
    <d:Extension Category="other"><d:StartupTask TaskId="Ignore"/></d:Extension>
    <u:Extension Category="windows.startupTask"><u:StartupTask TaskId="Notify"/></u:Extension>
   </Extensions>
  </Application>
  <Application Id="Reader">
   <Extensions>
    <u:Extension Category="windows.startupTask"><u:StartupTask TaskId="Notify"/></u:Extension>
   </Extensions>
  </Application>
 </Applications>
</Package>
'@
}
"#;
    let script = format!(
        "{}\n{mocks}\n{}",
        super::super::PRELUDE,
        include_str!("../packaged.ps1")
    );
    let output = std::process::Command::new(exe)
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let text = String::from_utf8(output.stdout).unwrap();
    let report = parse(&text).unwrap();
    assert_eq!(report.rows.len(), 5, "{text}");
    assert_eq!(report.note, PARTIAL);
    assert!(report.startup.is_empty());
    assert_eq!(report.rows[1][0], "Café Tray");
    assert_eq!(report.rows[1][2], "Tray.exe");
    assert_eq!(report.rows[2][0], "Mail & Calendar · Other");
    assert_eq!(report.rows[3][0], "Mail & Calendar · Notify");
    assert_eq!(report.rows[3][2], "Mail.exe");
    assert_ne!(
        report.rows[2][0], report.rows[3][0],
        "two tasks with the same Start title need distinct names"
    );
    assert_eq!(report.rows[4][2], "—");
    assert_eq!(report.rows[4][3], "Mail_xyz!Reader · Notify");
    let recorded = serde_json::to_string(&report).unwrap();
    let restored: Report = serde_json::from_str(&recorded).unwrap();
    assert_eq!(restored.rows, report.rows);
    let sources = restored.startup_sources.unwrap();
    assert_eq!(sources[0], StartupSource::Folder);
    assert_eq!(sources[1..], [StartupSource::PackagedApp; 4]);
}

#[test]
fn desktop_failure_recovers_folders_without_discarding_packaged_entries() {
    let Some(exe) = super::super::test_shell() else {
        return;
    };
    let mocks = r#"
function Get-CimInstance {
    [pscustomobject]@{Name='Editor';User='Morgan';Command='Edit.exe';Location='HKCU\Run'}
    throw 'Fixture desktop failure'
}
function Get-ChildItem {
    param($LiteralPath, [switch]$File)
    if ($LiteralPath -eq 'Startup') { throw 'Fixture access denied' }
    if ($LiteralPath -ne 'CommonStartup') { throw 'Unexpected folder' }
    foreach ($name in 'Notes.LNK','Reader.exe','desktop.ini','old.lnk.disabled') {
        [pscustomobject]@{Name=$name;FullName="C:\Shared\$name";Extension=[IO.Path]::GetExtension($name)}
    }
}
function Get-StartApps {}
function Get-AppxPackage { [pscustomobject]@{PackageFamilyName='Mail_xyz';Name='Mail'} }
function Get-AppxPackageManifest {
    [xml]'<Package xmlns:d="http://schemas.microsoft.com/appx/manifest/desktop/windows10"><Applications><Application Id="App"><Extensions><d:Extension Category="windows.startupTask"><d:StartupTask TaskId="Sync"/></d:Extension></Extensions></Application></Applications></Package>'
}
"#;
    let query =
        include_str!("../packaged.ps1").replace("[Environment]::GetFolderPath($scope)", "$scope");
    let read = |mocks: &str| {
        let script = format!("{}\n{mocks}\n{query}", super::super::PRELUDE);
        let out = std::process::Command::new(&exe)
            .args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        parse(&String::from_utf8(out.stdout).unwrap()).unwrap()
    };
    let report = read(mocks);
    use StartupSource::*;
    assert_eq!(
        report.startup_sources.unwrap(),
        [Registry, Folder, Folder, PackagedApp]
    );
    assert_eq!(report.incomplete_startup_sources, [Registry, Folder, Other]);
    assert!(report.startup.is_empty());
    assert_eq!(report.rows[1][2], r"C:\Shared\Notes.LNK");
    assert_eq!(report.rows[1][3], "Common Startup");
    assert_eq!(report.rows[3][3], "Mail_xyz!App · Sync");

    // If CIM has already listed this folder, its names may be resolved
    // differently. A second listing could count the same shortcut twice.
    let streamed = read(&mocks.replace(
        "throw 'Fixture desktop failure'",
        r#"
        [pscustomobject]@{Name='Notes';User='';Command='Notes.exe';Location='Common Startup'}
        throw 'Fixture desktop failure'
    "#,
    ));
    assert_eq!(
        streamed.startup_sources.unwrap(),
        [Registry, Folder, PackagedApp]
    );
    assert_eq!(streamed.rows[1][0], "Notes");
    assert!(streamed.incomplete_startup_sources.contains(&Folder));
}

/// Exercise real known-folder resolution on Windows without disturbing CIM,
/// registering shortcuts or printing paths. Compare against a separate .NET
/// enumeration, including the case where a folder exists but has no entries.
#[cfg(windows)]
#[test]
fn live_desktop_failure_matches_readable_windows_startup_files() {
    if std::env::var_os("TASKMANAGER_CHECK_STARTUP").is_none() {
        return;
    }
    let script = format!(
        "{}\n{}\n{}",
        super::super::PRELUDE,
        r#"
function Get-CimInstance { throw 'Simulated provider failure' }
function Get-StartApps {}
function Get-AppxPackage {}
foreach ($folder in [Environment+SpecialFolder]::Startup,[Environment+SpecialFolder]::CommonStartup) {
    $path = [Environment]::GetFolderPath($folder)
    if (!$path) { continue }
    foreach ($file in [IO.Directory]::EnumerateFiles($path)) {
        if ([IO.Path]::GetExtension($file) -notin '.exe','.lnk') { continue }
        if ([IO.File]::GetAttributes($file) -band ([IO.FileAttributes]::Hidden -bor [IO.FileAttributes]::System)) { continue }
        $file
    }
}
'TM-REFERENCE-END'
"#,
        include_str!("../packaged.ps1")
    );
    let out = std::process::Command::new(super::super::test_shell().unwrap())
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .output()
        .unwrap();
    assert!(out.status.success(), "Startup folder comparison failed");
    let text = String::from_utf8(out.stdout).unwrap();
    let (expected, listing) = text
        .trim_start_matches('\u{feff}')
        .split_once("TM-REFERENCE-END")
        .unwrap();
    let report = parse(listing.trim_start()).unwrap();
    assert!(report.startup_incomplete(StartupSource::Folder));
    assert!(report.startup.is_empty());
    let mut paths = report
        .rows
        .iter()
        .map(|row| row[2].as_str())
        .collect::<Vec<_>>();
    let mut reference = expected.lines().collect::<Vec<_>>();
    paths.sort_unstable();
    reference.sort_unstable();
    assert!(paths == reference, "Startup folder contents differ");
    eprintln!(
        "Windows Startup folder fallback matched {} files",
        paths.len()
    );
}
