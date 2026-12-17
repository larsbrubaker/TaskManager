//! Sample counters together with the BSD identity. A proc_pidinfo denial or
//! a PID reused since the listing must never turn into measured zeroes.
use super::{c_int, size_of, MaybeUninit, Reading};
use taskmanager_core::process::{FaultDetail, FaultKind, ProcessRow};

fn architecture(pid: c_int) -> Option<&'static str> {
    // <sys/proc_info.h> defines proc_archinfo as cpu_type_t, cpu_subtype_t.
    const PROC_PIDARCHINFO: c_int = 19;
    let mut arch = [0_i32; 2];
    let size = size_of::<[i32; 2]>() as c_int;
    // SAFETY: two aligned 32-bit integers match the SDK layout. The kernel
    // receives the exact buffer length and the result must fill both fields.
    let n = unsafe { libc::proc_pidinfo(pid, PROC_PIDARCHINFO, 0, arch.as_mut_ptr().cast(), size) };
    if n != size {
        return None;
    }
    // mach/machine.h CPU_TYPE_* including the CPU_ARCH_ABI64 bit.
    match arch[0] {
        0x0100_000c => Some("aarch64"),
        0x0100_0007 => Some("x86_64"),
        12 => Some("arm"),
        7 => Some("x86"),
        _ => None,
    }
}

fn usage(pid: c_int) -> Option<libc::rusage_info_v4> {
    let mut info = MaybeUninit::<libc::rusage_info_v4>::zeroed();
    // SAFETY: libproc writes the flavor-specific struct directly into this
    // buffer. The allocation matches V4 and all its fields are integers.
    unsafe {
        if libc::proc_pid_rusage(pid, libc::RUSAGE_INFO_V4, info.as_mut_ptr().cast()) != 0 {
            return None;
        }
        Some(info.assume_init())
    }
}

#[allow(deprecated)] // libc's Mach APIs mirror the SDK.
fn timebase() -> Option<(u64, u64)> {
    static SCALE: std::sync::OnceLock<Option<(u64, u64)>> = std::sync::OnceLock::new();
    *SCALE.get_or_init(|| {
        let mut info = libc::mach_timebase_info_data_t { numer: 0, denom: 0 };
        // SAFETY: the timebase output is an initialized writable SDK structure.
        (unsafe { libc::mach_timebase_info(&mut info) } == libc::KERN_SUCCESS)
            .then_some((u64::from(info.numer), u64::from(info.denom)))
    })
}

/// Return disk byte totals for the shared rate trackers. Read the identity
/// last so it also covers the preceding architecture and resource queries.
pub(crate) fn sample_task(row: &mut ProcessRow) -> Option<(u64, u64)> {
    let pid = c_int::try_from(row.key.pid.0).ok()?;
    let usage = usage(pid);
    let arch = architecture(pid);
    let mut info = MaybeUninit::<libc::proc_taskallinfo>::zeroed();
    let size = size_of::<libc::proc_taskallinfo>() as c_int;
    // SAFETY: the buffer is aligned and sized for this flavor. Only consume
    // the plain integer fields after libproc reports a complete result.
    let info = unsafe {
        if libc::proc_pidinfo(
            pid,
            libc::PROC_PIDTASKALLINFO,
            0,
            info.as_mut_ptr().cast(),
            size,
        ) != size
        {
            return None;
        }
        info.assume_init()
    };
    let stamp = info
        .pbsd
        .pbi_start_tvsec
        .checked_mul(1_000_000)?
        .checked_add(info.pbsd.pbi_start_tvusec)?;
    if info.pbsd.pbi_pid != row.key.pid.0 || stamp != row.key.start_time {
        return None;
    }
    let task = info.ptinfo;
    row.cpu_split = timebase().and_then(|(numer, denom)| {
        super::super::os_api::cpu_split(task.pti_total_user, task.pti_total_system, numer, denom)
    });
    row.arch = arch.map(str::to_owned).into();
    row.threads = u32::try_from(task.pti_threadnum).ok().into();
    row.priority = Reading::Value(task.pti_priority);
    // The SDK reports a signed 32-bit counter. Reject negative values
    // after overflow instead of manufacturing a large positive delta.
    row.unix_calls = u32::try_from(task.pti_syscalls_unix).ok().into();
    row.mach_calls = u32::try_from(task.pti_syscalls_mach).ok().into();
    row.messages_sent = u32::try_from(task.pti_messages_sent).ok().into();
    row.messages_received = u32::try_from(task.pti_messages_received).ok().into();
    row.context_switches = u64::try_from(task.pti_csw).ok().into();
    row.page_ins = u64::try_from(task.pti_pageins).ok().into();
    row.page_faults = u64::try_from(task.pti_faults).ok().into();
    row.fault_detail = u64::try_from(task.pti_cow_faults)
        .ok()
        .map(|n| FaultDetail::new(FaultKind::CopyOnWrite, n));
    // Keep resident bytes if the more precise footprint is unavailable.
    row.memory = Reading::Value(task.pti_resident_size);
    let usage = usage?;
    // Pair the peak with its matching current footprint. sysinfo supplies
    // resident bytes, which can be larger due to shared mappings.
    row.interrupt_wakeups = Reading::Value(usage.ri_interrupt_wkups);
    row.idle_wakeups = Reading::Value(usage.ri_pkg_idle_wkups);
    set_footprint(
        row,
        usage.ri_phys_footprint,
        usage.ri_lifetime_max_phys_footprint,
    );
    Some((usage.ri_diskio_bytesread, usage.ri_diskio_byteswritten))
}

#[test]
fn mac_process_counters_reject_stale_keys() {
    let pid = std::process::id();
    let wrong = super::read_identity(pid).expect("own process").stamp + 1;
    let mut row = ProcessRow::new(taskmanager_core::ProcessKey::new(pid, wrong), "test");
    let original = row.clone();
    assert_eq!(sample_task(&mut row), None);
    assert_eq!(row, original);
}

fn set_footprint(row: &mut ProcessRow, current: u64, peak: u64) {
    row.memory = Reading::Value(current);
    // During allocation the reported high-water mark can lag the current
    // measurement. Both are observed footprints of this same task.
    row.peak_memory = Reading::Value(peak.max(current));
}

#[test]
fn mac_footprint_includes_a_new_high_even_when_the_peak_lags() {
    let mut row = ProcessRow::new(taskmanager_core::ProcessKey::new(1, 42), "test");
    for (current, peak, expected) in [(8192, 4096, 8192), (4096, 8192, 8192), (0, 0, 0)] {
        set_footprint(&mut row, current, peak);
        assert_eq!(row.memory, Reading::Value(current));
        assert_eq!(row.peak_memory, Reading::Value(expected));
    }
}
