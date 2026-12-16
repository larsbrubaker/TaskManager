//! Linux process counters. Pin a single proc directory while reading stat,
//! status and io so a recycled PID cannot supply another task’s counters.
use super::os_api::{Identity, StampError};
use std::{
    ffi::CStr,
    fs::File,
    io::{self, Read},
    os::fd::{AsRawFd, FromRawFd},
};
use taskmanager_core::{
    platform::parse::proc_stat::{
        parse_proc_pid_stat, process_io, status_memory, ProcessIo, StatusMemory,
    },
    process::ProcessRow,
};

#[derive(Default)]
pub(super) struct Counters {
    ticks: Option<(u64, u64)>,
    priority: Option<i32>,
    faults: Option<u64>,
    major: Option<u64>,
    memory: StatusMemory,
    io: ProcessIo,
}

impl Counters {
    pub(super) fn apply(self, row: &mut ProcessRow) {
        static HZ: std::sync::OnceLock<Option<u64>> = std::sync::OnceLock::new();
        row.cpu_split = self.ticks.and_then(|(user, kernel)| {
            let hz = (*HZ.get_or_init(|| {
                // SAFETY: sysconf reads this system-wide constant without pointers.
                u64::try_from(unsafe { libc::sysconf(libc::_SC_CLK_TCK) }).ok()
            }))?;
            super::os_api::cpu_split(user, kernel, 1_000_000_000, hz)
        });
        row.priority = self.priority.into();
        row.page_faults = self.faults.into();
        use taskmanager_core::process::{FaultDetail, FaultKind};
        row.fault_detail = self.major.map(|n| FaultDetail::new(FaultKind::Major, n));
        row.peak_memory = self.memory.peak.into();
        row.memory_detail = self.memory.detail;
        row.disk_total_read = self.io.read_bytes.into();
        row.disk_total_written = self.io.write_bytes.into();
        row.io_syscalls = self.io.syscalls;
    }
}

fn read(dir: &File, name: &CStr) -> io::Result<Vec<u8>> {
    // SAFETY: the directory stays open, name is NUL-terminated, and no
    // creation mode is required. Transfer ownership of a successful fd once.
    let fd = unsafe {
        libc::openat(
            dir.as_raw_fd(),
            name.as_ptr(),
            libc::O_RDONLY | libc::O_CLOEXEC | libc::O_NOFOLLOW,
        )
    };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: openat returned a fresh, nonnegative descriptor above.
    let mut file = unsafe { File::from_raw_fd(fd) };
    let mut data = Vec::with_capacity(2048);
    file.read_to_end(&mut data)?;
    Ok(data)
}

pub(super) fn error(e: io::Error) -> StampError {
    match e.kind() {
        io::ErrorKind::NotFound => StampError::NotFound,
        io::ErrorKind::PermissionDenied => StampError::Denied,
        _ if e.raw_os_error() == Some(libc::ESRCH) => StampError::NotFound,
        _ => StampError::Failed(e.to_string()),
    }
}

pub(super) fn sample(
    dir: &File,
    pid: u32,
    counters: Option<&mut Counters>,
) -> Result<Identity, StampError> {
    let bytes = read(dir, c"stat").map_err(error)?;
    // comm is arbitrary bytes. Replacement characters do not affect the
    // ASCII delimiters or the numeric fields after the final ')'.
    let stat = parse_proc_pid_stat(&String::from_utf8_lossy(&bytes))
        .filter(|s| s.pid == pid)
        .ok_or_else(|| StampError::Failed(format!("invalid /proc/{pid}/stat")))?;
    if let Some(out) = counters {
        out.ticks = stat.cpu_ticks;
        out.priority = stat.priority;
        out.faults = stat.page_faults;
        out.major = stat.major_faults;
        out.io = read(dir, c"io")
            .ok()
            .and_then(|data| std::str::from_utf8(&data).ok().map(process_io))
            .unwrap_or_default();
        out.memory = read(dir, c"status")
            .ok()
            .map(|data| status_memory(&String::from_utf8_lossy(&data)))
            .unwrap_or_default();
    }
    Ok(Identity {
        stamp: stat.start_ticks,
        threads: Some(stat.num_threads),
        uid: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use taskmanager_core::{ProcessKey, Reading};

    #[test]
    fn proc_directory_stays_with_original_task_and_status_is_optional() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("17");
        fs::create_dir(&path).unwrap();
        fs::write(
            path.join("stat"),
            b"17 (a\xff)b) S 1 2 3 0 -1 0 50 90 2 30 1 2 3 4 -10 0 8 0 444",
        )
        .unwrap();
        let dir = File::open(&path).unwrap();
        let mut counters = Counters::default();
        let id = sample(&dir, 17, Some(&mut counters)).unwrap();
        assert_eq!(id.stamp, 444);
        assert_eq!(id.threads, Some(8));
        assert_eq!(counters.io, ProcessIo::default());
        assert_eq!(counters.memory.peak, None);
        assert_eq!(counters.memory.detail, None);
        assert!(sample(&dir, 18, None).is_err());
        fs::write(
            path.join("status"),
            "VmHWM: 64 kB\nRssAnon: 12 kB\nVmSwap: 8 kB",
        )
        .unwrap();
        fs::write(
            path.join("io"),
            "syscr: 42\nsyscw: 0\nread_bytes: 4096\nwrite_bytes: 1024\n",
        )
        .unwrap();
        fs::rename(&path, root.path().join("old")).unwrap();
        fs::create_dir(&path).unwrap();
        fs::write(
            path.join("io"),
            "syscr: 9\nsyscw: 9\nread_bytes: 99\nwrite_bytes: 99\n",
        )
        .unwrap();
        fs::write(path.join("status"), "VmHWM: 999 kB").unwrap();
        sample(&dir, 17, Some(&mut counters)).unwrap();
        let mut row = ProcessRow::new(ProcessKey::new(17, 444), "test");
        counters.apply(&mut row);
        assert_eq!(row.io_syscalls, Some([42, 0]));
        assert_eq!(row.disk_total_read, Reading::Value(4096));
        assert_eq!(row.disk_total_written, Reading::Value(1024));
        let times = row.cpu_split.unwrap();
        assert!(times.user > std::time::Duration::ZERO);
        assert!(times.kernel >= times.user * 2);
        assert_eq!(row.priority, Reading::Value(-10));
        assert_eq!(row.page_faults, Reading::Value(52));
        let detail = row.fault_detail.unwrap();
        assert_eq!(detail.kind, taskmanager_core::process::FaultKind::Major);
        assert_eq!(detail.total, 2);
        assert_eq!(row.memory_detail.unwrap().anonymous, Some(12288));
        assert_eq!(row.memory_detail.unwrap().swap, Some(8192));
        assert_eq!(row.peak_memory, Reading::Value(65536));
        assert_eq!(
            sample(&File::open(path).unwrap(), 17, None),
            Err(StampError::NotFound)
        );
    }
}
