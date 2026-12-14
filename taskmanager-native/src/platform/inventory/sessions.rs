//! Read-only login information from Windows Terminal Services on this PC.
use super::Report;
use std::ptr::null_mut;
use windows_sys::Win32::System::RemoteDesktop::*;

struct Allocation<T>(*mut T);
impl<T> Drop for Allocation<T> {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: owns a buffer from a successful WTS call.
            unsafe { WTSFreeMemory(self.0.cast()) }
        }
    }
}

fn username(id: u32) -> Option<String> {
    let mut ptr = null_mut();
    let mut bytes = 0;
    // SAFETY: null selects the local computer. Both output slots are writable.
    if unsafe { WTSQuerySessionInformationW(null_mut(), id, WTSUserName, &mut ptr, &mut bytes) }
        == 0
        || ptr.is_null()
    {
        return None;
    }
    let allocation = Allocation(ptr);
    // SAFETY: WTSUserName returns bytes of UTF-16, owned through this conversion.
    let units = unsafe { std::slice::from_raw_parts(allocation.0, bytes as usize / 2) };
    let user = String::from_utf16_lossy(units)
        .trim_end_matches('\0')
        .to_owned();
    (!user.is_empty()).then_some(user)
}

pub(super) fn read() -> Result<Report, String> {
    let mut ptr = null_mut();
    let mut count = 0;
    // SAFETY: local computer, API version 1, valid output pointers.
    if unsafe { WTSEnumerateSessionsW(null_mut(), 0, 1, &mut ptr, &mut count) } == 0 {
        return Err(std::io::Error::last_os_error().to_string());
    }
    let allocation = Allocation(ptr);
    let mut report = Report {
        note: "Login records visible to this account · WTS".into(),
        ..Default::default()
    };
    if count == 0 {
        return Ok(report);
    }
    if ptr.is_null() {
        return Err("Login records unavailable".into());
    }
    // SAFETY: WTS returns count structures, kept alive by allocation.
    for record in unsafe { std::slice::from_raw_parts(allocation.0, count as usize) } {
        let Some(user) = username(record.SessionId) else {
            continue;
        };
        let status = if record.State == WTSActive {
            "Active"
        } else if record.State == WTSDisconnected {
            "Disconnected"
        } else {
            "Signed in"
        };
        report.rows.push([
            user,
            status.into(),
            format!("ID {}", record.SessionId),
            "".into(),
        ]);
    }
    Ok(report)
}
