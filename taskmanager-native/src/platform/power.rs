//! Host power sources. Never substitute battery charge for whole-system watts.
use taskmanager_core::telemetry::PowerSample;
#[cfg(target_os = "macos")]
mod apple;
#[cfg(target_os = "macos")]
pub use apple::sample;
#[cfg(any(target_os = "linux", test))]
mod linux;
#[cfg(target_os = "linux")]
pub fn sample() -> PowerSample {
    linux::read(std::path::Path::new("/sys/class/power_supply"))
}

#[cfg(windows)]
pub fn sample() -> PowerSample {
    use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: The pointer is writable for one complete SYSTEM_POWER_STATUS.
    if unsafe { GetSystemPowerStatus(&mut status) } == 0 {
        return PowerSample::default();
    }
    let mut power = taskmanager_core::platform::parse::power::windows_power(
        status.ACLineStatus,
        status.BatteryFlag,
        status.BatteryLifePercent,
    );
    power.low_power_mode = match status.SystemStatusFlag {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    };
    power
}
