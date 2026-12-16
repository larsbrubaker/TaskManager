//! Parser for Linux `/proc/<pid>/stat` (proc(5)), the source of a process's fine-grained
//! creation stamp on Linux (PLAN §4.4).
//!
//! The native Linux platform (`taskmanager-native/src/platform/linux.rs`) reads the file and
//! hands the text here; the parser is pure so it is tested on every OS. Field 22,
//! `starttime`, is the process's start in clock ticks since boot: monotonic within a boot
//! and finer than sysinfo's whole seconds, so it becomes `ProcessKey::start_time`.
//!
//! The awkward part is field 2, `comm`: the executable name in parentheses, which may
//! itself contain spaces and parentheses (`(my (odd) prog)`). The kernel never escapes it,
//! so the only reliable split is at the *last* `)` in the line.
//!
//! Field 20, `num_threads`, comes along for free (the platform reads this file anyway), so
//! the platform need not walk `/proc/<pid>/task/` to count threads.

/// The fields of `/proc/<pid>/stat` TaskManager uses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProcPidStat {
    /// Field 1.
    pub pid: u32,
    /// Field 2, without the surrounding parentheses (at most 15 bytes of the name).
    pub comm: String,
    /// Field 3: `R`, `S`, `D`, `Z`, `T`, `t`, `X`, `I`, …
    pub state: char,
    /// Field 4.
    pub ppid: u32,
    /// Fields 10 + 12, excluding child processes.
    pub page_faults: Option<u64>,
    /// Field 12 alone, excluding faults charged to children.
    pub major_faults: Option<u64>,
    /// Fields 14 and 15, in clock ticks. Do not include child times.
    pub cpu_ticks: Option<(u64, u64)>,
    /// Field 18, the signed scheduler priority (distinct from nice).
    pub priority: Option<i32>,
    /// Field 20.
    pub num_threads: u32,
    /// Field 22: start time in clock ticks after boot.
    pub start_ticks: u64,
}

/// Parse one `/proc/<pid>/stat` line. `None` if it is malformed or truncated.
pub fn parse_proc_pid_stat(text: &str) -> Option<ProcPidStat> {
    let text = text.trim_end();
    let open = text.find('(')?;
    let close = text.rfind(')')?;
    if close < open {
        return None;
    }
    let pid = text[..open].trim().parse().ok()?;
    let comm = text[open + 1..close].to_string();
    // Fields after the comm: index 0 is field 3 (state), so field N is index N - 3.
    let rest: Vec<&str> = text[close + 1..].split_whitespace().collect();
    let mut state_chars = rest.first()?.chars();
    let state = state_chars.next()?;
    if state_chars.next().is_some() {
        return None;
    }
    let ppid = rest.get(4 - 3)?.parse().ok()?;
    // Counter errors must not prevent a valid identity check.
    let counter = |field: usize| rest.get(field - 3)?.parse::<u64>().ok();
    let major_faults = counter(12);
    let page_faults = counter(10)
        .zip(major_faults)
        .and_then(|(a, b)| a.checked_add(b));
    let priority = rest.get(18 - 3)?.parse().ok();
    let num_threads = rest.get(20 - 3)?.parse().ok()?;
    let start_ticks = rest.get(22 - 3)?.parse().ok()?;
    Some(ProcPidStat {
        pid,
        comm,
        state,
        ppid,
        page_faults,
        major_faults,
        cpu_ticks: counter(14).zip(counter(15)),
        priority,
        num_threads,
        start_ticks,
    })
}

/// Process memory from a single /proc/PID/status read. The kernel may
/// omit individual fields or the entire group, e.g. for a kernel thread.
#[derive(Default)]
pub struct StatusMemory {
    pub peak: Option<u64>,
    pub detail: Option<crate::process::MemoryDetail>,
}

pub fn status_memory(status: &str) -> StatusMemory {
    let mut peak = None;
    let mut detail = crate::process::MemoryDetail::default();
    for line in status.lines() {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let field = match name {
            "VmHWM" => &mut peak,
            "RssAnon" => &mut detail.anonymous,
            "RssFile" => &mut detail.file,
            "RssShmem" => &mut detail.shared,
            "VmSwap" => &mut detail.swap,
            _ => continue,
        };
        *field = kib_bytes(value);
    }
    StatusMemory {
        peak,
        detail: (detail != Default::default()).then_some(detail),
    }
}

/// Linux reports the high-water mark of resident memory in KiB.
pub fn peak_resident_bytes(status: &str) -> Option<u64> {
    status_memory(status).peak
}

fn kib_bytes(field: &str) -> Option<u64> {
    let mut words = field.split_ascii_whitespace();
    let kib = words.next()?.parse::<u64>().ok()?;
    if words.next()? != "kB" || words.next().is_some() {
        return None;
    }
    kib.checked_mul(1024)
}

/// Storage accounting and read/write syscall counts can be enabled separately.
#[derive(Default, Debug, PartialEq)]
pub struct ProcessIo {
    pub read_bytes: Option<u64>,
    pub write_bytes: Option<u64>,
    pub syscalls: Option<[u64; 2]>,
}

/// Parse /proc/<pid>/io by key. rchar and wchar include cached I/O and
/// must never stand in for bytes transferred to the storage layer.
pub fn process_io(text: &str) -> ProcessIo {
    let mut io = ProcessIo::default();
    let (mut reads, mut writes) = (None, None);
    for line in text.lines() {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let field = match name {
            "read_bytes" => &mut io.read_bytes,
            "write_bytes" => &mut io.write_bytes,
            "syscr" => &mut reads,
            "syscw" => &mut writes,
            _ => continue,
        };
        *field = value.trim().parse().ok();
    }
    io.syscalls = reads.zip(writes).map(|(r, w)| [r, w]);
    io
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn io_counts_are_independent_of_storage_bytes() {
        let io = process_io("rchar: 20\nsyscw: 4294967298\nsyscr: 0\nwchar: 9");
        assert_eq!(io.syscalls, Some([0, 4294967298]));
        assert_eq!((io.read_bytes, io.write_bytes), (None, None));
        let io = process_io(
            "write_bytes: 0\nsyscr: 9\nsyscw: -1\nread_bytes: 4096\ncancelled_write_bytes: 10",
        );
        assert_eq!(io.syscalls, None);
        assert_eq!((io.read_bytes, io.write_bytes), (Some(4096), Some(0)));
        let io = process_io("write_bytes: 8192\nread_bytes: invalid");
        assert_eq!((io.read_bytes, io.write_bytes), (None, Some(8192)));
    }

    /// A real line (systemd on a desktop), fields 1–52.
    const SYSTEMD: &str = "1 (systemd) S 0 1 1 0 -1 4194560 85938 9273546 104 4185 \
        350 410 22013 6447 20 0 1 0 12 172032000 3301 18446744073709551615 1 1 0 0 0 0 \
        671173123 4096 1260 0 0 0 17 3 0 0 0 0 0 0 0 0 0 0 0 0 0\n";

    #[test]
    fn reads_pid_comm_state_parent_and_start_ticks() {
        let stat = parse_proc_pid_stat(SYSTEMD).expect("parses");
        assert_eq!(
            stat,
            ProcPidStat {
                pid: 1,
                comm: "systemd".into(),
                state: 'S',
                ppid: 0,
                priority: Some(20),
                page_faults: Some(86_042),
                major_faults: Some(104),
                cpu_ticks: Some((350, 410)),
                num_threads: 1,
                start_ticks: 12,
            }
        );
    }

    #[test]
    fn comm_with_spaces_and_parentheses_splits_at_the_last_paren() {
        let line = "4242 (Web (Content) 2) R 4100 4100 4100 0 -1 4194304 10 0 0 0 \
            5 3 0 0 20 0 27 0 987654321 100 200 300";
        let stat = parse_proc_pid_stat(line).expect("parses");
        assert_eq!(stat.pid, 4242);
        assert_eq!(stat.comm, "Web (Content) 2");
        assert_eq!(stat.state, 'R');
        assert_eq!(stat.ppid, 4100);
        assert_eq!(stat.num_threads, 27);
        assert_eq!(stat.start_ticks, 987_654_321);
    }

    #[test]
    fn a_comm_that_looks_like_fields_does_not_shift_them() {
        let line = "77 (x) S 1 2 3) Z 9 9 9 0 -1 0 0 0 0 0 0 0 0 0 20 0 1 0 555 0 0";
        let stat = parse_proc_pid_stat(line).expect("parses");
        assert_eq!(stat.comm, "x) S 1 2 3");
        assert_eq!(stat.state, 'Z');
        assert_eq!(stat.ppid, 9);
        assert_eq!(stat.start_ticks, 555);
    }

    #[test]
    fn malformed_or_truncated_lines_are_rejected() {
        assert_eq!(parse_proc_pid_stat(""), None);
        assert_eq!(parse_proc_pid_stat("12 sleep S 1"), None);
        assert_eq!(parse_proc_pid_stat("12 (sleep) S 1 2 3"), None);
        assert_eq!(
            parse_proc_pid_stat("x (sleep) S 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9"),
            None
        );
        assert_eq!(parse_proc_pid_stat(") 12 (sleep"), None);
        let bad_state = SYSTEMD.replacen(") S ", ") SS ", 1);
        assert_eq!(parse_proc_pid_stat(&bad_state), None);
    }

    #[test]
    fn signed_priority_and_own_faults_exclude_children() {
        let text = SYSTEMD
            .replace("85938 9273546 104 4185", "0 77 0 23")
            .replace("6447 20", "6447 -51");
        let stat = parse_proc_pid_stat(&text).unwrap();
        assert_eq!(stat.priority, Some(-51));
        assert_eq!(stat.page_faults, Some(0));
        for pair in ["bad 0 0", "18446744073709551615 0 1"] {
            let text = text.replace("0 77 0", pair).replace("-51", "bad");
            let stat = parse_proc_pid_stat(&text).unwrap();
            assert_eq!(stat.start_ticks, 12);
            assert_eq!(stat.page_faults, None);
            assert_eq!(stat.priority, None);
        }
    }

    #[test]
    fn status_keeps_zero_swap_and_valid_resident_fields_independently() {
        let data = status_memory(
            "VmHWM: 44 kB\nRssAnon:\t8 kB\nRssFile: 16 kB\nRssShmem: 2 KB\nVmSwap: 0 kB",
        );
        assert_eq!(data.peak, Some(44 * 1024));
        let detail = data.detail.unwrap();
        assert_eq!(detail.anonymous, Some(8192));
        assert_eq!(detail.file, Some(16384));
        assert_eq!(detail.shared, None);
        assert_eq!(detail.swap, Some(0));
        assert_eq!(status_memory("VmRSS: 8 kB\nVmSwap: -1 kB").detail, None);
        assert_eq!(
            status_memory("RssShmem: 3 kB").detail.unwrap().shared,
            Some(3072)
        );
    }

    #[test]
    fn peak_resident_size_requires_exact_units_and_checked_bytes() {
        assert_eq!(
            peak_resident_bytes(
                "Name: test
VmHWM:	1234 kB
VmRSS: 1024 kB"
            ),
            Some(1234 * 1024)
        );
        assert_eq!(peak_resident_bytes("VmHWM: 0 kB"), Some(0));
        for text in [
            "VmRSS: 44 kB",
            "VmHWM: 1",
            "VmHWM: 10 MB",
            "VmHWM: -1 kB",
            "VmHWM: 18446744073709551615 kB",
            "VmHWM: 55 kB 1",
        ] {
            assert_eq!(peak_resident_bytes(text), None);
        }
    }
}
