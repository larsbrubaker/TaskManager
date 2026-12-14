//! The vocabulary the per-OS modules (`macos.rs`, `windows.rs`, `linux.rs`) share with the
//! sysinfo-based parts of the native platform.
//!
//! Each OS module provides the same items (checked by the compiler on that OS):
//!
//! - `ZERO_USAGE_MEANS_DENIED: bool` — whether sysinfo's all-zero memory and CPU time for
//!   a process means "not allowed to read" rather than a measured zero;
//! - `LIVE_CPU_FREQUENCY: bool` — whether sysinfo's CPU clock is the current speed (when
//!   it is only nominal, `CpuSample::frequency_mhz` is `Unavailable`);
//! - `CACHE_IDENTITY: bool` — whether `processes::IdentityCache` may reuse identity reads
//!   across ticks;
//! - `read_identity(pid) -> Result<Identity, StampError>` — the fine-grained start stamp
//!   (PLAN §4.4) and, where the same read gives it, the thread count;
//! - `end_verified(key, force)` — re-read the stamp, refuse on mismatch, then end the
//!   process;
//! - `sample_task(row)` (macOS, Windows) — identity-checked task details and I/O totals;
//! - `disk_io_readable(pid)` (Linux) — whether sysinfo's disk counters for a process are a
//!   measurement rather than a zero it reports for an unreadable counter;
//! - `process_cpu_time()` — our own CPU time so far (for `TASKMANAGER_STATS`);
//! - `is_system_mount(path)` — whether a volume is the one the OS boots from;
//! - `sysinfo_uid(u32) -> Option<sysinfo::Uid>` — a raw uid from an identity read as
//!   sysinfo's `Uid` (Unix; `None` on Windows);
//! - `KernelCpu` (`new`, `sample`), `MemoryExtras` (`new`, `fill`), `Threads` (`new`,
//!   `sample`), `AppClassifier` (`new`, `begin_tick`, `is_application`);
//! - `machine_extras(&mut MachineInfo)` — core classes, caches, interface names and kinds.

use std::collections::HashMap;

use taskmanager_core::{ActionError, Reading};

/// Why a process's start stamp could not be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StampError {
    /// The process does not exist (any more).
    NotFound,
    /// It exists but we may not inspect it.
    Denied,
    /// Another failure, described.
    Failed(String),
}

impl StampError {
    /// The action error an identity check that failed this way implies.
    pub fn into_action_error(self) -> ActionError {
        match self {
            StampError::NotFound => ActionError::NotFound,
            StampError::Denied => ActionError::PermissionDenied,
            StampError::Failed(why) => ActionError::Failed(why),
        }
    }
}

/// What one identity read tells us about a process.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Identity {
    /// The OS creation stamp at its native resolution (`ProcessKey::start_time`).
    pub stamp: u64,
    /// Thread count, when the same read provides it (Linux `/proc/<pid>/stat`).
    pub threads: Option<u32>,
    /// The owner's real uid, when the same read provides it (macOS), for processes
    /// sysinfo could not attribute.
    pub uid: Option<u32>,
}

/// Kernel share of CPU time since the previous sample, 0–100.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct KernelSplit {
    /// Across all logical CPUs (`None`: no time passed).
    pub total: Option<f32>,
    /// Per logical CPU in sysinfo's order; empty when the OS has no per-CPU split.
    pub per_cpu: Vec<Option<f32>>,
}

/// Information returned together by a Windows Toolhelp snapshot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThreadDetails {
    pub count: u32,
    pub priority: i32,
}

/// Thread counts this tick.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ThreadInfo {
    /// Threads across the whole system.
    pub total: Reading<u64>,
    /// Threads per pid, when the OS lists them all at once (Windows).
    pub per_pid: Option<HashMap<u32, ThreadDetails>>,
}

/// Convert the provider's rational nanoseconds per tick without rounding
/// long-running tasks through floating point or overflowing intermediate sums.
pub(super) fn cpu_split(
    user: u64,
    kernel: u64,
    numer: u64,
    denom: u64,
) -> Option<taskmanager_core::process::CpuSplit> {
    if numer == 0 {
        return None;
    }
    let duration = |ticks: u64| {
        let ns = (u128::from(ticks) * u128::from(numer)).checked_div(u128::from(denom))?;
        Some(std::time::Duration::new(
            u64::try_from(ns / 1_000_000_000).ok()?,
            (ns % 1_000_000_000) as u32,
        ))
    };
    Some(taskmanager_core::process::CpuSplit {
        user: duration(user)?,
        kernel: duration(kernel)?,
    })
}

#[test]
fn converts_mach_linux_and_filetime_ticks() {
    use std::time::Duration;
    let mach = cpu_split(24_000_000, 12_000_000, 125, 3).unwrap();
    let linux = cpu_split(100, 50, 1_000_000_000, 100).unwrap();
    let win = cpu_split(10_000_000, 5_000_000, 100, 1).unwrap();
    assert_eq!(mach, linux);
    assert_eq!(win, linux);
    assert_eq!(mach.user, Duration::from_secs(1));
    assert_eq!(mach.kernel, Duration::from_millis(500));
    assert_eq!(cpu_split(1, 1, 1, 0), None);
    assert_eq!(cpu_split(0, 0, 1, 1).unwrap().kernel_pct(), None);
    assert_eq!(
        cpu_split(u64::MAX, 1, 100, 1).unwrap().user.as_nanos(),
        u128::from(u64::MAX) * 100
    );
}
