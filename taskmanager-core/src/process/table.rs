//! `ProcessRow` and `ProcessTable`: the process list in one snapshot (PLAN §5.1, §5.3).
//!
//! The [`TelemetryProvider`](crate::platform::TelemetryProvider) fills a `ProcessTable`
//! in each [`Snapshot`](crate::telemetry::Snapshot); rows are identified by
//! [`ProcessKey`]. Values the OS would not give us (another user's memory, a protected
//! process's CPU time) are `Unavailable` readings, which the Processes page shows as
//! "Access denied" rather than a zero.
//!
//! The [`SampleProducer`](crate::telemetry::SampleProducer) calls
//! [`ProcessTable::merge_exited`] so a process that just quit stays listed (in red) for a
//! few seconds, and [`ProcessTable::carried_forward`] when a listing fails, so a failed
//! read is never mistaken for every process exiting.
//!
//! Lookups (by key, by pid, parent, children) go through an index built once per table on
//! first use (see [`super::tree`]); rows are therefore only reachable read-only, and the
//! few mutating methods drop the index.

use std::collections::HashSet;
use std::fmt;
use std::sync::OnceLock;
use std::time::Duration;

use web_time::Instant;

use super::key::{Pid, ProcessKey};
use super::tree::TableIndex;
use crate::reading::Reading;

/// What the scheduler says the process is doing.
#[derive(
    serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, Hash,
)]
pub enum ProcessStatus {
    Running,
    Sleeping,
    Stopped,
    Zombie,
    /// Gone from the OS; kept briefly by [`ProcessTable::merge_exited`].
    Exited,
    #[default]
    Unknown,
}

/// Which group the Processes page lists the process under.
#[derive(
    serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, Hash,
)]
pub enum ProcessKind {
    /// Has a window / is a user-facing app.
    Application,
    #[default]
    Background,
}

/// Lifetime CPU times for the process itself, excluding children.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct CpuSplit {
    pub user: Duration,
    pub kernel: Duration,
}

impl CpuSplit {
    /// No split percentage exists until the task has accumulated CPU time.
    pub fn kernel_pct(self) -> Option<f32> {
        let total = self.user.checked_add(self.kernel)?;
        (!total.is_zero())
            .then_some((100. * self.kernel.as_secs_f64() / total.as_secs_f64()) as f32)
    }
}

/// The meaning follows the recorded provider, including on another OS.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum FaultKind {
    CopyOnWrite,
    Major,
}

/// An optional subset of lifetime page faults and its sampled rate.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct FaultDetail {
    pub kind: FaultKind,
    pub total: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub per_sec: Option<f64>,
}

impl FaultDetail {
    pub fn new(kind: FaultKind, total: u64) -> Self {
        Self {
            kind,
            total,
            per_sec: None,
        }
    }
}

/// Resident components and private anonymous swap in bytes. Individual
/// counters may be absent. Swap is separate from the three resident values.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MemoryDetail {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anonymous: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shared: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub swap: Option<u64>,
}

/// One process.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, Default, PartialEq)]
pub struct ProcessRow {
    pub key: ProcessKey,
    /// Parent pid as the OS reports it (it may since have been recycled; see the tree).
    pub parent: Option<Pid>,
    /// Display name.
    pub name: String,
    /// Executable path.
    pub exe: Option<String>,
    /// Owning user name.
    pub user: Reading<String>,
    pub status: ProcessStatus,
    /// Share of total CPU capacity, 0–100.
    pub cpu_pct: Reading<f32>,
    /// Share of GPU capacity, 0–100.
    pub gpu_pct: Reading<f32>,
    /// Share of NPU capacity, 0–100.
    pub npu_pct: Reading<f32>,
    /// Memory footprint / resident set, bytes.
    pub memory: Reading<u64>,
    /// Private (unshared) memory, bytes.
    pub private_memory: Reading<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_detail: Option<MemoryDetail>,
    /// Largest footprint since the process started, bytes.
    pub peak_memory: Reading<u64>,
    pub threads: Reading<u32>,
    /// Bytes per second.
    pub disk_read_bps: Reading<f64>,
    /// Bytes per second.
    pub disk_write_bps: Reading<f64>,
    /// Bytes read since the process started.
    pub disk_total_read: Reading<u64>,
    /// Bytes written since the process started.
    pub disk_total_written: Reading<u64>,
    /// Windows process I/O operations since launch, [read, write]. Includes
    /// file, network and device I/O. Both counts come from one OS query.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub io_operations: Option<[u64; 2]>,
    /// Linux read and write system calls (syscr, syscw) since launch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub io_syscalls: Option<[u64; 2]>,
    /// Bytes per second received.
    pub net_rx_bps: Reading<f64>,
    /// Bytes per second sent.
    pub net_tx_bps: Reading<f64>,
    /// Estimated energy demand, 0–100, relative to the other processes in the same
    /// snapshot. How it is estimated is provider-defined (the OS's own energy impact
    /// where there is one, otherwise a weighting of CPU, GPU, disk and network); the
    /// Energy page footnote explains it.
    pub energy_score: Reading<f32>,
    /// Total CPU time consumed.
    pub cpu_time: Reading<Duration>,
    /// Absent for older recordings and total-only providers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpu_split: Option<CpuSplit>,
    /// Lifetime Unix and Mach system calls. Either signed OS counter may overflow.
    #[serde(default, skip_serializing_if = "Reading::is_unavailable")]
    pub unix_calls: Reading<u32>,
    #[serde(default, skip_serializing_if = "Reading::is_unavailable")]
    pub mach_calls: Reading<u32>,
    /// Task messages since launch. Separate from network packets and system calls.
    #[serde(default, skip_serializing_if = "Reading::is_unavailable")]
    pub messages_sent: Reading<u32>,
    #[serde(default, skip_serializing_if = "Reading::is_unavailable")]
    pub messages_received: Reading<u32>,
    /// Start time, Unix milliseconds.
    pub started_unix_ms: Reading<u64>,
    /// Elapsed wall time at capture, in whole seconds. Older recordings omit it.
    #[serde(default)]
    pub uptime_secs: Reading<u64>,
    pub kind: ProcessKind,
    /// "arm64", "x86_64", "x86_64 (Rosetta)", …
    pub arch: Reading<String>,
    /// Scheduling priority / nice value as the OS reports it.
    pub priority: Reading<i32>,
    /// Page faults since the process started.
    pub page_faults: Reading<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fault_detail: Option<FaultDetail>,
    /// Change in the cumulative fault count per elapsed second, captured before replay.
    #[serde(default, skip_serializing_if = "Reading::is_unavailable")]
    pub faults_per_sec: Reading<f64>,
    /// Actual page-ins since launch, independent of copy-on-write faults.
    #[serde(default, skip_serializing_if = "Reading::is_unavailable")]
    pub page_ins: Reading<u64>,
    #[serde(default, skip_serializing_if = "Reading::is_unavailable")]
    pub page_ins_per_sec: Reading<f64>,
    /// Context switches across all threads since the process started.
    #[serde(default, skip_serializing_if = "Reading::is_unavailable")]
    pub context_switches: Reading<u64>,
    /// Switches per second across consecutive samples of this process.
    #[serde(default, skip_serializing_if = "Reading::is_unavailable")]
    pub switches_per_sec: Reading<f64>,
    /// Interrupt wakeups since launch. Only present for providers that report them.
    #[serde(default, skip_serializing_if = "Reading::is_unavailable")]
    pub interrupt_wakeups: Reading<u64>,
    /// Interrupt wakeups per elapsed second across consecutive samples.
    #[serde(default, skip_serializing_if = "Reading::is_unavailable")]
    pub wakeups_per_sec: Reading<f64>,
    /// CPU package idle wakeups attributed to this task since launch.
    #[serde(default, skip_serializing_if = "Reading::is_unavailable")]
    pub idle_wakeups: Reading<u64>,
    #[serde(default, skip_serializing_if = "Reading::is_unavailable")]
    pub idle_wakeups_per_sec: Reading<f64>,
    /// When the process was first seen gone (set by [`ProcessTable::merge_exited`]).
    #[serde(skip)]
    pub exited_at: Option<Instant>,
}

impl ProcessRow {
    /// A row with nothing measured yet.
    pub fn new(key: ProcessKey, name: impl Into<String>) -> Self {
        Self {
            key,
            name: name.into(),
            ..Self::default()
        }
    }

    /// Whether the process has exited (and is only kept for display).
    pub fn is_exited(&self) -> bool {
        self.status == ProcessStatus::Exited
    }

    /// Set the momentary measurements (CPU/GPU/NPU share, memory, threads, disk and
    /// network rates, energy) to `Unavailable`: we no longer know them. Identity,
    /// cumulative totals and static facts are kept.
    pub fn clear_live_measurements(&mut self) {
        self.cpu_pct = Reading::Unavailable;
        self.gpu_pct = Reading::Unavailable;
        self.npu_pct = Reading::Unavailable;
        self.memory = Reading::Unavailable;
        self.private_memory = Reading::Unavailable;
        self.memory_detail = None;
        self.threads = Reading::Unavailable;
        self.disk_read_bps = Reading::Unavailable;
        self.disk_write_bps = Reading::Unavailable;
        self.net_rx_bps = Reading::Unavailable;
        self.net_tx_bps = Reading::Unavailable;
        self.energy_score = Reading::Unavailable;
        self.faults_per_sec = Reading::Unavailable;
        if let Some(detail) = &mut self.fault_detail {
            detail.per_sec = None;
        }
        self.page_ins_per_sec = Reading::Unavailable;
        self.switches_per_sec = Reading::Unavailable;
        self.wakeups_per_sec = Reading::Unavailable;
        self.idle_wakeups_per_sec = Reading::Unavailable;
    }

    /// Turn this into the retained row of a process that exited at `at`.
    fn mark_exited(&mut self, at: Instant) {
        self.status = ProcessStatus::Exited;
        self.exited_at = Some(at);
        self.clear_live_measurements();
    }

    /// Whether this is an exited row whose retention has run out at `now`.
    fn retention_over(&self, now: Instant, keep_for: Duration) -> bool {
        self.exited_at
            .is_some_and(|at| now.saturating_duration_since(at) >= keep_for)
    }
}

/// The processes split into the Processes page's two groups.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProcessGroups<'a> {
    pub applications: Vec<&'a ProcessRow>,
    pub background: Vec<&'a ProcessRow>,
}

/// Every process in one snapshot.
#[derive(serde::Serialize, serde::Deserialize, Clone, Default)]
pub struct ProcessTable {
    rows: Vec<ProcessRow>,
    /// Built on first lookup; dropped by every mutation.
    #[serde(skip)]
    index: OnceLock<TableIndex>,
}

impl PartialEq for ProcessTable {
    fn eq(&self, other: &Self) -> bool {
        self.rows == other.rows
    }
}

impl fmt::Debug for ProcessTable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProcessTable")
            .field("rows", &self.rows)
            .finish()
    }
}

impl ProcessTable {
    pub fn new(rows: Vec<ProcessRow>) -> Self {
        Self {
            rows,
            index: OnceLock::new(),
        }
    }

    /// Estimate relative demand within this sample. CPU is required. Add
    /// measured GPU percent and decimal MB/s of disk and network activity
    /// using the same weights on the demo machine and the native worker.
    /// A score of 100 identifies the busiest process, never a share of watts.
    pub fn estimate_energy(mut self) -> Self {
        let mut peak = 0_f32;
        for p in &mut self.rows {
            let score = || {
                if p.is_exited() {
                    return None;
                }
                let valid = |v: &f64| v.is_finite() && *v >= 0.;
                let cpu = f64::from(p.cpu_pct.into_value()?);
                if !valid(&cpu) {
                    return None;
                }
                let optional = |v: Reading<f64>| v.into_value().filter(valid).unwrap_or_default();
                let weight = cpu
                    + 0.6 * optional(p.gpu_pct.map(f64::from))
                    + 0.4 * (optional(p.disk_read_bps) + optional(p.disk_write_bps)) / 1e6
                    + 0.6 * (optional(p.net_rx_bps) + optional(p.net_tx_bps)) / 1e6;
                let score = weight as f32;
                score.is_finite().then_some(score)
            };
            p.energy_score = score().into();
            if let Reading::Value(v) = p.energy_score {
                peak = peak.max(v);
            }
        }
        if peak > 0. {
            for p in &mut self.rows {
                p.energy_score = p.energy_score.map(|v| v / peak * 100.);
            }
        }
        self
    }

    /// The rows, in provider order (exited rows appended).
    pub fn rows(&self) -> &[ProcessRow] {
        &self.rows
    }

    /// Take the rows back out.
    pub fn into_rows(self) -> Vec<ProcessRow> {
        self.rows
    }

    /// Append a row.
    pub fn push(&mut self, row: ProcessRow) {
        self.rows.push(row);
        self.index = OnceLock::new();
    }

    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = &ProcessRow> {
        self.rows.iter()
    }

    pub(super) fn index(&self) -> &TableIndex {
        self.index.get_or_init(|| TableIndex::build(&self.rows))
    }

    /// The position of the row with this identity in [`rows`](Self::rows).
    pub fn position(&self, key: &ProcessKey) -> Option<usize> {
        self.index().by_key.get(key).copied()
    }

    /// The row with this identity.
    pub fn get(&self, key: &ProcessKey) -> Option<&ProcessRow> {
        self.position(key).map(|i| &self.rows[i])
    }

    /// The running (not exited) process with this pid.
    pub fn live_by_pid(&self, pid: Pid) -> Option<&ProcessRow> {
        self.index().live_by_pid.get(&pid).map(|&i| &self.rows[i])
    }

    /// Processes not yet exited.
    pub fn live_count(&self) -> usize {
        self.rows.iter().filter(|r| !r.is_exited()).count()
    }

    /// The `n` busiest live processes by CPU, busiest first. Only measured CPU values
    /// count (a process whose CPU is unreadable is not ranked as idle); ties go to the
    /// lower pid, then the earlier start.
    pub fn top_by_cpu(&self, n: usize) -> Vec<&ProcessRow> {
        let mut ranked: Vec<(&ProcessRow, f32)> = self
            .rows
            .iter()
            .filter(|r| !r.is_exited())
            .filter_map(|r| r.cpu_pct.value().map(|cpu| (r, *cpu)))
            .collect();
        ranked.sort_by(|(a, a_cpu), (b, b_cpu)| {
            b_cpu.total_cmp(a_cpu).then_with(|| a.key.cmp(&b.key))
        });
        ranked.into_iter().take(n).map(|(r, _)| r).collect()
    }

    /// Applications and background processes, each in table order.
    pub fn grouped(&self) -> ProcessGroups<'_> {
        let (applications, background) = self
            .rows
            .iter()
            .partition(|r| r.kind == ProcessKind::Application);
        ProcessGroups {
            applications,
            background,
        }
    }

    /// Only compare consecutive successful listings. Subtract in integer space
    /// before converting large cumulative counters to floating point.
    pub(crate) fn event_rates(&mut self, previous: &Self, elapsed: Duration) {
        if elapsed.is_zero() {
            return;
        }
        for row in &mut self.rows {
            let Some(old) = previous
                .get(&row.key)
                .filter(|old| !old.is_exited() && !row.is_exited())
            else {
                continue;
            };
            let rate = |before: Reading<u64>, now: Reading<u64>| {
                now.into_value()
                    .zip(before.into_value())
                    .and_then(|(n, base)| n.checked_sub(base))
                    .map(|n| n as f64 / elapsed.as_secs_f64())
                    .into()
            };
            row.faults_per_sec = rate(old.page_faults, row.page_faults);
            if let Some(detail) = &mut row.fault_detail {
                detail.per_sec = old
                    .fault_detail
                    .filter(|old| old.kind == detail.kind)
                    .and_then(|old| detail.total.checked_sub(old.total))
                    .map(|delta| delta as f64 / elapsed.as_secs_f64());
            }
            row.page_ins_per_sec = rate(old.page_ins, row.page_ins);
            row.switches_per_sec = rate(old.context_switches, row.context_switches);
            row.wakeups_per_sec = rate(old.interrupt_wakeups, row.interrupt_wakeups);
            row.idle_wakeups_per_sec = rate(old.idle_wakeups, row.idle_wakeups);
        }
    }

    /// Keep processes that vanished since `previous` as `Exited` rows for `keep_for`.
    ///
    /// Call on the new table with the previous snapshot's (already merged) table. A row in
    /// `previous` whose key is missing here is appended, marked exited at `now` (or kept
    /// with its original exit time if it was already an exited row) until `keep_for` has
    /// passed. A zero `keep_for` keeps nothing.
    pub fn merge_exited(&mut self, previous: &ProcessTable, now: Instant, keep_for: Duration) {
        let current: HashSet<ProcessKey> = self.rows.iter().map(|r| r.key).collect();
        let before = self.rows.len();
        for row in &previous.rows {
            if current.contains(&row.key) {
                continue;
            }
            let exited_at = row.exited_at.unwrap_or(now);
            if now.saturating_duration_since(exited_at) >= keep_for {
                continue;
            }
            let mut kept = row.clone();
            kept.mark_exited(exited_at);
            self.rows.push(kept);
        }
        if self.rows.len() != before {
            self.index = OnceLock::new();
        }
    }

    /// The table to show when this tick's listing failed: this (last known) table with
    /// every live row's momentary measurements `Unavailable` (not `Exited`: we do not
    /// know that anything quit), and exited rows whose retention ran out dropped.
    pub fn carried_forward(&self, now: Instant, keep_for: Duration) -> ProcessTable {
        let rows = self
            .rows
            .iter()
            .filter(|r| !r.retention_over(now, keep_for))
            .map(|r| {
                let mut row = r.clone();
                if !row.is_exited() {
                    row.clear_live_measurements();
                }
                row
            })
            .collect();
        ProcessTable::new(rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(pid: u32, start: u64, cpu: Reading<f32>) -> ProcessRow {
        ProcessRow {
            cpu_pct: cpu,
            status: ProcessStatus::Running,
            ..ProcessRow::new(ProcessKey::new(pid, start), format!("p{pid}"))
        }
    }

    #[test]
    fn fault_rates_reject_counter_resets_missing_values_and_reused_pids() {
        let process = |pid, start, value| ProcessRow {
            page_faults: value,
            page_ins: value,
            interrupt_wakeups: value,
            idle_wakeups: value,
            context_switches: value,
            ..row(pid, start, Reading::Unavailable)
        };
        use Reading::{Unavailable, Value};
        let old = ProcessTable::new((1..=4).map(|pid| process(pid, 1, Value(25))).collect());
        let mut current = ProcessTable::new(vec![
            process(1, 1, Value(25)),
            process(2, 1, Value(24)),
            process(3, 1, Unavailable),
            process(4, 2, Value(38)),
        ]);
        current.event_rates(&old, Duration::from_secs(2));
        assert_eq!(current.rows()[0].faults_per_sec, Value(0.));
        assert!(current
            .iter()
            .skip(1)
            .all(|r| r.faults_per_sec == Unavailable));
        assert!(current
            .iter()
            .all(|p| p.wakeups_per_sec == p.faults_per_sec));
        assert!(current
            .iter()
            .all(|p| p.switches_per_sec == p.faults_per_sec));
        assert!(current
            .iter()
            .all(|p| p.idle_wakeups_per_sec == p.faults_per_sec));
        assert!(current
            .iter()
            .all(|p| p.page_ins_per_sec == p.faults_per_sec));
        let json = serde_json::to_value(&current).unwrap();
        assert!(json["rows"][2].get("page_ins").is_none());
        assert!(json["rows"][1].get("page_ins_per_sec").is_none());
        assert!(json["rows"][2].get("idle_wakeups").is_none());
        assert!(json["rows"][1].get("idle_wakeups_per_sec").is_none());
        assert!(json["rows"][1].get("switches_per_sec").is_none());
        assert!(json["rows"][1].get("faults_per_sec").is_none());
        let decoded: ProcessTable = serde_json::from_value(json).unwrap();
        assert_eq!(decoded, current);
    }

    #[test]
    fn fault_details_preserve_integer_deltas_and_require_the_same_counter_and_identity() {
        use FaultKind::{CopyOnWrite, Major};
        let entry = |pid, stamp, kind, total| ProcessRow {
            fault_detail: Some(FaultDetail::new(kind, total)),
            ..row(pid, stamp, Reading::Unavailable)
        };
        let old = ProcessTable::new(
            (1..=5)
                .map(|pid| entry(pid, 1, Major, u64::MAX - 3))
                .collect(),
        );
        let mut new = ProcessTable::new(vec![
            entry(1, 1, Major, u64::MAX),
            entry(2, 1, Major, u64::MAX - 3),
            entry(3, 1, Major, 1),
            entry(4, 1, CopyOnWrite, u64::MAX),
            entry(5, 2, Major, u64::MAX),
            entry(6, 1, Major, 0),
        ]);
        new.event_rates(&old, Duration::from_millis(500));
        let rates: Vec<_> = new
            .iter()
            .map(|p| p.fault_detail.unwrap().per_sec)
            .collect();
        assert_eq!(rates, [Some(6.), Some(0.), None, None, None, None]);
        let decoded: ProcessTable =
            serde_json::from_slice(&serde_json::to_vec(&new).unwrap()).unwrap();
        assert_eq!(decoded, new);
        let mut gone = new.rows()[0].clone();
        gone.clear_live_measurements();
        assert_eq!(gone.fault_detail, Some(FaultDetail::new(Major, u64::MAX)));
    }

    #[test]
    fn lookup_by_key_never_matches_a_recycled_pid() {
        let table = ProcessTable::new(vec![row(7, 500, Reading::Value(1.0))]);
        assert!(table.get(&ProcessKey::new(7, 500)).is_some());
        assert!(table.get(&ProcessKey::new(7, 100)).is_none());
        assert_eq!(table.position(&ProcessKey::new(7, 500)), Some(0));
        assert_eq!(
            table.live_by_pid(Pid(7)).map(|r| r.key.start_time),
            Some(500)
        );
        assert!(table.live_by_pid(Pid(8)).is_none());
    }

    #[test]
    fn mutations_rebuild_the_index() {
        let mut table = ProcessTable::new(vec![row(1, 1, Reading::Value(1.0))]);
        assert!(table.get(&ProcessKey::new(2, 1)).is_none());
        table.push(row(2, 1, Reading::Value(1.0)));
        assert_eq!(table.position(&ProcessKey::new(2, 1)), Some(1));

        let previous = ProcessTable::new(vec![row(3, 1, Reading::Value(1.0))]);
        table.merge_exited(&previous, Instant::now(), Duration::from_secs(3));
        assert_eq!(table.position(&ProcessKey::new(3, 1)), Some(2));
        assert!(table.live_by_pid(Pid(3)).is_none());
    }

    #[test]
    fn duplicate_keys_resolve_to_the_first_row() {
        let mut second = row(4, 1, Reading::Value(9.0));
        second.name = "dup".into();
        let table = ProcessTable::new(vec![row(4, 1, Reading::Value(1.0)), second]);
        assert_eq!(table.position(&ProcessKey::new(4, 1)), Some(0));
    }

    #[test]
    fn equality_ignores_the_index() {
        let a = ProcessTable::new(vec![row(1, 1, Reading::Value(1.0))]);
        let b = a.clone();
        let _ = a.get(&ProcessKey::new(1, 1));
        assert_eq!(a, b);
        assert!(format!("{a:?}").contains("rows"));
    }

    #[test]
    fn top_by_cpu_ranks_values_only_with_pid_tiebreak() {
        let mut exited = row(1, 1, Reading::Value(99.0));
        exited.status = ProcessStatus::Exited;
        let table = ProcessTable::new(vec![
            row(30, 1, Reading::Value(5.0)),
            row(10, 1, Reading::Unavailable),
            row(20, 1, Reading::Value(12.5)),
            row(5, 1, Reading::Value(5.0)),
            row(40, 1, Reading::Unsupported),
            row(50, 1, Reading::Value(0.0)),
            exited,
        ]);
        let top: Vec<u32> = table.top_by_cpu(3).iter().map(|r| r.key.pid.0).collect();
        assert_eq!(top, vec![20, 5, 30]);
        let all: Vec<u32> = table.top_by_cpu(100).iter().map(|r| r.key.pid.0).collect();
        assert_eq!(all, vec![20, 5, 30, 50]);
        assert!(table.top_by_cpu(0).is_empty());
    }

    #[test]
    fn grouping_splits_apps_from_background() {
        let mut app = row(2, 1, Reading::Value(1.0));
        app.kind = ProcessKind::Application;
        let table = ProcessTable::new(vec![
            row(1, 1, Reading::Unavailable),
            app,
            row(3, 1, Reading::Unavailable),
        ]);
        let groups = table.grouped();
        assert_eq!(groups.applications.len(), 1);
        assert_eq!(groups.applications[0].key.pid, Pid(2));
        let bg: Vec<u32> = groups.background.iter().map(|r| r.key.pid.0).collect();
        assert_eq!(bg, vec![1, 3]);
    }

    #[test]
    fn vanished_processes_are_kept_briefly_as_exited() {
        let t0 = Instant::now();
        let keep = Duration::from_secs(3);
        let mut rows = vec![
            row(1, 1, Reading::Value(2.0)),
            row(2, 1, Reading::Value(40.0)),
        ];
        rows[1].memory = Reading::Value(1 << 20);
        rows[1].net_rx_bps = Reading::Value(10.0);
        rows[1].peak_memory = Reading::Value(1 << 21);
        rows[1].user = Reading::Value("lars".into());
        let previous = ProcessTable::new(rows);

        let mut now = ProcessTable::new(vec![row(1, 1, Reading::Value(3.0))]);
        now.merge_exited(&previous, t0, keep);
        assert_eq!(now.len(), 2);
        assert_eq!(now.live_count(), 1);
        let gone = now.get(&ProcessKey::new(2, 1)).cloned().unwrap();
        assert!(gone.is_exited());
        assert_eq!(gone.exited_at, Some(t0));
        assert!(gone.cpu_pct.is_unavailable() && gone.memory.is_unavailable());
        assert!(gone.net_rx_bps.is_unavailable());
        assert_eq!(gone.peak_memory, Reading::Value(1 << 21));
        assert_eq!(gone.user, Reading::Value("lars".into()));
        assert!(now.top_by_cpu(5).iter().all(|r| !r.is_exited()));
        assert!(now.live_by_pid(Pid(2)).is_none());

        // Still within the window: kept, with the original exit time.
        let mut later = ProcessTable::new(vec![row(1, 1, Reading::Value(3.0))]);
        later.merge_exited(&now, t0 + Duration::from_secs(2), keep);
        assert_eq!(
            later.get(&ProcessKey::new(2, 1)).and_then(|r| r.exited_at),
            Some(t0)
        );

        // Past the window: dropped.
        let mut much_later = ProcessTable::new(vec![row(1, 1, Reading::Value(3.0))]);
        much_later.merge_exited(&later, t0 + Duration::from_secs(3), keep);
        assert_eq!(much_later.len(), 1);
    }

    #[test]
    fn a_recycled_pid_does_not_hide_the_exit() {
        let t0 = Instant::now();
        let previous = ProcessTable::new(vec![row(9, 100, Reading::Value(1.0))]);
        let mut now = ProcessTable::new(vec![row(9, 200, Reading::Value(1.0))]);
        now.merge_exited(&previous, t0, Duration::from_secs(3));
        assert_eq!(now.len(), 2);
        assert!(now
            .get(&ProcessKey::new(9, 100))
            .is_some_and(|r| r.is_exited()));
        assert_eq!(now.live_by_pid(Pid(9)).map(|r| r.key.start_time), Some(200));
    }

    #[test]
    fn zero_retention_keeps_nothing() {
        let previous = ProcessTable::new(vec![row(1, 1, Reading::Value(1.0))]);
        let mut now = ProcessTable::default();
        now.merge_exited(&previous, Instant::now(), Duration::ZERO);
        assert!(now.is_empty());
    }

    #[test]
    fn carried_forward_keeps_rows_but_forgets_live_values() {
        let t0 = Instant::now();
        let keep = Duration::from_secs(3);
        let mut live = row(1, 1, Reading::Value(25.0));
        live.cpu_time = Reading::Value(Duration::from_secs(7));
        let fresh_at = t0 + Duration::from_secs(9);
        let mut fresh_exit = row(2, 1, Reading::Unavailable);
        fresh_exit.mark_exited(fresh_at);
        let mut stale_exit = row(3, 1, Reading::Unavailable);
        stale_exit.mark_exited(t0);
        let table = ProcessTable::new(vec![live, fresh_exit, stale_exit]);

        let carried = table.carried_forward(t0 + Duration::from_secs(10), keep);
        assert_eq!(carried.len(), 2);
        let kept = carried.get(&ProcessKey::new(1, 1)).cloned().unwrap();
        assert_eq!(kept.status, ProcessStatus::Running, "not marked exited");
        assert!(kept.cpu_pct.is_unavailable());
        assert_eq!(kept.cpu_time, Reading::Value(Duration::from_secs(7)));
        assert!(carried
            .get(&ProcessKey::new(2, 1))
            .is_some_and(|r| r.exited_at == Some(fresh_at)));
        assert!(carried.get(&ProcessKey::new(3, 1)).is_none());
    }
}
