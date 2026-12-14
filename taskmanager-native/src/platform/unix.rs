//! Unix pieces macOS and Linux share: sending a termination signal, reading `errno` and
//! turning a raw uid into sysinfo's `Uid`.
//!
//! `macos.rs` and `linux.rs` verify a process's identity (its start stamp, PLAN §4.4) and
//! then call [`signal`] here; Linux prefers a pidfd when the kernel has one (see
//! `linux.rs`) and falls back to this.

use taskmanager_core::ActionError;

/// A raw uid as sysinfo's `Uid` (for `Users::get_user_by_id`).
pub fn sysinfo_uid(uid: u32) -> Option<sysinfo::Uid> {
    sysinfo::Uid::try_from(uid as usize).ok()
}

/// CPU time (user + system) this process has used so far.
pub fn process_cpu_time() -> Option<std::time::Duration> {
    let split = own_cpu_split()?;
    split.user.checked_add(split.kernel)
}

pub(super) fn own_cpu_split() -> Option<taskmanager_core::process::CpuSplit> {
    let mut usage = std::mem::MaybeUninit::<libc::rusage>::zeroed();
    // SAFETY: `usage` is a writable `rusage`; `getrusage` fills it on success.
    if unsafe { libc::getrusage(libc::RUSAGE_SELF, usage.as_mut_ptr()) } != 0 {
        return None;
    }
    // SAFETY: zero-initialised plain data, filled by the kernel.
    let usage = unsafe { usage.assume_init() };
    let duration = |t: libc::timeval| {
        let seconds = u64::try_from(t.tv_sec).ok()?;
        let micros = u32::try_from(t.tv_usec).ok()?;
        (micros < 1_000_000).then(|| std::time::Duration::new(seconds, micros * 1000))
    };
    Some(taskmanager_core::process::CpuSplit {
        user: duration(usage.ru_utime)?,
        kernel: duration(usage.ru_stime)?,
    })
}

/// The calling thread's `errno` after a failed libc call.
pub fn errno() -> i32 {
    std::io::Error::last_os_error().raw_os_error().unwrap_or(0)
}

/// The signal for a polite (`SIGTERM`) or forced (`SIGKILL`) end.
pub fn termination_signal(force: bool) -> libc::c_int {
    if force {
        libc::SIGKILL
    } else {
        libc::SIGTERM
    }
}

/// Map a `kill`-style errno to an action error.
pub fn signal_error(errno: i32) -> ActionError {
    match errno {
        libc::ESRCH => ActionError::NotFound,
        libc::EPERM | libc::EACCES => ActionError::PermissionDenied,
        other => ActionError::Failed(std::io::Error::from_raw_os_error(other).to_string()),
    }
}

/// Send `SIGTERM` (or `SIGKILL` when `force`) to exactly one process, `pid`. The caller
/// has already checked the process's identity.
pub fn signal(pid: u32, force: bool) -> Result<(), ActionError> {
    let pid = target_pid(pid)?;
    // SAFETY: `kill` takes plain integers and has no memory-safety preconditions;
    // `target_pid` guarantees `pid > 0`, so this addresses one process, never a process
    // group (0 or negative) or every process (-1).
    let result = unsafe { libc::kill(pid, termination_signal(force)) };
    if result == 0 {
        Ok(())
    } else {
        Err(signal_error(errno()))
    }
}

/// `pid` as a `pid_t` that names exactly one process. Pid 0 (the kernel / swapper) and
/// values that do not fit would make `kill` address a group or fail, so they are refused.
pub fn target_pid(pid: u32) -> Result<libc::pid_t, ActionError> {
    match libc::pid_t::try_from(pid) {
        Ok(pid) if pid > 0 => Ok(pid),
        _ => Err(ActionError::Failed(format!(
            "pid {pid} does not name a single process"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pid_zero_and_huge_pids_are_never_signalled() {
        assert!(matches!(target_pid(0), Err(ActionError::Failed(_))));
        assert!(matches!(target_pid(u32::MAX), Err(ActionError::Failed(_))));
        assert_eq!(target_pid(1), Ok(1));
        assert!(matches!(signal(0, false), Err(ActionError::Failed(_))));
    }

    #[test]
    fn errnos_map_to_action_errors() {
        assert_eq!(signal_error(libc::ESRCH), ActionError::NotFound);
        assert_eq!(signal_error(libc::EPERM), ActionError::PermissionDenied);
        assert!(matches!(signal_error(libc::EINVAL), ActionError::Failed(_)));
        assert_eq!(termination_signal(true), libc::SIGKILL);
        assert_eq!(termination_signal(false), libc::SIGTERM);
    }
}

/// Require all three intervals. The sysinfo fallback for a failed read
/// would make an unavailable measurement look like a completely idle host.
#[cfg(target_os = "macos")]
pub(super) fn load_average() -> Option<[f32; 3]> {
    let mut values = [0.0; 3];
    // SAFETY: getloadavg can write at most three doubles to this array.
    let count = unsafe { libc::getloadavg(values.as_mut_ptr(), 3) };
    let result = values.map(|v| v as f32);
    (count == 3 && result.iter().all(|v| v.is_finite() && *v >= 0.)).then_some(result)
}

#[cfg(target_os = "linux")]
pub(super) fn load_average() -> Option<[f32; 3]> {
    parse_load(&std::fs::read_to_string("/proc/loadavg").ok()?)
}

#[cfg(any(test, target_os = "linux"))]
fn parse_load(text: &str) -> Option<[f32; 3]> {
    let mut fields = text.split_whitespace();
    let mut next = || {
        fields
            .next()?
            .parse::<f32>()
            .ok()
            .filter(|v| v.is_finite() && *v >= 0.)
    };
    Some([next()?, next()?, next()?])
}

#[test]
fn linux_load_fields_never_shift_or_fill_a_missing_period() {
    assert_eq!(
        parse_load("0.00  3.20 1.75 2/230 456"),
        Some([0., 3.2, 1.75])
    );
    for text in ["", "1 2", "1 bad 3 4", "1 -2 3", "1 2 inf", "NaN 0 0"] {
        assert_eq!(parse_load(text), None);
    }
}
