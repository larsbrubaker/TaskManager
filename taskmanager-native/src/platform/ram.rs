//! Static RAM inventory. Called on the discovery worker, never for a sample.
//! Only the summarized fields survive this call.
use taskmanager_core::{platform::parse::memory, telemetry::MemoryInfo};

#[cfg(target_os = "macos")]
pub(super) fn discover() -> Option<MemoryInfo> {
    let output = std::process::Command::new("/usr/sbin/system_profiler")
        .args(["-json", "-timeout", "3", "SPMemoryDataType"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    memory::profiler(&output.stdout)
}

#[cfg(target_os = "linux")]
pub(super) fn discover() -> Option<MemoryInfo> {
    // Often restricted to root. No privilege escalation or external tools.
    let bytes = std::fs::read("/sys/firmware/dmi/tables/DMI").ok()?;
    memory::smbios(&bytes)
}

#[cfg(windows)]
pub(super) fn discover() -> Option<MemoryInfo> {
    use windows_sys::Win32::System::SystemInformation::{GetSystemFirmwareTable, RSMB};
    // SAFETY: null plus zero requests only the required buffer length.
    let size = unsafe { GetSystemFirmwareTable(RSMB, 0, std::ptr::null_mut(), 0) };
    if !(8..=16 * 1024 * 1024).contains(&size) {
        return None;
    }
    let mut bytes = vec![0; size as usize];
    // SAFETY: bytes owns size writable bytes and remains live throughout.
    let written = unsafe { GetSystemFirmwareTable(RSMB, 0, bytes.as_mut_ptr(), size) };
    if written != size {
        return None;
    }
    memory::raw_smbios(&bytes)
}
