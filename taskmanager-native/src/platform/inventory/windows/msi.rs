//! Windows Installer products only. No command line from the inventory is
//! ever executed. A matched product code is the only variable argument.
use super::Report;
use sha2::{Digest, Sha256};
use taskmanager_core::platform::inventory::apps::Removal;

fn valid_code(id: &str) -> bool {
    id.len() == 38
        && id.bytes().enumerate().all(|(i, c)| match i {
            0 => c == b'{',
            37 => c == b'}',
            9 | 14 | 19 | 24 => c == b'-',
            _ => c.is_ascii_hexdigit(),
        })
}

pub(super) fn match_products(
    report: &mut Report,
    registered: impl Fn(&str, &str, &str, &str) -> bool,
) {
    let mut counts = std::collections::HashMap::new();
    for (i, app) in report.apps.iter().enumerate() {
        counts
            .entry(app.identifier.to_ascii_uppercase())
            .or_insert((0, i, app.windows_installer))
            .0 += 1;
    }
    let mut mirrors = Vec::new();
    for i in 0..report.apps.len() {
        let id = report.apps[i].identifier.to_ascii_uppercase();
        let (count, first, first_eligible) = counts[&id];
        // The query emits Uninstall entries before personal InstallProperties.
        // Windows can mirror a per-user MSI in HKLM. Only discard that row
        // after Installer confirms exactly one context, owned by this user.
        let personal = report.rows[i][2] == "UserData";
        if personal {
            report.rows[i][2] = "User".into();
        }
        let row = &report.rows[i];
        let mirror = personal
            && count == 2
            && first != i
            && report.rows[first][2] == "Shared"
            && [0, 1, 3]
                .into_iter()
                .all(|n| report.rows[first][n] == row[n])
            && first_eligible
            && report.apps[first].publisher == report.apps[i].publisher;
        let app = &mut report.apps[i];
        app.windows_installer = app.windows_installer
            && valid_code(&id)
            && (count == 1 || mirror)
            && row[0] != "—"
            && row[1] != "—"
            && registered(&id, &row[0], &row[1], &row[2]);
        if app.windows_installer && mirror {
            mirrors.push(first);
        }
        if app.windows_installer {
            let mut digest = Sha256::new();
            for field in [&id, &row[0], &row[1], &row[2], &row[3], &app.publisher] {
                digest.update(field.as_bytes());
                digest.update([0]);
            }
            app.revision = Some(digest.finalize().into());
        } else {
            app.revision = None;
        }
    }
    mirrors.sort_unstable();
    for i in mirrors.into_iter().rev() {
        report.rows.remove(i);
        report.apps.remove(i);
    }
}

fn remove(
    choice: Removal,
    mut list: impl FnMut() -> Result<Report, String>,
    run: impl FnOnce(&str) -> Result<i32, String>,
) -> Result<Report, String> {
    let stale = "Application changed. Refresh and review again.";
    if !choice.related.is_empty() {
        return Err(stale.into());
    }
    // InstallLocation is optional and often shared. Select by the verified
    // registration revision and the entire row, never the displayed path.
    let report = list()?;
    let mut matches = report.rows.iter().zip(&report.apps).filter(|(row, app)| {
        **row == choice.row && app.windows_installer && app.revision == Some(choice.revision)
    });
    let (_, app) = matches.next().ok_or(stale)?;
    if matches.next().is_some() || !valid_code(&app.identifier) {
        return Err(stale.into());
    }
    let id = app.identifier.to_ascii_uppercase();
    let reboot = match run(&id)? {
        0 => false,
        3010 | 1641 => true,
        1602 => return Err("Uninstall cancelled".into()),
        code => return Err(format!("Windows Installer · {code}")),
    };
    let mut after =
        list().map_err(|_| "Windows Installer finished. Refresh the application list.")?;
    after.note = if reboot {
        "Restart required to finish removal"
    } else if after
        .apps
        .iter()
        .any(|a| a.identifier.eq_ignore_ascii_case(&id))
    {
        "Windows Installer finished. Application still registered."
    } else {
        "Uninstalled"
    }
    .into();
    Ok(after)
}

#[cfg(windows)]
pub(super) fn registered(id: &str, name: &str, version: &str, scope: &str) -> bool {
    use windows_sys::Win32::{
        Foundation::{ERROR_NO_MORE_ITEMS, ERROR_SUCCESS},
        System::ApplicationInstallationAndServicing::{
            MsiEnumProductsExW, MsiGetProductInfoExW, INSTALLPROPERTY_INSTALLEDPRODUCTNAME,
            INSTALLPROPERTY_VERSIONSTRING, MSIINSTALLCONTEXT_MACHINE,
            MSIINSTALLCONTEXT_USERMANAGED, MSIINSTALLCONTEXT_USERUNMANAGED,
        },
    };
    let code: Vec<_> = id.encode_utf16().chain([0]).collect();
    // /x accepts a product code without a scope. Reject any ambiguous
    // registration even if one copy is absent from the Uninstall keys.
    let contexts =
        MSIINSTALLCONTEXT_MACHINE | MSIINSTALLCONTEXT_USERMANAGED | MSIINSTALLCONTEXT_USERUNMANAGED;
    let instance = |index| {
        let mut context = 0;
        // SAFETY: code is NUL-terminated. A null SID restricts user
        // installations to the current account. Only context is requested.
        let result = unsafe {
            MsiEnumProductsExW(
                code.as_ptr(),
                std::ptr::null(),
                contexts as u32,
                index,
                std::ptr::null_mut(),
                &mut context,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        (result, context)
    };
    let (ERROR_SUCCESS, context) = instance(0) else {
        return false;
    };
    if !matches!(
        (scope, context),
        (
            "User",
            MSIINSTALLCONTEXT_USERMANAGED | MSIINSTALLCONTEXT_USERUNMANAGED
        ) | ("Shared", MSIINSTALLCONTEXT_MACHINE)
    ) || instance(1).0 != ERROR_NO_MORE_ITEMS
    {
        return false;
    }
    let property = |field| {
        let mut text = [0u16; 1024];
        let mut len = text.len() as u32;
        // SAFETY: code and both SDK field names are NUL-terminated, len
        // gives the UTF-16 buffer capacity. Reject errors and short buffers.
        if unsafe {
            MsiGetProductInfoExW(
                code.as_ptr(),
                std::ptr::null(),
                context,
                field,
                text.as_mut_ptr(),
                &mut len,
            )
        } != 0
        {
            return None;
        }
        String::from_utf16(text.get(..len as usize)?).ok()
    };
    property(INSTALLPROPERTY_INSTALLEDPRODUCTNAME).as_deref() == Some(name)
        && property(INSTALLPROPERTY_VERSIONSTRING).as_deref() == Some(version)
}

#[cfg(windows)]
pub(crate) fn uninstall(choice: Removal) -> Result<Report, String> {
    use std::{ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf, process::Command};
    use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;
    remove(
        choice,
        || super::local(super::Request::Applications),
        |code| {
            let mut path = [0u16; 1024];
            // SAFETY: the output buffer has the supplied capacity in UTF-16 units.
            let len = unsafe { GetSystemDirectoryW(path.as_mut_ptr(), path.len() as u32) } as usize;
            if len == 0 || len >= path.len() {
                return Err("System folder unavailable".into());
            }
            let system = PathBuf::from(OsString::from_wide(&path[..len]));
            Command::new(system.join("msiexec.exe"))
                .current_dir(&system)
                .args(["/x", code, "/norestart"])
                .status()
                .map_err(|e| e.to_string())?
                .code()
                .ok_or_else(|| "Windows Installer interrupted".into())
        },
    )
}

#[cfg(test)]
mod review;

#[cfg(test)]
mod tests {
    use super::*;
    const CODE: &str = "{A1234567-0000-1234-ABCD-1234567890AB}";
    fn listing(code: &str, extra: &str) -> Report {
        let text = format!("Studio\t3\tUser\t\tExample\t123\t{code}\t\tMSI\n{extra}");
        let mut report = super::super::application_rows(&text, "test").unwrap();
        match_products(&mut report, |id, name, version, scope| {
            scope == "User" && id == CODE && name == "Studio" && version == "3"
        });
        report
    }
    fn choice() -> Removal {
        let r = listing(CODE, "");
        Removal {
            row: r.rows[0].clone(),
            revision: r.apps[0].revision.unwrap(),
            related: vec![],
        }
    }

    #[test]
    fn incomplete_registrations_cannot_establish_product_uniqueness() {
        let raw = format!("Studio\t3\tUser\t\tExample\t123\t{CODE}\t\tMSI\r\n");
        let partial = super::super::application_listing(&raw, "test");
        assert!(partial.is_err(), "a late duplicate could still be missing");
        let full = format!("\u{feff}{raw}TM-END\r\n");
        let report = super::super::application_listing(&full, "test").unwrap();
        assert_eq!(report.rows[0][0], "Studio");
        assert_eq!(report.apps[0].identifier, CODE);
        assert!(super::super::application_listing(&format!("{full}{raw}"), "test").is_err());
    }

    #[test]
    fn installer_mirror_requires_one_personal_context_and_matching_eligible_metadata() {
        let pair = format!("Studio\t3\tShared\t\tExample\t123\t{CODE}\t\tMSI\nStudio\t3\tUserData\t\tExample\t123\t{CODE}\t\tMSI");
        let check = |rows: &str, unique: bool| {
            let mut report = super::super::application_rows(rows, "test").unwrap();
            match_products(&mut report, |id, name, version, scope| {
                unique && scope == "User" && id == CODE && name == "Studio" && version == "3"
            });
            report
        };
        let report = check(&pair, true);
        assert_eq!(report.apps.len(), 1);
        assert_eq!(report.rows[0][2], "User");
        assert_eq!(report.apps[0].revision, Some(choice().revision));
        for (rows, unique) in [
            (pair.clone(), false),
            (pair.replace("UserData", "User"), true),
            (pair.replacen("MSI", "-", 1), true),
            (pair.replacen("Example", "Other", 1), true),
            (pair.replacen("Studio", "Other", 1), true),
            (format!("{pair}\n{}", pair.lines().next().unwrap()), true),
        ] {
            let report = check(&rows, unique);
            assert_eq!(report.rows.len(), rows.lines().count());
            assert!(report.rows.iter().all(|r| r[2] != "UserData"));
            assert!(report
                .apps
                .iter()
                .all(|a| a.revision.is_none() && !a.windows_installer));
        }
    }

    #[test]
    fn only_unique_matched_products_can_be_reviewed() {
        let duplicate = format!("Other\t4\tShared\t\tTest\t9\t{}\t\t—", CODE.to_lowercase());
        assert!(listing(CODE, &duplicate)
            .apps
            .iter()
            .all(|a| a.revision.is_none()));
        for bad in [
            "",
            "installer.exe",
            &format!("{CODE} /quiet"),
            "{11111111-2222-3333-4444-555555555555}",
        ] {
            assert!(listing(bad, "").apps[0].revision.is_none());
        }
        let mut stale = choice();
        stale.row[1] = "1".into();
        assert!(remove(
            stale,
            || Ok(listing(CODE, "")),
            |_| panic!("unexpected launch")
        )
        .is_err());
    }
    #[test]
    fn unverified_metadata_and_unrelated_files_cannot_trigger_a_launch() {
        let mut report = listing(CODE, "");
        match_products(&mut report, |_, _, _, _| false);
        assert!(report.apps[0].revision.is_none());
        assert!(remove(
            choice(),
            || Ok(report.clone()),
            |_| panic!("unverified launch")
        )
        .is_err());

        let mut item = choice();
        item.related
            .push(taskmanager_core::platform::inventory::apps::Related {
                kind: "Cache".into(),
                path: "unused".into(),
                revision: [0; 32],
            });
        assert!(remove(
            item,
            || Ok(listing(CODE, "")),
            |_| panic!("unexpected file")
        )
        .is_err());

        let mut unmarked = super::super::application_rows(
            &format!("App\t1\tUser\t\tEditor\t1\t{CODE}\t\t-"),
            "test",
        )
        .unwrap();
        match_products(&mut unmarked, |_, _, _, _| panic!("ineligible product"));
        assert!(unmarked.apps[0].revision.is_none());
    }
    #[test]
    fn interactive_removal_checks_exit_status_and_refreshes() {
        for (code, expected) in [
            (0, "Uninstalled"),
            (3010, "Restart required to finish removal"),
            (1602, "Uninstall cancelled"),
            (1603, "Windows Installer · 1603"),
        ] {
            let mut reads = 0;
            let result = remove(
                choice(),
                || {
                    reads += 1;
                    Ok(if reads == 1 {
                        listing(CODE, "")
                    } else {
                        Report::default()
                    })
                },
                |id| {
                    assert_eq!(id, CODE);
                    Ok(code)
                },
            );
            assert_eq!(result.map(|r| r.note).unwrap_or_else(|e| e), expected);
            assert_eq!(reads, if matches!(code, 0 | 3010) { 2 } else { 1 });
        }
        let same = remove(choice(), || Ok(listing(CODE, "")), |_| Ok(0)).unwrap();
        assert!(same.note.contains("still registered"));
    }
}
