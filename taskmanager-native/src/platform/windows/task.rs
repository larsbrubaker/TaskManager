//! Query one process object for all counters. Failed queries leave their
//! own values unavailable and do not erase successful readings.
use super::{OwnedHandle, PROCESS_QUERY_LIMITED_INFORMATION};
use taskmanager_core::{process::ProcessRow, Reading};
use windows_sys::Win32::System::{
    ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX},
    SystemInformation::{
        IMAGE_FILE_MACHINE_AMD64, IMAGE_FILE_MACHINE_ARM64, IMAGE_FILE_MACHINE_ARMNT,
        IMAGE_FILE_MACHINE_I386, IMAGE_FILE_MACHINE_UNKNOWN,
    },
    Threading::{GetProcessIoCounters, IsWow64Process2, IO_COUNTERS},
};

fn architecture(handle: &OwnedHandle) -> Option<&'static str> {
    let mut process = IMAGE_FILE_MACHINE_UNKNOWN;
    let mut native = IMAGE_FILE_MACHINE_UNKNOWN;
    // SAFETY: handle has limited query rights and both machine identifiers
    // are distinct writable outputs. Native processes have no guest type.
    if unsafe { IsWow64Process2(handle.0, &mut process, &mut native) } == 0 {
        return None;
    }
    let machine = if process == IMAGE_FILE_MACHINE_UNKNOWN {
        native
    } else {
        process
    };
    match machine {
        IMAGE_FILE_MACHINE_AMD64 => Some("x86_64"),
        IMAGE_FILE_MACHINE_ARM64 => Some("aarch64"),
        IMAGE_FILE_MACHINE_I386 => Some("x86"),
        IMAGE_FILE_MACHINE_ARMNT => Some("arm"),
        _ => None,
    }
}

pub(crate) fn sample_task(row: &mut ProcessRow) -> Option<(u64, u64)> {
    let handle = OwnedHandle::open(row.key.pid.0, PROCESS_QUERY_LIMITED_INFORMATION).ok()?;
    let [stamp, user, kernel] = handle.process_times().ok()?;
    if stamp != row.key.start_time {
        return None;
    }
    row.cpu_split = super::super::os_api::cpu_split(user, kernel, 100, 1);
    row.arch = architecture(&handle).map(str::to_owned).into();
    let size = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
    let mut info = PROCESS_MEMORY_COUNTERS_EX {
        cb: size,
        ..Default::default()
    };
    // SAFETY: the extended buffer shares the base layout and the exact
    // extended byte count selects the variant with private commit.
    if unsafe { K32GetProcessMemoryInfo(handle.0, std::ptr::addr_of_mut!(info).cast(), size) } != 0
    {
        row.memory = Reading::Value(info.WorkingSetSize as u64);
        row.peak_memory = Reading::Value(info.PeakWorkingSetSize as u64);
        row.private_memory = Reading::Value(info.PrivateUsage as u64);
        row.page_faults = Reading::Value(u64::from(info.PageFaultCount));
    }
    let mut io = IO_COUNTERS::default();
    // SAFETY: the handle remains open and io is a writable IO_COUNTERS.
    if unsafe { GetProcessIoCounters(handle.0, &mut io) } == 0 {
        return None;
    }
    row.io_operations = Some([io.ReadOperationCount, io.WriteOperationCount]);
    Some((io.ReadTransferCount, io.WriteTransferCount))
}
