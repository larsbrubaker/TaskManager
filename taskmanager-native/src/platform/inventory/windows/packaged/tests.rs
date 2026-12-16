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
function Get-Item {}
function Get-ChildItem {}
function Get-CimInstance { [pscustomobject]@{Name='Desktop';User='Morgan';Command='Desk.exe';Location='Startup'} }
function Get-StartApps {
    foreach ($app in 'Main','Reader') {
        [pscustomobject]@{AppID="Mail_xyz!$app"; Name='Mail & Calendar'}
    }
}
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
    assert_eq!(report.rows[3][0], "Mail & Calendar · Notify · Main");
    assert_eq!(report.rows[4][0], "Mail & Calendar · Notify · Reader");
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
function Get-Item { throw 'Fixture no keys' }
function Get-ChildItem {
    param($LiteralPath, [switch]$File, [switch]$Force)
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
        [Registry, Folder, Folder, PackagedApp]
    );
    assert_eq!(streamed.rows[1][0], "Notes");
    assert_eq!(streamed.rows[1][2], "Notes.exe");
    assert_eq!(streamed.rows[2][2], r"C:\Shared\Reader.exe");
    assert_eq!(streamed.rows[3][3], "Mail_xyz!App · Sync");
    assert!(streamed.incomplete_startup_sources.contains(&Folder));
}

/// Exercise real Run keys and known folders on Windows without disturbing CIM,
/// registering shortcuts or printing paths. Compare against a separate .NET
/// enumeration, including the case where a folder exists but has no entries.
#[cfg(windows)]
#[test]
fn live_desktop_failure_matches_readable_windows_startup_files() {
    if std::env::var_os("TASKMANAGER_CHECK_STARTUP").is_none() {
        return;
    }
    for failed in [true, false] {
        check_startup_files(failed);
    }
}

#[cfg(windows)]
fn check_startup_files(failed: bool) {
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
        if ([IO.Path]::GetExtension($file) -notin '.exe','.lnk','.bat','.cmd','.appref-ms','.url','.website','.js','.wsf','.vbs','.com','.wsh','.jse','.vbe') { continue }
        $file
    }
}
'TM-REFERENCE-KEYS'
foreach ($path in 'HKCU\Software\Microsoft\Windows\CurrentVersion\Run',
                  'HKLM\Software\Microsoft\Windows\CurrentVersion\Run',
                  'HKLM\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run',
                  'HKCU\Software\Microsoft\Windows\CurrentVersion\RunOnce',
                  'HKLM\Software\Microsoft\Windows\CurrentVersion\RunOnce',
                  'HKLM\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\RunOnce',
                  'HKCU\Software\Microsoft\Windows\CurrentVersion\Policies\Explorer\Run',
                  'HKLM\Software\Microsoft\Windows\CurrentVersion\Policies\Explorer\Run') {
    $base = if ($path.StartsWith('HKCU')) { [Microsoft.Win32.Registry]::CurrentUser } else { [Microsoft.Win32.Registry]::LocalMachine }
    $referenceKey = $base.OpenSubKey($path.Substring(5), $false)
    if (!$referenceKey) { continue }
    try {
        foreach ($entry in $referenceKey.GetValueNames()) {
            if (!$entry) { continue }
            $value = $referenceKey.GetValue($entry, $null, [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
            if ($value -is [string] -and ![string]::IsNullOrWhiteSpace($value)) {
                WriteRow $entry '' $value $path
            }
        }
    } finally { $referenceKey.Dispose() }
}
'TM-REFERENCE-END'
"#,
        include_str!("../packaged.ps1")
    );
    let script = if failed {
        script
    } else {
        script.replace("throw 'Simulated provider failure'", "")
    };
    let out = std::process::Command::new(super::super::test_shell().unwrap())
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .output()
        .unwrap();
    assert!(out.status.success(), "Desktop startup comparison failed");
    let text = String::from_utf8(out.stdout).unwrap();
    let (expected, listing) = text
        .trim_start_matches('\u{feff}')
        .split_once("TM-REFERENCE-END")
        .unwrap();
    let (files, keys) = expected.split_once("TM-REFERENCE-KEYS").unwrap();
    let report = parse(listing.trim_start_matches(['\r', '\n'])).unwrap();
    let sources = report.startup_sources.as_ref().unwrap();
    let mut actual = report
        .rows
        .iter()
        .zip(sources)
        .filter(|(_, source)| **source == StartupSource::Registry)
        .map(|(row, _)| (&row[0], &row[2], &row[3]))
        .collect::<Vec<_>>();
    let reference = windows_startup(keys).unwrap();
    let mut values = reference
        .rows
        .iter()
        .map(|row| (&row[0], &row[2], &row[3]))
        .collect::<Vec<_>>();
    actual.sort_unstable();
    values.sort_unstable();
    assert!(actual == values, "Run, RunOnce and policy entries differ");
    assert_eq!(report.startup_incomplete(StartupSource::Registry), failed);
    eprintln!(
        "Windows Registry fallback matched {} Run, RunOnce and policy entries",
        actual.len()
    );
    assert_eq!(report.startup_incomplete(StartupSource::Folder), failed);
    assert!(report.startup.is_empty());
    let mut paths = report
        .rows
        .iter()
        .zip(sources)
        .filter(|(_, source)| **source == StartupSource::Folder)
        .map(|(row, _)| row[2].as_str())
        .collect::<Vec<_>>();
    let mut reference = files.lines().collect::<Vec<_>>();
    paths.sort_unstable();
    reference.sort_unstable();
    assert!(paths == reference, "Startup folder contents differ");
    eprintln!(
        "Windows Startup folder fallback matched {} files (provider failed = {failed})",
        paths.len()
    );
}

#[test]
fn failed_desktop_query_recovers_distinct_run_values_without_expanding_commands() {
    let Some(exe) = super::super::test_shell() else {
        return;
    };
    let mocks = r#"
function Get-CimInstance {
    [pscustomobject]@{Name='EDITOR';User='Morgan';Command='Streamed';Location='HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Run'}
    [pscustomobject]@{Name='Alias';User='Morgan';Command='Streamed by SID';Location='HKU\S-1-5-21-123\Software\Microsoft\Windows\CurrentVersion\Run'}
    throw 'Interrupted'
}
function Get-Item($LiteralPath) {
    if ($LiteralPath -like '*\Policies\Explorer\Run') { return }
    if ($LiteralPath -like '*RunOnce') { return }
    if ($LiteralPath -like 'HKLM:*' -and $LiteralPath -notlike '*WOW6432Node*') { throw 'Denied' }
    $key = [pscustomobject]@{Machine=($LiteralPath -like 'HKLM:*')}
    $key | Add-Member ScriptMethod GetValueNames {
        if ($this.Machine) { return @('Editor') }
        return @('Editor','Alias','Missing','Binary','Empty','','Cloud')
    }
    $key | Add-Member ScriptMethod GetValue {
        param($name,$fallback,$options)
        if ($options -ne 'DoNotExpandEnvironmentNames') { throw 'Expected raw command' }
        if ($name -eq 'Missing') { throw 'Removed' }
        if ($name -eq 'Binary') { return 7 }
        if ($name -eq 'Empty') { return '   ' }
        if ($name -eq 'Cloud') { return '"%USERPROFILE%\Cloud.exe" /quiet' }
        return 'Editor.exe'
    }
    $key
}
function Get-ChildItem {}
function Get-StartApps {}
function Get-AppxPackage {}
"#;
    let script = format!(
        "{}\n{mocks}\n{}",
        super::super::PRELUDE,
        include_str!("../packaged.ps1").replace(
            "[Security.Principal.WindowsIdentity]::GetCurrent().User.Value",
            "'S-1-5-21-123'"
        )
    );
    let out = std::process::Command::new(exe)
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let report = parse(&String::from_utf8(out.stdout).unwrap()).unwrap();
    assert_eq!(report.rows.len(), 4);
    assert_eq!(report.rows[0][2], "Streamed");
    assert_eq!(report.rows[2][2], r#""%USERPROFILE%\Cloud.exe" /quiet"#);
    assert_eq!(report.rows[3][0], "Editor");
    assert!(report.rows[3][3].contains("WOW6432Node"));
    assert!(report.startup_incomplete(StartupSource::Registry));
    assert_eq!(
        report.startup_sources.unwrap(),
        [StartupSource::Registry; 4]
    );
    assert!(report.startup.is_empty());
}

#[test]
fn successful_desktop_query_still_recovers_run_and_run_once_by_scope() {
    let Some(exe) = super::super::test_shell() else {
        return;
    };
    let mocks = r#"
function Get-ChildItem {}
function Get-CimInstance {
    [pscustomobject]@{Name='SYNC';User='Morgan';Command='From provider';Location='HKEY_USERS\S-1-5-21-123\Software\Microsoft\Windows\CurrentVersion\RunOnce'}
}
function Get-Item($LiteralPath) {
    if ($LiteralPath -like '*\Policies\Explorer\Run') { return }
    if ($LiteralPath -like '*WOW6432Node*RunOnce') { throw 'Access denied' }
    $key = [pscustomobject]@{}
    $key | Add-Member ScriptMethod GetValueNames { 'Sync' }
    $key | Add-Member ScriptMethod GetValue { '%LOCALAPPDATA%\Sync.exe' }
    $key
}
function Get-StartApps {}
function Get-AppxPackage {}
"#;
    let script = format!(
        "{}\n{mocks}\n{}",
        super::super::PRELUDE,
        include_str!("../packaged.ps1").replace(
            "[Security.Principal.WindowsIdentity]::GetCurrent().User.Value",
            "'S-1-5-21-123'"
        )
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
    let report = parse(&String::from_utf8(output.stdout).unwrap()).unwrap();
    assert_eq!(report.rows.len(), 5);
    assert_eq!(report.rows[0][2], "From provider");
    assert!(report.rows[1..]
        .iter()
        .all(|r| r[2] == r"%LOCALAPPDATA%\Sync.exe"));
    assert_eq!(
        report
            .rows
            .iter()
            .filter(|r| r[3].ends_with("RunOnce"))
            .count(),
        2
    );
    assert_eq!(report.incomplete_startup_sources, [StartupSource::Registry]);
    assert_eq!(report.note, DESKTOP_PARTIAL);
    assert!(report.startup.is_empty());
    assert_eq!(
        report.startup_sources.unwrap(),
        [StartupSource::Registry; 5]
    );
}

#[test]
fn successful_query_checks_unrepresented_startup_folders_independently() {
    let Some(exe) = super::super::test_shell() else {
        return;
    };
    let mocks = r#"
function Get-CimInstance {
    [pscustomobject]@{Name='Desk';User='Morgan';Command='Desk.exe';Location='User Startup'}
}
function Get-Item {}
function Get-ChildItem {
    param($LiteralPath, [switch]$File, [switch]$Force)
    if (!$File) { throw 'Files only' }
    if (!$Force) { throw 'Missing hidden entries' }
    if ($LiteralPath -eq 'Startup') {
        [pscustomobject]@{Name='Desk.lnk';FullName='C:\Personal\Desk.lnk';Extension='.lnk'}
    } else {
        [pscustomobject]@{Name='Reader.LNK';FullName='C:\Shared\Reader.LNK';Extension='.LNK'}
    }
}
function Get-StartApps {}
function Get-AppxPackage {}
"#;
    let read = |functions: &str| {
        let query = include_str!("../packaged.ps1")
            .replace("[Environment]::GetFolderPath($scope)", "$scope");
        let script = format!("{}\n{functions}\n{query}", super::super::PRELUDE);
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
    assert_eq!(report.rows.len(), 2);
    assert_eq!(report.rows[0][2], "Desk.exe");
    assert_eq!(report.rows[1][2], r"C:\Shared\Reader.LNK");
    assert_eq!(report.rows[1][3], "Common Startup");
    assert!(report.incomplete_startup_sources.is_empty());
    assert!(report.startup.is_empty());

    // One resolved shortcut must not hide unrelated files in its folder.
    // Match names case-insensitively, including extensions, and keep the
    // same name in the other scope. No real files or link targets exist.
    let mixed = mocks
        .replace("Name='Desk';", "Name='dESK';")
        .replace("function Get-CimInstance {",r#"function Get-CimInstance {
    [pscustomobject]@{Name='Weekly.cmd';User='Morgan';Command='Resolved batch';Location='Startup'}
    [pscustomobject]@{Name='Display title';User='Morgan';Command='"C:\Personal\Team Chat.exe"';Location='Startup'}
"#)
        .replace("if ($LiteralPath -eq 'Startup') {",r#"
    if ($LiteralPath -eq 'Startup') {
        foreach ($name in 'Weekly.CMD','Team Chat.exe','Reader.lnk','Daily check.vbs') {
            [pscustomobject]@{Name=$name;FullName="C:\Personal\$name";Extension=[IO.Path]::GetExtension($name)}
        }
"#);
    let recovered = read(&mixed.replace("User='Morgan'", "User=[Environment]::UserName"));
    assert_eq!(recovered.startup_files.len(), 2);
    assert_eq!(recovered.startup_files[&0], r"C:\Personal\Weekly.CMD");
    assert_eq!(recovered.startup_files[&2], r"C:\Personal\Desk.lnk");
    assert_eq!(
        recovered
            .rows
            .iter()
            .map(|row| row[2].as_str())
            .collect::<Vec<_>>(),
        [
            "Resolved batch",
            r#""C:\Personal\Team Chat.exe""#,
            "Desk.exe",
            r"C:\Personal\Reader.lnk",
            r"C:\Personal\Daily check.vbs",
            r"C:\Shared\Reader.LNK"
        ]
    );
    assert_eq!(
        recovered.startup_sources.unwrap(),
        [StartupSource::Folder; 6]
    );
    assert!(recovered.incomplete_startup_sources.is_empty() && recovered.startup.is_empty());

    // A folder can contain direct batch files alongside shortcuts. The
    // same file name in a different scope is a separate registration.
    let scripts = mocks
        .replace("[pscustomobject]@{Name='Desk';User='Morgan';Command='Desk.exe';Location='User Startup'}", "")
        .replace("if (!$File) { throw 'Files only' }", r#"
    if (!$File) { throw 'Files only' }
    foreach ($name in 'Daily Report.CmD','Clean.bAt','Old.cmd.disabled','Draft.bat.txt') {
        [pscustomobject]@{Name=$name;FullName="C:\$LiteralPath\$name";Extension=[IO.Path]::GetExtension($name)}
    }
"#);
    let batch = read(&scripts);
    assert_eq!(batch.rows.len(), 6);
    assert_eq!(batch.rows[0][2], r"C:\Startup\Daily Report.CmD");
    assert_eq!(batch.rows[0][3], "Startup");
    assert_eq!(batch.rows[4][2], r"C:\CommonStartup\Clean.bAt");
    assert_eq!(batch.rows[4][3], "Common Startup");
    assert_eq!(batch.startup_sources.unwrap(), [StartupSource::Folder; 6]);
    assert!(batch.startup.is_empty());
    assert!(batch.incomplete_startup_sources.is_empty());

    // Keep both scopes, even with identical names. Only the file metadata
    // exists in this fixture. A reader that opens links cannot resolve them.
    let links = scripts.replace(
        "'Daily Report.CmD','Clean.bAt','Old.cmd.disabled','Draft.bat.txt'",
        "'Team Portal.UrL','Reports.WeBSite','My App.AppRef-MS','Old.url.disabled','Read.website.txt','Draft.appref-ms.bak'",
    );
    let report = read(&links);
    assert_eq!(report.rows.len(), 8);
    for (scope, rows) in ["Startup", "CommonStartup"]
        .into_iter()
        .zip(report.rows.as_chunks::<4>().0)
    {
        for (row, name) in
            rows.iter()
                .zip(["Team Portal.UrL", "Reports.WeBSite", "My App.AppRef-MS"])
        {
            assert_eq!(row[0], name);
            assert_eq!(row[2], format!(r"C:\{scope}\{name}"));
            assert_eq!(
                row[3],
                if scope == "Startup" {
                    "Startup"
                } else {
                    "Common Startup"
                }
            );
        }
    }
    assert_eq!(report.startup_sources.unwrap(), [StartupSource::Folder; 8]);
    assert!(report.startup.is_empty() && report.incomplete_startup_sources.is_empty());

    // No file contents exist. Keep direct Windows Script Host files
    // even when one folder has already been represented by the provider.
    let hosts = mocks.replace(
        "if (!$File) { throw 'Files only' }",
        r#"
    if ($LiteralPath -eq 'Startup') {
        if ($script:listedPersonal) { throw 'Duplicate enumeration' }
        $script:listedPersonal = $true
        [pscustomobject]@{Name='Desk.lnk';FullName='C:\Personal\Desk.lnk';Extension='.lnk'}
        return
    }
    if ($LiteralPath -ne 'CommonStartup') { throw 'Unexpected directory' }
    foreach ($name in 'Daily check.VbS','Launch.Js','Update.WsF','Archive.Vbe','Team.jSe','Legacy.COM','Job.WsH','old.com.txt','job.wsh.disabled','Old.vbs.bak','helper.js.txt','old.wsf.disabled','readme.txt') {
        [pscustomobject]@{Name=$name;FullName="C:\Shared\$name";Extension=[IO.Path]::GetExtension($name)}
    }
"#,
    );
    let report = read(&hosts);
    assert_eq!(report.rows.len(), 9);
    assert_eq!(report.rows[0][2], "Desk.exe");
    for (row, name) in report.rows[1..].iter().zip([
        "Daily check.VbS",
        "Launch.Js",
        "Update.WsF",
        "Archive.Vbe",
        "Team.jSe",
        "Legacy.COM",
        "Job.WsH",
        "Reader.LNK",
    ]) {
        assert_eq!(row[0], name);
        assert_eq!(row[2], format!(r"C:\Shared\{name}"));
        assert_eq!(row[3], "Common Startup");
    }
    assert_eq!(report.startup_sources.unwrap(), [StartupSource::Folder; 9]);
    assert!(report.startup.is_empty() && report.incomplete_startup_sources.is_empty());

    let partial = read(
        &mocks
            .replace("User Startup", "Common Startup")
            .replace("Extension='.lnk'}", "Extension='.lnk'}; throw 'Denied'"),
    );
    assert_eq!(partial.rows.len(), 2);
    assert_eq!(partial.rows[1][2], r"C:\Personal\Desk.lnk");
    assert_eq!(partial.rows[1][3], "Startup");
    assert_eq!(partial.incomplete_startup_sources, [StartupSource::Folder]);
    assert_eq!(partial.note, DESKTOP_PARTIAL);
}

#[test]
fn policy_startup_preserves_scope_and_deduplicates_provider_aliases() {
    let Some(exe) = super::super::test_shell() else {
        return;
    };
    let mocks = r#"
function Get-CimInstance {
    [pscustomobject]@{Name='1';User='Morgan';Command='Provided';Location='HKEY_USERS\S-1-5-21-123\Software\Microsoft\Windows\CurrentVersion\Policies\Explorer\Run'}
}
function Get-Item($LiteralPath) {
    if ($LiteralPath -notlike '*\Policies\Explorer\Run') { return }
    if ($LiteralPath -like '*WOW6432Node*') { throw 'Unexpected duplicate view' }
    $key = [pscustomobject]@{User=($LiteralPath -like 'HKCU:*')}
    $key | Add-Member ScriptMethod GetValueNames {
        if ($this.User) { return @('1','2') }
        return @('1')
    }
    $key | Add-Member ScriptMethod GetValue {
        param($name,$fallback,$options)
        if ($options -ne 'DoNotExpandEnvironmentNames') { throw 'Expected raw command' }
        if ($this.User) {return '%LOCALAPPDATA%\Notes.exe'}
        return 'Calendar.exe'
    }
    $key
}
function Get-ChildItem {}
function Get-StartApps {}
function Get-AppxPackage {}
"#;
    let script = format!(
        "{}\n{mocks}\n{}",
        super::super::PRELUDE,
        include_str!("../packaged.ps1").replace(
            "[Security.Principal.WindowsIdentity]::GetCurrent().User.Value",
            "'S-1-5-21-123'"
        )
    );
    for denied in [false, true] {
        let code = if denied {
            script.replace("return 'Calendar.exe'", "throw 'Denied'")
        } else {
            script.clone()
        };
        let output = std::process::Command::new(&exe)
            .args(["-NoProfile", "-NonInteractive", "-Command", &code])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let r = parse(&String::from_utf8(output.stdout).unwrap()).unwrap();
        assert_eq!(r.rows.len(), if denied { 2 } else { 3 });
        assert_eq!(r.rows[0][2], "Provided");
        assert_eq!(r.rows[1][2], r"%LOCALAPPDATA%\Notes.exe");
        assert!(r.rows[1][3].starts_with("HKCU\\"));
        if !denied {
            assert_eq!(r.rows[2][2], "Calendar.exe");
            assert!(r.rows[2][3].starts_with("HKLM\\"));
        }
        assert!(r.startup.is_empty());
        assert_eq!(r.startup_incomplete(StartupSource::Registry), denied);
        assert_eq!(
            r.startup_sources.unwrap(),
            vec![StartupSource::Registry; r.rows.len()]
        );
    }
}

#[test]
fn ambiguous_folder_names_only_hide_the_conflicting_candidates() {
    let listing = concat!(
        "Résumé\tMorgan\tResolved program\tUser Startup\n",
        "TM-FILES\n",
        "RÉSUMÉ.lnk\tMorgan\tC:\\Personal\\RÉSUMÉ.lnk\tStartup\n",
        "Résumé.cmd\tMorgan\tC:\\Personal\\Résumé.cmd\tStartup\n",
        "Calendar.exe\tMorgan\tC:\\Personal\\Calendar.exe\tStartup\n",
        "Résumé.cmd\t\tC:\\Shared\\Résumé.cmd\tCommon Startup\n",
        "TM-PACKAGES\nTM-END"
    );
    let report = parse(listing).unwrap();
    assert_eq!(report.incomplete_startup_sources, [StartupSource::Folder]);
    assert_eq!(report.note, DESKTOP_PARTIAL);
    assert!(report.startup_files.is_empty());
    assert_eq!(
        report
            .rows
            .iter()
            .map(|r| r[2].as_str())
            .collect::<Vec<_>>(),
        [
            "Resolved program",
            r"C:\Personal\Calendar.exe",
            r"C:\Shared\Résumé.cmd"
        ]
    );
    assert_eq!(report.startup_sources.unwrap(), [StartupSource::Folder; 3]);
    let exact = parse(&listing.replacen("Résumé\t", "Résumé.CMD\t", 1)).unwrap();
    assert!(exact.incomplete_startup_sources.is_empty());
    assert_eq!(exact.rows.len(), 4);
    assert_eq!(exact.rows[1][0], "RÉSUMÉ.lnk");
    let unknown = parse(&listing.replacen("Résumé\t", "Unrelated title\t", 1)).unwrap();
    assert_eq!(unknown.incomplete_startup_sources, [StartupSource::Folder]);
    assert_eq!(unknown.rows.len(), 2);
    assert_eq!(unknown.rows[1][3], "Common Startup");
}

#[test]
fn attach_only_unique_scoped_startup_files_and_keep_the_command() {
    let source = concat!(
        "Desk\tPC\\Morgan\tDesk.exe --personal\tUser Startup\n",
        "Desk\t\tDesk.exe --shared\tCommon Startup\n",
        "TM-FILES\nTM-ACCOUNT\tPC\\Morgan\n",
        "DESK.lnk\tMorgan\tC:\\Personal\\DESK.lnk\tStartup\n",
        "Desk.LNK\t\tC:\\Shared\\Desk.LNK\tCommon Startup\n",
        "TM-PACKAGES\nTM-END"
    );
    let report = parse(source).unwrap();
    assert_eq!(report.rows.len(), 2);
    assert_eq!(report.rows[0][2], "Desk.exe --personal");
    assert_eq!(report.rows[1][2], "Desk.exe --shared");
    assert_eq!(report.startup_files[&0], r"C:\Personal\DESK.lnk");
    assert_eq!(report.startup_files[&1], r"C:\Shared\Desk.LNK");
    let other = parse(&source.replacen(r"PC\Morgan", r"OTHER\Morgan", 1)).unwrap();
    assert_eq!(other.startup_files.len(), 1);
    assert!(other.startup_files.contains_key(&1));
    let repeated = parse(&format!("Desk\tMorgan\tAnother.exe\tStartup\n{source}")).unwrap();
    assert_eq!(repeated.startup_files.len(), 1);
    assert!(repeated.startup_files.contains_key(&2));
    for partial in ["TM-FOLDER-PARTIAL", "TM-DESKTOP-PARTIAL"] {
        let partial = parse(&format!("{partial}\n{source}")).unwrap();
        assert!(partial.startup_files.is_empty());
    }
}

#[test]
fn shared_app_and_task_ids_distinguish_package_families_in_either_order() {
    let a = "Studio\tMe\tEditor.exe\tStudio.Pro_xyz!App · Backup";
    let b = "Studio\tMe\tEditor.exe\tStudio.Basic_xyz!App · Backup";
    let c = "Studio\tMe\tEditor.exe\tStudio.Basic_xyz!App · Calendar";
    for rows in [[a, b, c], [c, b, a]] {
        let listing = format!("TM-PACKAGES\n{}\nTM-END", rows.join("\n"));
        let report = parse(&listing).unwrap();
        assert_eq!(report.rows.len(), 3);
        for row in report.rows {
            let expected = if row[3].ends_with("Calendar") {
                "Studio · Calendar"
            } else if row[3].contains("Pro") {
                "Studio · Backup · Studio.Pro_xyz"
            } else {
                "Studio · Backup · Studio.Basic_xyz"
            };
            assert_eq!(row[0], expected);
        }
    }
}
