//! Windows extras for the native platform: what sysinfo does not give us (PLAN §4.3),
//! through `windows-sys`.
//!
//! - Process identity: the creation `FILETIME` from `GetProcessTimes` (100 ns units), the
//!   fine-grained per-boot stamp `ProcessKey` needs (PLAN §4.4). Protected processes
//!   (and the Idle process, pid 0) refuse even `PROCESS_QUERY_LIMITED_INFORMATION`; their
//!   keys fall back to sysinfo's whole-second start time (see `processes.rs`).
//! - Normal close posts WM_CLOSE to a current top-level application window.
//!   Force quit alone asks for terminate rights. Both verify the creation stamp.
//! - Kernel CPU split: `GetSystemTimes` deltas (kernel time includes idle, so kernel share
//!   = (kernel − idle) / (kernel + user)). Per-processor privileged time comes from PDH
//!   on single-group hosts. Multi-group load and kernel share use Processor Information.
//! - Memory composition: `GetPerformanceInfo` (committed = commit total, cached = system
//!   cache, wired = non-paged kernel pool). PDH provides page I/O and fault totals.
//! - Thread counts: one Toolhelp32 process snapshot per tick gives every process's thread
//!   count and base priority, plus the system thread total.
//! - Applications: processes that own a visible, unowned top-level window with a title
//!   (`EnumWindows`), collected once per tick.
//! - Machine facts: cache totals from `GetLogicalProcessorInformationEx(RelationCache)`
//!   (parsed by the core); active adapter speeds from GetIfEntry2.
//!
//! Every `unsafe` block is a Win32 FFI call and says why it is sound.

mod groups;
pub(crate) mod pdh;
pub(super) mod storage;

use std::collections::{HashMap, HashSet};
use std::path::Path;

use taskmanager_core::platform::parse::logical_processor::{
    parse_logical_processor_caches, processor_packages,
};
use taskmanager_core::telemetry::{MachineInfo, MemorySample};
use taskmanager_core::{ActionError, ProcessKey, Reading};
use windows_sys::core::BOOL;
use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ACCESS_DENIED, ERROR_INVALID_PARAMETER, FILETIME, HANDLE,
    HWND, INVALID_HANDLE_VALUE, LPARAM, STILL_ACTIVE,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::ProcessStatus::{GetPerformanceInfo, PERFORMANCE_INFORMATION};
use windows_sys::Win32::System::SystemInformation::{
    GetLogicalProcessorInformationEx, RelationCache, RelationProcessorPackage,
    LOGICAL_PROCESSOR_RELATIONSHIP, SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetExitCodeProcess, GetProcessTimes, GetSystemTimes,
    IsProcessorFeaturePresent, OpenProcess, TerminateProcess, PF_VIRT_FIRMWARE_ENABLED,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindow, GetWindowTextLengthW, GetWindowThreadProcessId, IsWindowVisible,
    PostMessageW, GW_OWNER, WM_CLOSE,
};

use super::os_api::{Identity, KernelSplit, StampError, ThreadInfo};

/// Whether sysinfo's CPU frequency is a live reading: sysinfo reads the processors' current MHz from the power manager.
pub const LIVE_CPU_FREQUENCY: bool = true;

/// Whether identity reads are cached per (pid, start second) across ticks: `OpenProcess` + `GetProcessTimes` per process are worth caching.
pub const CACHE_IDENTITY: bool = true;

/// sysinfo reports zero memory and CPU time for processes it cannot open (protected
/// processes), so an all-zero row means "not readable".
pub const ZERO_USAGE_MEANS_DENIED: bool = true;

/// A kernel handle (a process, or a Toolhelp snapshot), closed on drop.
struct OwnedHandle(HANDLE);

impl OwnedHandle {
    /// `OpenProcess(access, FALSE, pid)`, or why not.
    fn open(pid: u32, access: u32) -> Result<Self, StampError> {
        if pid == 0 {
            // The Idle pseudo-process cannot be opened; it is listed with a fallback key.
            return Err(StampError::Denied);
        }
        // SAFETY: plain-value arguments; returns a new handle or null.
        let handle = unsafe { OpenProcess(access, 0, pid) };
        if handle.is_null() {
            // SAFETY: reads this thread's last-error value, set by the failed call above.
            let error = unsafe { GetLastError() };
            return Err(match error {
                ERROR_INVALID_PARAMETER => StampError::NotFound,
                ERROR_ACCESS_DENIED => StampError::Denied,
                other => {
                    StampError::Failed(std::io::Error::from_raw_os_error(other as i32).to_string())
                }
            });
        }
        Ok(Self(handle))
    }

    /// The process's creation time, 100 ns units since 1601.
    fn creation_time(&self) -> Result<u64, StampError> {
        self.process_times().map(|t| t[0])
    }

    /// Creation stamp, user ticks and kernel ticks in one query.
    fn process_times(&self) -> Result<[u64; 3], StampError> {
        let mut times = [FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        }; 4];
        let [creation, exit, kernel, user] = &mut times;
        // SAFETY: `self.0` is an open process handle with query rights; the four
        // out-pointers are distinct, writable FILETIMEs.
        let ok = unsafe { GetProcessTimes(self.0, creation, exit, kernel, user) };
        if ok == 0 {
            return Err(StampError::Failed(
                std::io::Error::last_os_error().to_string(),
            ));
        }
        Ok([filetime(times[0]), filetime(times[3]), filetime(times[2])])
    }

    /// Whether the process is still running (its handle can outlive it).
    fn is_running(&self) -> bool {
        let mut code = 0u32;
        // SAFETY: open handle with query rights; `code` is a writable u32.
        let ok = unsafe { GetExitCodeProcess(self.0, &mut code) };
        ok != 0 && code == STILL_ACTIVE as u32
    }
}

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        // SAFETY: closes the handle `open` returned, exactly once.
        unsafe {
            CloseHandle(self.0);
        }
    }
}

/// A FILETIME as one 64-bit count.
fn filetime(t: FILETIME) -> u64 {
    (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime)
}

/// Read process `pid`'s creation stamp.
pub fn read_identity(pid: u32) -> Result<Identity, StampError> {
    let handle = OwnedHandle::open(pid, PROCESS_QUERY_LIMITED_INFORMATION)?;
    Ok(Identity {
        stamp: handle.creation_time()?,
        threads: None,
        uid: None,
    })
}

/// Keep the verified process handle open throughout window discovery. A normal
/// close cannot fall through to termination, even when no window accepts it.
pub fn end_verified(key: ProcessKey, force: bool) -> Result<(), ActionError> {
    let access = if force {
        PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE
    } else {
        PROCESS_QUERY_LIMITED_INFORMATION
    };
    let handle = OwnedHandle::open(key.pid.0, access).map_err(StampError::into_action_error)?;
    if !handle.is_running() {
        return Err(ActionError::NotFound);
    }
    if handle
        .creation_time()
        .map_err(StampError::into_action_error)?
        != key.start_time
    {
        return Err(ActionError::IdentityChanged);
    }
    if force {
        return terminate(&handle);
    }
    let windows = application_windows(Some(key.pid.0)).map_err(ActionError::Failed)?;
    let hwnd = windows.first.ok_or(ActionError::Unsupported)?;
    if !handle.is_running() {
        return Err(ActionError::NotFound);
    }
    // A window may disappear or change owners during enumeration.
    if window_owner(hwnd) != Some(key.pid.0) {
        return Err(ActionError::Unsupported);
    }
    // SAFETY: a non-null HWND just checked above. WM_CLOSE takes no pointers.
    // Posting lets the app show save dialogs without blocking Task Manager.
    if unsafe { PostMessageW(hwnd, WM_CLOSE, 0, 0) } != 0 {
        return Ok(());
    }
    let error = std::io::Error::last_os_error();
    if error.raw_os_error() == Some(ERROR_ACCESS_DENIED as i32) {
        Err(ActionError::PermissionDenied)
    } else {
        Err(ActionError::Failed(error.to_string()))
    }
}

fn terminate(handle: &OwnedHandle) -> Result<(), ActionError> {
    // SAFETY: open handle with PROCESS_TERMINATE; exit code 1.
    let ok = unsafe { TerminateProcess(handle.0, 1) };
    if ok != 0 {
        return Ok(());
    }
    // SAFETY: reads this thread's last-error value, set by the failed call above.
    match unsafe { GetLastError() } {
        ERROR_ACCESS_DENIED => Err(ActionError::PermissionDenied),
        other => Err(ActionError::Failed(
            std::io::Error::from_raw_os_error(other as i32).to_string(),
        )),
    }
}

/// CPU time (user + kernel) this process has used so far.
pub fn process_cpu_time() -> Option<std::time::Duration> {
    let zero = FILETIME {
        dwLowDateTime: 0,
        dwHighDateTime: 0,
    };
    let mut times = [zero; 4];
    let [creation, exit, kernel, user] = &mut times;
    // SAFETY: `GetCurrentProcess` returns a pseudo-handle that needs no closing; the four
    // out-pointers are distinct, writable FILETIMEs.
    let ok = unsafe { GetProcessTimes(GetCurrentProcess(), creation, exit, kernel, user) };
    if ok == 0 {
        return None;
    }
    // FILETIME durations are 100 ns units.
    Some(std::time::Duration::from_nanos(
        (filetime(times[2]) + filetime(times[3])).saturating_mul(100),
    ))
}

/// Raw uids never occur on Windows (owners are SIDs, and identity reads report none).
pub fn sysinfo_uid(_uid: u32) -> Option<sysinfo::Uid> {
    None
}

mod task;
pub(crate) use self::task::sample_task;

/// Whether `mount` is the system drive (`%SystemDrive%\`, normally `C:\`).
pub fn is_system_mount(mount: &Path) -> bool {
    let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
    let mount = mount.to_string_lossy();
    mount
        .trim_end_matches('\\')
        .eq_ignore_ascii_case(drive.trim_end_matches('\\'))
}

/// Machine-wide kernel share and per-logical-processor privileged time.
pub struct KernelCpu {
    processors: Option<pdh::Query<2>>,
    grouped: Option<groups::Sampler>,
    pub(super) demand: Reading<u32>,
    previous: Option<(u64, u64, u64)>,
}

impl KernelCpu {
    pub fn new() -> Self {
        Self {
            previous: None,
            demand: Reading::Unavailable,
            grouped: groups::Sampler::discover(),
            processors: pdh::Query::new([
                r"\Processor(*)\% Privileged Time",
                r"\System\Processor Queue Length",
            ]),
        }
    }

    pub(super) fn configure(&mut self, cpu: &taskmanager_core::telemetry::CpuInfo) {
        if super::topology::multiple_groups() {
            if !self.grouped.as_ref().is_some_and(|s| s.layout.matches(cpu)) {
                self.grouped = Some(groups::Sampler::new(cpu));
            }
            self.previous = None;
        } else {
            self.grouped = None;
        }
    }

    pub(super) fn grouped_sample(
        &mut self,
        issues: &mut Vec<String>,
    ) -> Option<taskmanager_core::telemetry::CpuSample> {
        let sampler = self.grouped.as_mut()?;
        Some(sampler.sample(&mut self.demand, issues))
    }

    pub fn sample(&mut self) -> Result<Option<KernelSplit>, String> {
        // The system queue is an instantaneous gauge, valid on the first
        // sample and independent of per-processor group numbering.
        let ready = self.processors.as_mut().is_some_and(|q| q.collect());
        self.demand = self
            .processors
            .as_ref()
            .and_then(|q| q.raw_total(1))
            .and_then(|n| u32::try_from(n).ok())
            .into();
        // GetSystemTimes also covers only the caller's primary group on
        // large systems. Never report that group as the whole machine.
        let Some(count) =
            super::topology::windows_total().filter(|_| !super::topology::multiple_groups())
        else {
            self.previous = None;
            return Ok(None);
        };
        let per_cpu = self
            .processors
            .as_mut()
            .and_then(|query| ready.then(|| super::topology::windows_kernel(count, query.rows(0))))
            .unwrap_or_default();
        let mut idle = FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        };
        let mut kernel = idle;
        let mut user = idle;
        // SAFETY: three distinct, writable FILETIMEs.
        let ok = unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) };
        if ok == 0 {
            self.previous = None;
            return Err(format!(
                "GetSystemTimes failed: {}",
                std::io::Error::last_os_error()
            ));
        }
        let now = (filetime(idle), filetime(kernel), filetime(user));
        let split = self.previous.map(|(idle0, kernel0, user0)| {
            let idle = now.0.saturating_sub(idle0);
            let kernel = now.1.saturating_sub(kernel0);
            let user = now.2.saturating_sub(user0);
            let total = kernel + user;
            KernelSplit {
                total: (total > 0)
                    .then_some((kernel.saturating_sub(idle) as f64 / total as f64 * 100.0) as f32),
                per_cpu,
            }
        });
        self.previous = Some(now);
        Ok(split)
    }
}

/// Composition and a single persistent query for the four paging counters.
pub struct MemoryExtras {
    query: Option<pdh::Query<4>>,
    paging: super::paging::WindowsPaging,
}

impl MemoryExtras {
    pub fn new() -> Self {
        Self {
            query: pdh::Query::new([
                r"\Memory\Pages Input/sec",
                r"\Memory\Pages Output/sec",
                r"\Memory\Page Faults/sec",
                r"\Memory\Write Copies/sec",
            ]),
            paging: Default::default(),
        }
    }

    pub fn fill(&mut self, memory: &mut MemorySample) -> Result<(), String> {
        let totals = self.query.as_mut().map_or([None; 4], |query| {
            query.collect();
            std::array::from_fn(|index| query.raw_total(index))
        });
        self.paging.fill(memory, totals);
        memory.app = Reading::Unsupported;
        memory.compressed = Reading::Unsupported;
        memory.pressure_pct = Reading::Unsupported;
        memory.pressure_level = Reading::Unsupported;
        let size = std::mem::size_of::<PERFORMANCE_INFORMATION>() as u32;
        // SAFETY: PERFORMANCE_INFORMATION is plain data; all-zero is a valid value.
        let mut info: PERFORMANCE_INFORMATION = unsafe { std::mem::zeroed() };
        info.cb = size;
        // SAFETY: `info` is writable and `size` is its exact size.
        let ok = unsafe { GetPerformanceInfo(&mut info, size) };
        if ok == 0 {
            return Err(format!(
                "GetPerformanceInfo failed: {}",
                std::io::Error::last_os_error()
            ));
        }
        let page = info.PageSize as u64;
        super::paging::windows_memory(
            memory,
            page,
            [
                info.CommitTotal as u64,
                info.CommitLimit as u64,
                info.CommitPeak as u64,
                info.SystemCache as u64,
                info.KernelNonpaged as u64,
            ],
        );
        Ok(())
    }
}

/// Thread counts per process and in total from a Toolhelp32 snapshot.
pub struct Threads;

impl Threads {
    pub fn new() -> Self {
        Self
    }

    pub fn sample(&mut self) -> Result<ThreadInfo, String> {
        // SAFETY: plain-value arguments; returns a snapshot handle or INVALID_HANDLE_VALUE.
        let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
        if snapshot == INVALID_HANDLE_VALUE {
            return Err(format!(
                "process snapshot failed: {}",
                std::io::Error::last_os_error()
            ));
        }
        let snapshot = OwnedHandle(snapshot);
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..PROCESSENTRY32W::default()
        };
        let mut per_pid = HashMap::new();
        let mut total = 0u64;
        // SAFETY: `snapshot.0` is an open Toolhelp snapshot; `entry` is writable with
        // `dwSize` set as the API requires.
        let mut more = unsafe { Process32FirstW(snapshot.0, &mut entry) } != 0;
        while more {
            per_pid.insert(
                entry.th32ProcessID,
                super::os_api::ThreadDetails {
                    count: entry.cntThreads,
                    priority: entry.pcPriClassBase,
                },
            );
            total += u64::from(entry.cntThreads);
            // SAFETY: as above.
            more = unsafe { Process32NextW(snapshot.0, &mut entry) } != 0;
        }
        if per_pid.is_empty() {
            return Err("process snapshot was empty".into());
        }
        Ok(ThreadInfo {
            total: Reading::Value(total),
            per_pid: Some(per_pid),
        })
    }
}

/// Applications are processes owning a visible, unowned, titled top-level window.
pub struct AppClassifier {
    windowed: HashSet<u32>,
}

#[derive(Default)]
struct Windows {
    pids: HashSet<u32>,
    target: Option<u32>,
    first: Option<HWND>,
}

fn window_owner(hwnd: HWND) -> Option<u32> {
    let mut pid = 0;
    // SAFETY: these queries take a window handle and a writable PID slot.
    unsafe {
        if IsWindowVisible(hwnd) == 0
            || !GetWindow(hwnd, GW_OWNER).is_null()
            || GetWindowTextLengthW(hwnd) <= 0
        {
            return None;
        }
        GetWindowThreadProcessId(hwnd, &mut pid);
    }
    (pid != 0).then_some(pid)
}

unsafe extern "system" fn collect_window_owner(hwnd: HWND, lparam: LPARAM) -> BOOL {
    // SAFETY: application_windows passes this unique borrow synchronously.
    let windows = unsafe { &mut *(lparam as *mut Windows) };
    if windows.first.is_none() {
        if let Some(pid) = window_owner(hwnd) {
            if windows.target == Some(pid) {
                windows.first = Some(hwnd);
            } else if windows.target.is_none() {
                windows.pids.insert(pid);
            }
        }
    }
    1
}

fn application_windows(target: Option<u32>) -> Result<Windows, String> {
    let mut windows = Windows {
        target,
        ..Default::default()
    };
    // SAFETY: EnumWindows finishes all callbacks before the borrow ends.
    let ok = unsafe {
        EnumWindows(
            Some(collect_window_owner),
            &mut windows as *mut Windows as LPARAM,
        )
    };
    if ok == 0 {
        return Err(format!(
            "EnumWindows failed: {}",
            std::io::Error::last_os_error()
        ));
    }
    Ok(windows)
}

impl AppClassifier {
    pub fn new() -> Self {
        Self {
            windowed: HashSet::new(),
        }
    }
    pub fn begin_tick(&mut self) -> Result<(), String> {
        self.windowed = application_windows(None)?.pids;
        Ok(())
    }

    pub fn is_application(&self, pid: u32, _exe: Option<&str>, _name: &str) -> bool {
        self.windowed.contains(&pid)
    }
}

/// Fill cache totals and negotiated link speeds at inventory refresh.
pub fn machine_extras(info: &mut MachineInfo) {
    let totals = parse_logical_processor_caches(&processor_records(RelationCache));
    info.cpu.sockets = processor_packages(
        &processor_records(RelationProcessorPackage),
        std::mem::size_of::<usize>(),
    )
    .into();
    // SAFETY: a documented processor feature ID, with no pointers or handles.
    let enabled = unsafe { IsProcessorFeaturePresent(PF_VIRT_FIRMWARE_ENABLED) } != 0;
    info.cpu.virtualization = enabled
        .then(|| taskmanager_core::telemetry::CpuInfo::FIRMWARE_VIRTUALIZATION.to_owned())
        .into();
    info.cpu.l1 = totals.l1.into();
    info.cpu.l2 = totals.l2.into();
    info.cpu.l3 = totals.l3.into();
    for interface in &mut info.networks {
        link_speed(interface);
    }
}

/// Resolve the same alias as sysinfo, including renamed adapters.
pub(super) fn interface_row(
    name: &str,
) -> Option<windows_sys::Win32::NetworkManagement::IpHelper::MIB_IF_ROW2> {
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        ConvertInterfaceAliasToLuid, GetIfEntry2, MIB_IF_ROW2,
    };
    let alias: Vec<_> = name.encode_utf16().chain([0]).collect();
    let mut row = MIB_IF_ROW2::default();
    // SAFETY: alias is NUL terminated and lives through the call. Both out
    // pointers refer to initialized, writable storage with the native layout.
    unsafe {
        if ConvertInterfaceAliasToLuid(alias.as_ptr(), &mut row.InterfaceLuid) != 0
            || GetIfEntry2(&mut row) != 0
        {
            return None;
        }
    }
    Some(row)
}

pub(super) fn link_drops(name: &str) -> [Option<u64>; 2] {
    interface_row(name).map_or([None; 2], |row| {
        [Some(row.InDiscards), Some(row.OutDiscards)]
    })
}

fn link_speed(interface: &mut taskmanager_core::telemetry::NetInfo) {
    use taskmanager_core::telemetry::NetKind;
    use windows_sys::Win32::NetworkManagement::{
        IpHelper::{IF_TYPE_ETHERNET_CSMACD, IF_TYPE_IEEE80211},
        Ndis::IfOperStatusUp,
    };
    let Some(row) = interface_row(&interface.id) else {
        return;
    };
    interface.kind = match row.Type {
        IF_TYPE_ETHERNET_CSMACD => NetKind::Ethernet,
        IF_TYPE_IEEE80211 => NetKind::WiFi,
        _ => return,
    };
    let (rx, tx) = (row.ReceiveLinkSpeed, row.TransmitLinkSpeed);
    if row.OperStatus == IfOperStatusUp && ![rx, tx].iter().any(|&v| v == 0 || v == u64::MAX) {
        interface.link_speed_bps = Reading::Value(rx);
        interface.tx_link_speed_bps = (tx != rx).then_some(tx);
    }
}

/// Query a single relationship at a time so failures remain independent.
fn processor_records(relation: LOGICAL_PROCESSOR_RELATIONSHIP) -> Vec<u8> {
    let mut len = 0u32;
    // SAFETY: a null buffer with length 0 asks only for the required length.
    unsafe {
        GetLogicalProcessorInformationEx(relation, std::ptr::null_mut(), &mut len);
    }
    if len == 0 {
        return Vec::new();
    }
    // u64 storage keeps the records 8-byte aligned, as the API expects.
    let mut storage = vec![0u64; (len as usize).div_ceil(8)];
    // SAFETY: `storage` holds at least `len` writable, aligned bytes.
    let ok = unsafe {
        GetLogicalProcessorInformationEx(
            relation,
            storage
                .as_mut_ptr()
                .cast::<SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX>(),
            &mut len,
        )
    };
    if ok == 0 {
        return Vec::new();
    }
    storage
        .iter()
        .flat_map(|word| word.to_le_bytes())
        .take(len as usize)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, PeekMessageW, MSG, PM_REMOVE, WS_EX_NOACTIVATE, WS_POPUP,
        WS_VISIBLE,
    };

    #[test]
    fn windows_processor_package_inventory() {
        let mut info = MachineInfo::default();
        machine_extras(&mut info);
        assert!(info.cpu.sockets.value().is_some_and(|n| *n > 0));
        assert!(info.cpu.l1.is_value() || info.cpu.l2.is_value());
    }

    #[test]
    fn polite_request_queues_close_for_a_real_test_window() {
        let pid = std::process::id();
        let key = ProcessKey::new(pid, read_identity(pid).expect("test process").stamp);
        // SAFETY: use the predefined STATIC class with literal UTF-16 strings.
        // This nonactivating test window belongs to the calling thread.
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_NOACTIVATE,
                windows_sys::w!("STATIC"),
                windows_sys::w!("TaskManager window close test"),
                WS_POPUP | WS_VISIBLE,
                -2000,
                -2000,
                1,
                1,
                null_mut(),
                null_mut(),
                null_mut(),
                null(),
            )
        };
        assert!(!hwnd.is_null());
        let request = end_verified(key, false);
        let mut msg = MSG::default();
        // SAFETY: retrieve only our own window's close message, without dispatch.
        let received = unsafe { PeekMessageW(&mut msg, hwnd, WM_CLOSE, WM_CLOSE, PM_REMOVE) };
        // SAFETY: same thread as the creating call, message not dispatched.
        unsafe {
            DestroyWindow(hwnd);
        }
        assert_eq!(request, Ok(()));
        assert_ne!(received, 0);
        assert_eq!(msg.message, WM_CLOSE);
    }
}
