//! Fixed read-only local Windows queries. No input from the UI is evaluated.
mod appx;
pub(super) mod icons;
pub(crate) mod logon;
mod msi;
#[cfg(test)]
mod package_check;
mod packaged;
use super::*;
use taskmanager_core::platform::parse::reports::windows_row;
pub(super) fn local(request: Request) -> Result<Report, String> {
    let report = desktop(request)?;
    #[cfg(windows)]
    if request == Request::Applications {
        return Ok(appx::merge(report, appx::list()));
    }
    #[cfg(windows)]
    if request == Request::Startup {
        return Ok(logon::list(report));
    }
    Ok(report)
}

#[cfg(windows)]
pub(crate) fn uninstall(
    choice: taskmanager_core::platform::inventory::apps::Removal,
) -> Result<Report, String> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = LOCK.try_lock().map_err(|_| "Uninstall unavailable")?;
    if appx::identity(&choice.row[3]).is_some() {
        appx::remove(choice, appx::list()?, appx::run, || {
            let packages = appx::list()?;
            Ok(appx::merge(desktop(Request::Applications)?, Ok(packages)))
        })
    } else {
        msi::uninstall(choice)
    }
}

const PRELUDE: &str = r#"$ErrorActionPreference='Stop'
[Console]::OutputEncoding=[System.Text.Encoding]::UTF8
function WriteRow($a,$b,$c,$d) { ([string[]]($a,$b,$c,$d) -replace '[\r\n\t]', ' ') -join [char]9 }
"#;

const SERVICE_QUERY: &str = r#"Get-CimInstance Win32_Service | ForEach-Object {
    $row = WriteRow $_.DisplayName $_.State $_.ProcessId $_.Name
    $meta = WriteRow $_.Description $_.StartMode $_.AcceptStop $_.PathName
    $row + [char]9 + $meta
}
'TM-END'"#;

fn desktop(request: Request) -> Result<Report, String> {
    use Request::*;
    let (query, note) = match request {
        Services => (SERVICE_QUERY, "Windows services"),
        Startup => (include_str!("windows/packaged.ps1"), ""),
        Applications => (
            include_str!("windows/applications.ps1"),
            "Registered desktop applications · estimated sizes",
        ),
        Drivers => (
            r#"Get-CimInstance Win32_SystemDriver | ForEach-Object { $state=if ($_.State -eq 'Running') {'Loaded'} elseif ($_.State -eq 'Stopped') {'Not loaded'} else {$_.State}; WriteRow $_.DisplayName $state '' $_.Name }"#,
            "Windows system drivers",
        ),
        Connections => (
            r#"$names=@{}; Get-Process | ForEach-Object {$names[$_.Id]=$_.Name}
Get-NetTCPConnection | ForEach-Object {WriteRow "$($names[$_.OwningProcess]) · $($_.OwningProcess)" 'TCP' $_.State "[$($_.LocalAddress)]:$($_.LocalPort) -> [$($_.RemoteAddress)]:$($_.RemotePort)"}
Get-NetUDPEndpoint | ForEach-Object {WriteRow "$($names[$_.OwningProcess]) · $($_.OwningProcess)" 'UDP' 'Bound' "[$($_.LocalAddress)]:$($_.LocalPort)"}"#,
            "Local TCP and UDP endpoints",
        ),
        _ => return Err("Unsupported listing".into()),
    };
    let shell = PathBuf::from(std::env::var_os("SystemRoot").ok_or("System folder unavailable")?)
        .join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let text = output(
        shell.to_str().ok_or("Invalid system folder")?,
        &[
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            &format!("{PRELUDE}{query}"),
        ],
    )?;
    if request == Startup {
        return packaged::parse(&text);
    }
    if request == Applications {
        let report = application_listing(&text, note)?;
        #[cfg(windows)]
        let report = {
            let mut checked = report;
            msi::match_products(&mut checked, msi::registered);
            checked
        };
        return Ok(report);
    }
    if request == Services {
        return service_rows(&text, note);
    }
    let rows = text.lines().filter_map(windows_row).collect();
    Ok(Report {
        rows,
        note: note.into(),
        ..Default::default()
    })
}

// PowerShell can leave complete-looking rows on stdout after a pipeline fails.
fn complete_listing<'a>(text: &'a str, error: &str) -> Result<&'a str, String> {
    text.trim_start_matches('\u{feff}')
        .trim_end_matches(['\r', '\n'])
        .strip_suffix("TM-END")
        .filter(|s| s.is_empty() || s.ends_with('\n'))
        .ok_or_else(|| error.to_owned())
}

fn application_listing(text: &str, note: &str) -> Result<Report, String> {
    let rows = complete_listing(text, "Incomplete Windows application listing")?;
    application_rows(rows, note)
}

fn application_rows(text: &str, note: &str) -> Result<Report, String> {
    use taskmanager_core::platform::inventory::apps::Application;
    let mut report = Report {
        note: note.into(),
        ..Default::default()
    };
    for line in text.lines().filter(|s| !s.is_empty()) {
        let invalid = "Unrecognized Windows application listing";
        let (line, windows_installer) = if line.matches('\t').count() == 8 {
            let (fields, kind) = line.rsplit_once('\t').ok_or(invalid)?;
            (fields, kind == "MSI")
        } else {
            (line, false)
        };
        let split = line.match_indices('\t').nth(3).ok_or(invalid)?.0;
        let row = windows_row(&line[..split]).ok_or(invalid)?;
        let [publisher, size, identifier, display_icon] =
            windows_row(&line[split + 1..]).ok_or(invalid)?;
        report.apps.push(Application {
            publisher: if publisher == "—" {
                String::new()
            } else {
                publisher
            },
            size: size
                .parse::<u64>()
                .ok()
                .filter(|v| *v > 0)
                .and_then(|v| v.checked_mul(1024)),
            identifier,
            windows_installer,
            icon: icons::load(&display_icon),
            ..Default::default()
        });
        report.rows.push(row);
    }
    Ok(report)
}

fn service_rows(text: &str, note: &str) -> Result<Report, String> {
    use sha2::{Digest, Sha256};
    use taskmanager_core::platform::{inventory::ServiceInfo, parse::reports::windows_service};
    let text = complete_listing(text, "Incomplete Windows service listing")?;
    let mut names = std::collections::HashSet::new();
    let mut report = Report {
        note: note.into(),
        ..Default::default()
    };
    #[cfg(windows)]
    let manager = super::scm::Manager::open().ok();
    for line in text.lines().filter(|s| !s.is_empty()) {
        let (row, meta) = windows_service(line).ok_or("Unrecognized Windows service listing")?;
        if !names.insert(row[3].to_lowercase()) {
            return Err("Duplicate Windows service name".into());
        }
        #[cfg(windows)]
        let writable = manager.as_ref().is_some_and(|m| m.can_manage(&row));
        #[cfg(not(windows))]
        let writable = false;
        let editable = writable
            && meta[1] != "Disabled"
            && meta[3] != "—"
            && (row[1] == "Stopped" || (row[1] == "Running" && meta[2] == "True"));
        let revision = editable.then(|| {
            let mut hash = Sha256::new();
            for field in [&row[3], &meta[1], &meta[3]] {
                hash.update(field.as_bytes());
                hash.update([0]);
            }
            hash.finalize().into()
        });
        report.services.push(ServiceInfo {
            description: meta[0].clone(),
            revision,
        });
        report.rows.push(row);
    }
    Ok(report)
}

#[cfg(test)]
fn test_shell() -> Option<std::path::PathBuf> {
    if cfg!(windows) {
        return Some(
            std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap())
                .join(r"System32\WindowsPowerShell\v1.0\powershell.exe"),
        );
    }
    std::env::var_os("TASKMANAGER_TEST_PWSH").map(std::path::PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inventory_fields_preserve_empty_columns_and_sanitize_delimiters() {
        let Some(shell) = test_shell() else { return };
        let script = format!(
            r#"{PRELUDE}
WriteRow $null 0 $false "First`tline`r`nSecond"
WriteRow 'C:\Example folder' $true '' $null"#
        );
        let output = std::process::Command::new(shell)
            .args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .output()
            .unwrap();
        assert!(output.status.success());
        let text = String::from_utf8(output.stdout).unwrap();
        assert_eq!(
            text.trim_start_matches('\u{feff}')
                .lines()
                .collect::<Vec<_>>(),
            [
                "\t0\tFalse\tFirst line  Second",
                "C:\\Example folder\tTrue\t\t"
            ]
        );
    }

    #[test]
    fn windows_service_scan_requires_a_complete_unambiguous_listing() {
        let row = "Files\tRunning\t123\tFixtureSvc\tFile sync\tAuto\tFalse\tapp";
        for bad in [
            row.to_owned(),
            format!("{row}TM-END"),
            format!("{row}\n{}\nTM-END", row.to_lowercase()),
        ] {
            assert!(service_rows(&bad, "").is_err());
        }
        let report = service_rows(&format!("\u{feff}{row}\r\nTM-END\r\n"), "").unwrap();
        assert_eq!(report.rows.len(), 1);
        assert_eq!(report.services[0].description, "File sync");
    }

    #[test]
    fn windows_service_scan_detects_a_pipeline_failure_after_one_row() {
        let Some(shell) = test_shell() else { return };
        for fail in [false, true] {
            let tail = if fail { "throw 'fixture failure'" } else { "" };
            let script = format!(
                r#"{PRELUDE}
function Get-CimInstance {{
    [pscustomobject]@{{DisplayName='Files';State='Running';ProcessId=123;Name='FixtureSvc';Description="File`tsync";StartMode='Auto';AcceptStop=$false;PathName='app'}}
    {tail}
}}
{SERVICE_QUERY}"#
            );
            let output = std::process::Command::new(&shell)
                .args(["-NoProfile", "-NonInteractive", "-Command", &script])
                .output()
                .unwrap();
            let text = String::from_utf8(output.stdout).unwrap();
            assert!(text.contains("FixtureSvc"));
            let result = service_rows(&text, "");
            if fail {
                assert!(!output.status.success());
                assert_eq!(
                    result.err().as_deref(),
                    Some("Incomplete Windows service listing")
                );
            } else {
                assert!(output.status.success());
                assert_eq!(result.unwrap().services[0].description, "File sync");
            }
        }
    }

    #[cfg(windows)]
    #[test]
    fn installed_app_artwork_recovers_rgba_and_orientation_from_a_local_icon() {
        use taskmanager_core::platform::inventory::apps::AppIcon;

        // A single 32-bit PNG entry in an ICO. Keep the source and destination
        // at the same size so that the mask and color checks avoid resampling.
        let side = AppIcon::SIDE as usize;
        let mut rgba = vec![0u8; AppIcon::LEN];
        for y in 0..side / 2 {
            for x in 0..side {
                let i = 4 * (y * side + x);
                let pixel = if x < side / 2 {
                    [255, 0, 0, 255]
                } else {
                    [0, 0, 255, 128]
                };
                rgba[i..i + 4].copy_from_slice(&pixel);
            }
        }
        let png =
            agg_gui::screenshot::encode_png_rgba(&rgba, AppIcon::SIDE, AppIcon::SIDE).unwrap();
        let mut ico = vec![0, 0, 1, 0, 1, 0, side as u8, side as u8, 0, 0, 1, 0, 32, 0];
        ico.extend_from_slice(&(png.len() as u32).to_le_bytes());
        ico.extend_from_slice(&22u32.to_le_bytes());
        ico.extend_from_slice(&png);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Studio, Éditeur.ico");
        std::fs::write(&path, ico).unwrap();
        let text = format!(
            "Studio\t3\tUser\t\tStudio\t1024\tStudio3\t\"{}\",0\t-",
            path.display()
        );
        let report = application_rows(&text, "fixture").unwrap();
        let pixels = report.apps[0].icon.as_ref().unwrap().pixels();
        let pixel = |x: usize, y: usize| {
            let i = 4 * (y * side + x);
            &pixels[i..i + 4]
        };
        assert_eq!(pixel(side / 4, side / 4), [255, 0, 0, 255]);
        let blue = pixel(3 * side / 4, side / 4);
        assert!(blue[2] >= 253 && blue[3].abs_diff(128) <= 1, "{blue:?}");
        assert_eq!(pixel(side / 2, 3 * side / 4)[3], 0);
    }

    #[test]
    fn applications_keep_optional_metadata_aligned() {
        let report = application_rows("Studio\t3\tShared\tC:\\Studio\tPublisher\t1025\tStudio-3\t\nOther\t\tUser\t\t\t18446744073709551615\tOther\t", "test").unwrap();
        assert_eq!(report.rows[0][2], "Shared");
        assert_eq!(report.apps[0].publisher, "Publisher");
        assert_eq!(report.apps[0].size, Some(1025 * 1024));
        assert_eq!(report.apps[1].size, None);
        assert!(report.apps[1].publisher.is_empty());
        assert!(report.apps.iter().all(|a| a.revision.is_none()));
        assert!(application_rows("broken\trow", "test").is_err());
    }
}
