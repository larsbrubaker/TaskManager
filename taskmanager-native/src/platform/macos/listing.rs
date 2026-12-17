//! Read the Darwin process table once per tick. Single-PID reads are still
//! used to verify actions independently of the sampled table.
use super::*;
use taskmanager_core::process::{Pid, ProcessRow, ProcessStatus};

/// `struct kinfo_proc` (<sys/sysctl.h>), which libc does not define: its size and the
/// offsets we read. Identical on arm64 and x86_64 macOS (checked against the SDK headers
/// with `offsetof`); `kinfo_layout_matches_proc_pidinfo` re-checks it at test time.
const KINFO_PROC_SIZE: usize = 648;
/// `kp_proc.p_un.__p_starttime.tv_sec` (`time_t`, 8 bytes).
const KINFO_START_SEC: usize = 0;
/// `kp_proc.p_un.__p_starttime.tv_usec` (`suseconds_t`, 4 bytes).
const KINFO_START_USEC: usize = 8;
/// `kp_eproc.e_pcred.p_ruid` (`uid_t`, 4 bytes).
const KINFO_RUID: usize = 392;

/// Identity from `sysctl(CTL_KERN, KERN_PROC, KERN_PROC_PID, pid)`.
pub(super) fn kinfo_identity(pid: c_int) -> Result<Identity, StampError> {
    let mut mib = [libc::CTL_KERN, libc::KERN_PROC, libc::KERN_PROC_PID, pid];
    // u64 storage keeps the record 8-byte aligned, as the kernel's struct is.
    let mut storage = [0u64; KINFO_PROC_SIZE / 8];
    let mut len = KINFO_PROC_SIZE;
    // SAFETY: `mib` is a valid 4-element name; `storage`/`len` describe a writable buffer
    // of `KINFO_PROC_SIZE` bytes, and the kernel writes at most `len` bytes and stores how
    // many it wrote (0 when no such process exists).
    let rc = unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            mib.len() as libc::c_uint,
            storage.as_mut_ptr().cast::<c_void>(),
            &mut len,
            std::ptr::null_mut(),
            0,
        )
    };
    if rc != 0 {
        let e = unix::errno();
        return Err(StampError::Failed(
            std::io::Error::from_raw_os_error(e).to_string(),
        ));
    }
    if len == 0 {
        return Err(StampError::NotFound);
    }
    let bytes: Vec<u8> = storage.iter().flat_map(|w| w.to_ne_bytes()).collect();
    parse_kinfo_proc(&bytes[..len.min(bytes.len())])
        .ok_or_else(|| StampError::Failed("kinfo_proc record too short".into()))
}

/// Start stamp and real uid from a raw `kinfo_proc`.
pub(super) fn parse_kinfo_proc(bytes: &[u8]) -> Option<Identity> {
    let field = |at: usize, n: usize| bytes.get(at..at + n);
    let sec = i64::from_ne_bytes(field(KINFO_START_SEC, 8)?.try_into().ok()?);
    let usec = i32::from_ne_bytes(field(KINFO_START_USEC, 4)?.try_into().ok()?);
    let uid = u32::from_ne_bytes(field(KINFO_RUID, 4)?.try_into().ok()?);
    if !(0..1_000_000).contains(&usec) {
        return None;
    }
    let stamp = u64::try_from(sec)
        .ok()?
        .checked_mul(1_000_000)?
        .checked_add(usec as u64)?;
    Some(Identity {
        stamp,
        threads: None,
        uid: Some(uid),
    })
}

// Darwin LP64 offsets in struct extern_proc and struct eproc, verified
// against the SDK with offsetof and the live parent/child test below.
const STATUS: usize = 36;
const PID: usize = 40;
const COMMAND: usize = 243;
const PARENT: usize = 560;

/// Reuse the allocation between samples. Only the returned prefix belongs to
/// this tick. A process burst can exhaust the spare room, so retry once with
/// a fresh size query before falling back to sysinfo.
fn records(space: &mut Vec<u8>) -> Option<&[u8]> {
    let mut mib = [libc::CTL_KERN, libc::KERN_PROC, libc::KERN_PROC_ALL, 0];
    let mut query = |buffer: &mut [u8]| {
        let mut len = buffer.len();
        let out = if buffer.is_empty() {
            std::ptr::null_mut()
        } else {
            buffer.as_mut_ptr().cast()
        };
        // SAFETY: the name has four elements. A null output queries size,
        // otherwise the slice provides len writable bytes. No new value.
        let rc =
            unsafe { libc::sysctl(mib.as_mut_ptr(), 4, out, &mut len, std::ptr::null_mut(), 0) };
        if rc == 0 {
            Ok(len)
        } else {
            Err(unix::errno())
        }
    };
    let len = match (!space.is_empty()).then(|| query(space)) {
        Some(Ok(len)) => len,
        None | Some(Err(libc::ENOMEM)) => {
            let required = query(&mut []).ok()?.checked_add(32 * KINFO_PROC_SIZE)?;
            space
                .try_reserve_exact(required.saturating_sub(space.len()))
                .ok()?;
            space.resize(required, 0);
            query(space).ok()?
        }
        Some(Err(_)) => return None,
    };
    if !len.is_multiple_of(KINFO_PROC_SIZE) {
        return None;
    }
    space.get(..len)
}

pub(crate) fn executable(pid: u32, buf: &mut [u8]) -> Option<&std::path::Path> {
    use std::os::unix::ffi::OsStrExt;
    let pid = c_int::try_from(pid).ok()?;
    let size = u32::try_from(buf.len()).ok()?;
    // SAFETY: proc_pidpath receives the capacity of this writable slice.
    let len = unsafe { libc::proc_pidpath(pid, buf.as_mut_ptr().cast(), size) };
    let path = buf.get(..usize::try_from(len).ok()?)?;
    let path = std::path::Path::new(std::ffi::OsStr::from_bytes(path));
    path.is_absolute().then_some(path)
}

/// Report only complete snapshots whose own process matches the independent
/// libproc identity. Failure leaves the caller free to use sysinfo this tick.
pub(crate) fn rows(
    space: &mut Vec<u8>,
    mut owner: impl FnMut(u32) -> Reading<String>,
) -> Option<Vec<ProcessRow>> {
    let bytes = records(space)?;
    let mut rows = Vec::with_capacity(bytes.len() / KINFO_PROC_SIZE);
    let mut buf = [0; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?;
    let own_pid = std::process::id();
    let mut verified = false;
    for record in bytes.as_chunks::<KINFO_PROC_SIZE>().0 {
        let number = |i| Some(i32::from_ne_bytes(record.get(i..i + 4)?.try_into().ok()?));
        let pid = number(PID)?;
        if pid == 0 {
            continue;
        }
        let id = u32::try_from(pid).ok()?;
        let identity = parse_kinfo_proc(record)?;
        if id == own_pid {
            let me = bsd_info_identity(pid).ok()?;
            verified = me.stamp == identity.stamp && me.uid == identity.uid;
            if !verified {
                return None;
            }
        }
        let exe = executable(id, &mut buf).map(|p| p.to_string_lossy().into_owned());
        let comm = &record[COMMAND..COMMAND + 17];
        let name = exe
            .as_deref()
            .and_then(|s| s.rsplit('/').next())
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| {
                let end = comm.iter().position(|&b| b == 0).unwrap_or(comm.len());
                String::from_utf8_lossy(&comm[..end]).into_owned()
            });
        let mut row = ProcessRow::new(ProcessKey::new(id, identity.stamp), name);
        row.exe = exe;
        row.parent = u32::try_from(number(PARENT)?)
            .ok()
            .filter(|p| *p != 0)
            .map(Pid);
        row.status = match u32::from(record[STATUS]) {
            libc::SRUN => ProcessStatus::Running,
            libc::SSLEEP => ProcessStatus::Sleeping,
            libc::SSTOP => ProcessStatus::Stopped,
            libc::SZOMB => ProcessStatus::Zombie,
            _ => ProcessStatus::Unknown,
        };
        row.started_unix_ms = Reading::Value(identity.stamp / 1000);
        row.uptime_secs = now
            .checked_sub(std::time::Duration::from_micros(identity.stamp))
            .map(|age| age.as_secs())
            .into();
        row.user = owner(identity.uid?);
        rows.push(row);
    }
    verified.then_some(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_table_reads() {
        let measure = std::env::var_os("TASKMANAGER_STATS").is_some();
        let ticks = if measure { 150 } else { 2 };
        let mut space = vec![0; KINFO_PROC_SIZE];
        for run in 0..if measure { 8 } else { 1 } {
            let reuse = run % 4 == 0 || run % 4 == 3;
            let start = super::super::process_cpu_time().unwrap();
            for _ in 0..ticks {
                if !reuse {
                    space = Vec::new();
                }
                let bytes = records(&mut space).unwrap();
                assert!(!bytes.is_empty());
                assert!(bytes.len().is_multiple_of(KINFO_PROC_SIZE));
                std::hint::black_box(bytes);
            }
            if measure {
                let elapsed = super::super::process_cpu_time().unwrap() - start;
                eprintln!(
                    "process table reuse {reuse} CPU per tick {:?}",
                    elapsed / ticks
                );
            }
        }
    }

    #[test]
    fn listing_agrees_with_independent_child_and_launchd_identities() {
        let mut child = std::process::Command::new("/bin/sleep")
            .arg("1")
            .spawn()
            .unwrap();
        let pid = child.id();
        let identity = super::super::read_identity(pid).unwrap();
        let mut space = vec![0; KINFO_PROC_SIZE];
        let table = rows(&mut space, |uid| Reading::Value(uid.to_string())).unwrap();
        child.wait().unwrap();
        let next = rows(&mut space, |_| Reading::Unavailable).unwrap();
        assert!(!next
            .iter()
            .any(|row| row.key == ProcessKey::new(pid, identity.stamp)));
        let entry = |id| table.iter().find(|r| r.key.pid.0 == id).unwrap();
        let row = entry(pid);
        assert_eq!(row.key.start_time, identity.stamp);
        assert_eq!(row.user, Reading::Value(identity.uid.unwrap().to_string()));
        assert_eq!(row.parent, Some(Pid(std::process::id())));
        assert_eq!(row.name, "sleep");
        assert_eq!(row.exe.as_deref(), Some("/bin/sleep"));
        assert!(matches!(
            row.status,
            ProcessStatus::Running | ProcessStatus::Sleeping
        ));
        let root = entry(1);
        assert_eq!(root.user, Reading::Value("0".to_string()));
        assert_eq!(
            root.key.start_time,
            super::super::read_identity(1).unwrap().stamp
        );
    }

    #[test]
    fn reveal_rechecks_the_executable_of_a_child_launched_through_a_symlink() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sleep-link");
        std::os::unix::fs::symlink("/bin/sleep", &path).unwrap();
        let mut child = std::process::Command::new(&path).arg("1").spawn().unwrap();
        let table = rows(&mut Vec::new(), |_| Reading::Unavailable).unwrap();
        let row = table.iter().find(|r| r.key.pid.0 == child.id()).unwrap();
        let check = crate::platform::verified_executable(row.key, row.exe.as_deref().unwrap());
        child.wait().unwrap();
        assert_eq!(
            check.unwrap().canonicalize().unwrap(),
            path.canonicalize().unwrap()
        );
    }

    #[test]
    fn reject_invalid_creation_times_instead_of_reusing_another_process_key() {
        let mut record = [0; KINFO_PROC_SIZE];
        for bad in [-1i32, 1_000_000] {
            record[KINFO_START_USEC..KINFO_START_USEC + 4].copy_from_slice(&bad.to_ne_bytes());
            assert!(parse_kinfo_proc(&record).is_none());
        }
        record[KINFO_START_USEC..KINFO_START_USEC + 4].fill(0);
        record[..8].copy_from_slice(&i64::MAX.to_ne_bytes());
        assert!(parse_kinfo_proc(&record).is_none());
    }
}
