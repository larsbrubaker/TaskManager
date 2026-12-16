//! Exercise the Windows command and file join without touching a real profile.
use super::{parse, StartupSource};

#[test]
fn personal_startup_files_match_the_account_even_when_names_are_unresolved() {
    let Some(shell) = super::super::test_shell() else {
        return;
    };
    let query = include_str!("../packaged.ps1")
        .replace("[Environment]::GetFolderPath($scope)", "$scope")
        .replace(
            "[Security.Principal.WindowsIdentity]::GetCurrent().User.Value",
            "'S-1-5-21-10-11-12-1001'",
        );
    let mocks = r#"
function Get-CimInstance {
    [pscustomobject]@{Name='TM-PERSONAL';User='';Command='First';Location='Startup'}
    [pscustomobject]@{Name='Desk';User=[Environment]::UserName;UserSID='S-1-5-21-20-21-22-1001';Command='Other';Location='User Startup'}
    [pscustomobject]@{Name='Desk';User='';UserSID='S-1-5-21-10-11-12-1001';Command='Mine';Location='Startup'}
    [pscustomobject]@{Name='Calendar';User='';UserSID='S-1-12-1-10-11-12-13';Command='Other';Location='Startup'}
    [pscustomobject]@{Name='Team';User='';UserSID='S-1-5-21-20-21-22-1001';Command='Shared';Location='Common Startup'}
    [pscustomobject]@{Name='Unknown';User='';UserSID='S-1-1-0';Command='Unknown';Location='Startup'}
}
function Get-Item {}
function Get-ChildItem {
    param($LiteralPath, [switch]$File, [switch]$Force)
    $names = if ($LiteralPath -eq 'Startup') { 'TM-PERSONAL','Desk','Calendar','Unknown' } else { 'Team' }
    foreach ($name in $names) {
        [pscustomobject]@{Name="$name.lnk";Extension='.lnk';FullName="C:\$LiteralPath\$name.lnk"}
    }
}
function Get-StartApps {}
function Get-AppxPackage {}
"#;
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
    let listing = String::from_utf8(out.stdout).unwrap();
    assert!(
        !listing.contains("S-1-"),
        "account identifiers must stay in the reader"
    );
    let report = parse(&listing).unwrap();
    assert_eq!(report.rows.len(), 7);
    assert_eq!(report.rows[0][0], "TM-PERSONAL");
    assert_eq!(report.rows[1][2], "Other");
    assert_eq!(report.rows[2][2], "Mine");
    assert_eq!(report.rows[6][2], r"C:\Startup\Calendar.lnk");
    assert_eq!(report.startup_files.len(), 2);
    assert_eq!(report.startup_files[&2], r"C:\Startup\Desk.lnk");
    assert_eq!(report.startup_files[&4], r"C:\CommonStartup\Team.lnk");
    assert_eq!(report.startup_sources.unwrap(), [StartupSource::Folder; 7]);
    assert!(report.incomplete_startup_sources.is_empty());
    assert!(report.startup.is_empty());
}
