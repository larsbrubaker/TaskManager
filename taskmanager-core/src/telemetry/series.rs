//! `SeriesId` and `HistoryStore`: which numbers get graphed, and their histories.
//!
//! Every graph in the app (Summary CPU trace, Performance device thumbnails, per-core
//! grids, sensor cards) draws one [`History`] looked up by [`SeriesId`]. The
//! [`TelemetryState`](super::TelemetryState) calls [`HistoryStore::record`] once per snapshot, which
//! pushes one sample into every series, so all histories stay aligned sample-for-sample:
//! - a series in the snapshot gets its reading (whatever variant it is);
//! - a series known before but absent now (disk unplugged, interface down) gets
//!   `Unavailable`: a gap, never a fake zero;
//! - a series seen for the first time is back-filled with `Unavailable` for every earlier
//!   sample, so its newest sample lines up with everyone else's.
//!
//! A series that has been absent long enough that its whole ring is gaps is dropped.

use std::collections::{BTreeMap, HashSet};

use super::history::{History, DEFAULT_HISTORY_CAPACITY};
use super::snapshot::{MemorySample, PageFaults, Snapshot};
use crate::reading::Reading;

/// One graphed quantity. Device-specific series carry the device id from the snapshot.
#[derive(
    Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub enum SeriesId {
    /// Percent.
    CpuTotal,
    /// Percent.
    CpuKernel,
    /// Percent, by logical CPU index.
    CpuCore(usize),
    /// Percent, by logical CPU index.
    CpuCoreKernel(usize),
    /// °C.
    CpuTemperature,
    /// Watts.
    CpuPower,
    /// Ready threads waiting for CPU time.
    CpuQueue,
    /// Running plus ready threads.
    CpuRunnable,
    IoBlocked,
    /// System load, keyed by averaging interval in minutes.
    LoadAverage(u8),
    /// Bytes (as f32: graph precision, not accounting precision).
    MemoryUsed,
    /// Percent.
    MemoryPressure,
    /// Time waiting for a processor or I/O, percent.
    CpuStall,
    IoStall,
    /// Virtual memory activity in pages per sample.
    SwapIn,
    SwapOut,
    Compress,
    Decompress,
    PageIn,
    PageOut,
    /// Page faults per sample. The subset depends on the source.
    Faults,
    CopyOnWrite,
    MajorFaults,
    /// Percent active time.
    DiskActive(String),
    /// Mean request duration in milliseconds.
    DiskResponse(String),
    DiskReadLatency(String),
    DiskWriteLatency(String),
    /// Requests outstanding at the sampling instant.
    DiskInFlight(String),
    /// Time-weighted queue depth, including fractional requests.
    DiskQueueDepth(String),
    /// Bytes per second.
    DiskRead(String),
    /// Bytes per second.
    DiskWrite(String),
    /// Completed operations per second, independently of request size.
    DiskReadIops(String),
    DiskWriteIops(String),
    /// Average bytes per completed request in this sample.
    DiskReadSize(String),
    DiskWriteSize(String),
    /// Driver errors and retries per second, by request direction.
    DiskReadErrors(String),
    DiskWriteErrors(String),
    DiskReadRetries(String),
    DiskWriteRetries(String),
    /// Bytes per second.
    NetRx(String),
    /// Bytes per second.
    NetTx(String),
    /// Packets per second, independent of the byte rate.
    NetRxPackets(String),
    NetTxPackets(String),
    /// Average bytes per packet in this sample.
    NetRxSize(String),
    NetTxSize(String),
    /// Local interface errors and discards per second, by direction.
    NetRxErrors(String),
    NetTxErrors(String),
    NetRxDrops(String),
    NetTxDrops(String),
    NetRxMulticast(String),
    NetTxMulticast(String),
    /// Percent.
    GpuUtil(String),
    /// Bytes in use. Separate dedicated and unified accounting across provider changes.
    GpuMemory(String),
    GpuDedicated(String),
    GpuShared(String),
    /// Percent.
    GpuRenderer(String),
    GpuTiler(String),
    GpuQueue(String, super::EngineClass),
    /// Percent.
    NpuActive(String),
    /// Watts.
    SystemPower,
    /// Maximum measured sensor temperature in °C, recomputed on each sample.
    Hotspot,
    /// In the sensor's own unit.
    Sensor(String),
    /// Compressor contents before compression and physical occupancy in bytes.
    CompressorOriginal,
    CompressorResident,
    Reactivated,
    Purged,
    Committed,
    CommitLimit,
    /// System peak since boot as observed at each sample, in bytes.
    CommitPeak,
    /// Resident bytes by backing type.
    Anonymous,
    FileBacked,
    ActiveBytes,
    InactiveBytes,
    CachedBytes,
    PurgeableBytes,
    FreeBytes,
    SpeculativeBytes,
    AppBytes,
    WiredBytes,
    ZeroFilled,
    TaggedResident,
    TaggedCompressed,
    ListAnonymous,
    ListFileBacked,
}

impl MemorySample {
    /// Keep full integer precision for live and replayed readouts. Convert
    /// only the chart histories to floating point.
    pub(crate) fn page_counts(&self) -> impl Iterator<Item = ([SeriesId; 2], [Reading<u64>; 2])> {
        use SeriesId as Id;
        let io = (self.page_ins.is_value() || self.page_outs.is_value())
            .then_some(([Id::PageIn, Id::PageOut], [self.page_ins, self.page_outs]));
        let faults = self.page_faults.map(|faults| match faults {
            PageFaults::CopyOnWrite(pair) => ([Id::Faults, Id::CopyOnWrite], pair),
            PageFaults::Major(pair) => ([Id::Faults, Id::MajorFaults], pair),
        });
        [
            io,
            faults,
            self.swap_pages
                .map(|pair| ([Id::SwapIn, Id::SwapOut], pair)),
            self.page_reuse
                .map(|pair| ([Id::Reactivated, Id::Purged], pair)),
            self.compressor_pages
                .map(|pair| ([Id::Compress, Id::Decompress], pair)),
        ]
        .into_iter()
        .flatten()
    }
}

/// Divide before history compression. Idle intervals have no mean.
pub(crate) fn mean_bytes(bytes: Reading<f64>, operations: Reading<f64>) -> Reading<u64> {
    bytes.and_then(|bytes| {
        operations.and_then(|ops| {
            if !bytes.is_finite() || bytes < 0. || !ops.is_finite() || ops <= 0. {
                return Reading::Unavailable;
            }
            let mean = (bytes / ops).round();
            (mean < u64::MAX as f64).then_some(mean as u64).into()
        })
    })
}

/// Every series a snapshot carries, with this sample's reading, in a stable order.
pub fn snapshot_series(s: &Snapshot) -> Vec<(SeriesId, Reading<f32>)> {
    let f64_to_f32 = |r: Reading<f64>| r.map(|v| v as f32);
    let mut out = vec![
        (SeriesId::CpuTotal, s.cpu.total_pct),
        (SeriesId::CpuKernel, s.cpu.kernel_pct),
        (SeriesId::CpuTemperature, s.cpu.temperature_c),
        (SeriesId::CpuPower, s.cpu.power_w),
        (SeriesId::MemoryUsed, s.memory.used.map(|b| b as f32)),
        (SeriesId::MemoryPressure, s.memory.pressure_pct),
        (SeriesId::SystemPower, s.power.system_w),
    ];
    if s.memory.app.is_value() || s.memory.wired.is_value() {
        out.push((SeriesId::AppBytes, s.memory.app.map(|n| n as f32)));
        out.push((SeriesId::WiredBytes, s.memory.wired.map(|n| n as f32)));
    }
    if let Some(purgeable) = s.memory.purgeable {
        out.push((SeriesId::PurgeableBytes, purgeable.map(|n| n as f32)));
    }
    if s.memory.purgeable.is_some() || s.memory.cached.is_value() {
        out.push((SeriesId::CachedBytes, s.memory.cached.map(|n| n as f32)));
    }
    if let Some(pool) = s.memory.free_pages {
        out.push((SeriesId::FreeBytes, pool.free.map(|n| n as f32)));
        out.push((
            SeriesId::SpeculativeBytes,
            pool.speculative.map(|n| n as f32),
        ));
    }
    if let Some(lists) = s.memory.page_lists {
        out.push((SeriesId::ActiveBytes, lists.active.map(|n| n as f32)));
        out.push((SeriesId::InactiveBytes, lists.inactive.map(|n| n as f32)));
    }
    if let Some(tagged) = s.memory.tagged_pages {
        out.push((SeriesId::TaggedResident, tagged.resident.map(|n| n as f32)));
        out.push((
            SeriesId::TaggedCompressed,
            tagged.compressed.map(|n| n as f32),
        ));
    }
    if let Some(backing) = s.memory.list_backing {
        out.push((SeriesId::ListAnonymous, backing.anonymous.map(|n| n as f32)));
        out.push((
            SeriesId::ListFileBacked,
            backing.file_backed.map(|n| n as f32),
        ));
    }
    if let Some(backing) = s.memory.backing {
        out.push((SeriesId::Anonymous, backing.anonymous.map(|n| n as f32)));
        out.push((SeriesId::FileBacked, backing.file_backed.map(|n| n as f32)));
    }
    if let Some(peak) = s.memory.commit_peak {
        out.push((SeriesId::CommitPeak, peak.map(|n| n as f32)));
    }
    if let Some(limit) = s.memory.commit_limit {
        out.push((SeriesId::CommitLimit, limit.map(|n| n as f32)));
    }
    if s.memory.commit_limit.is_some() || s.memory.committed.is_value() {
        out.push((SeriesId::Committed, s.memory.committed.map(|n| n as f32)));
    }
    if let Some(original) = s.memory.compressor_original {
        out.push((SeriesId::CompressorOriginal, original.map(|n| n as f32)));
    }
    if s.memory.compressor_original.is_some() || s.memory.compressed.is_value() {
        out.push((
            SeriesId::CompressorResident,
            s.memory.compressed.map(|n| n as f32),
        ));
    }
    if let Some(load) = s
        .load_average
        .filter(|values| values.iter().all(|v| v.is_finite() && *v >= 0.))
    {
        for (minutes, value) in [1, 5, 15].into_iter().zip(load) {
            out.push((SeriesId::LoadAverage(minutes), Reading::Value(value)));
        }
    }
    if let Some(n) = s.io_blocked {
        out.push((SeriesId::IoBlocked, n.map(|v| v as f32)));
    }
    if let Some(demand) = s.cpu_demand {
        use super::CpuDemand;
        let (id, n) = match demand {
            CpuDemand::Queued(n) => (SeriesId::CpuQueue, n),
            CpuDemand::Runnable(n) => (SeriesId::CpuRunnable, n),
        };
        out.push((id, n.map(|v| v as f32)));
    }
    for (id, stall) in [
        (SeriesId::CpuStall, s.cpu_stall),
        (SeriesId::IoStall, s.io_stall),
    ] {
        if let Some(stall) = stall {
            out.push((id, Reading::Value(stall.pct)));
        }
    }
    if let Some(count) = s.memory.zero_filled {
        out.push((SeriesId::ZeroFilled, count.map(|n| n as f32)));
    }
    for (ids, counts) in s.memory.page_counts() {
        out.extend(ids.into_iter().zip(counts.map(|r| r.map(|n| n as f32))));
    }
    for (i, core) in s.cpu.per_cpu.iter().enumerate() {
        out.push((SeriesId::CpuCore(i), core.util_pct));
        out.push((SeriesId::CpuCoreKernel(i), core.kernel_pct));
    }
    for d in &s.disks {
        if let Some([read, write]) = d.latency_ms {
            out.push((SeriesId::DiskReadLatency(d.id.clone()), read));
            out.push((SeriesId::DiskWriteLatency(d.id.clone()), write));
        }
        if let Some(n) = d.avg_queue.filter(|n| n.is_finite() && *n >= 0.) {
            out.push((SeriesId::DiskQueueDepth(d.id.clone()), Reading::Value(n)));
        }
        if let Some(n) = d.in_flight {
            out.push((
                SeriesId::DiskInFlight(d.id.clone()),
                Reading::Value(n as f32),
            ));
        }
        out.push((SeriesId::DiskActive(d.id.clone()), d.active_pct));
        out.push((SeriesId::DiskResponse(d.id.clone()), d.response_ms));
        out.push((SeriesId::DiskRead(d.id.clone()), f64_to_f32(d.read_bps)));
        out.push((SeriesId::DiskWrite(d.id.clone()), f64_to_f32(d.write_bps)));
        if let Some([reads, writes]) = d.iops {
            out.push((
                SeriesId::DiskReadSize(d.id.clone()),
                mean_bytes(d.read_bps, reads).map(|v| v as f32),
            ));
            out.push((
                SeriesId::DiskWriteSize(d.id.clone()),
                mean_bytes(d.write_bps, writes).map(|v| v as f32),
            ));
            out.push((SeriesId::DiskReadIops(d.id.clone()), f64_to_f32(reads)));
            out.push((SeriesId::DiskWriteIops(d.id.clone()), f64_to_f32(writes)));
        }
    }
    for n in &s.networks {
        out.push((SeriesId::NetRx(n.id.clone()), f64_to_f32(n.rx_bps)));
        out.push((SeriesId::NetTx(n.id.clone()), f64_to_f32(n.tx_bps)));
        if let Some(packets) = n.packets {
            let [rx, tx] = packets.per_second;
            out.push((
                SeriesId::NetRxSize(n.id.clone()),
                mean_bytes(n.rx_bps, rx).map(|v| v as f32),
            ));
            out.push((
                SeriesId::NetTxSize(n.id.clone()),
                mean_bytes(n.tx_bps, tx).map(|v| v as f32),
            ));
            out.push((SeriesId::NetRxPackets(n.id.clone()), f64_to_f32(rx)));
            out.push((SeriesId::NetTxPackets(n.id.clone()), f64_to_f32(tx)));
        }
    }
    for g in &s.gpus {
        out.push((SeriesId::GpuUtil(g.id.clone()), g.util_pct));
        let memory = if let Some(shared) = g.shared_used {
            out.push((SeriesId::GpuShared(g.id.clone()), shared.map(|n| n as f32)));
            SeriesId::GpuDedicated(g.id.clone())
        } else {
            SeriesId::GpuMemory(g.id.clone())
        };
        if !g.memory_used.is_unsupported() {
            out.push((memory, g.memory_used.map(|n| n as f32)));
        }
        for (&class, &value) in &g.queues {
            out.push((
                SeriesId::GpuQueue(g.id.clone(), class),
                Reading::Value(value),
            ));
        }
        if let Some(e) = &g.engines {
            out.push((SeriesId::GpuRenderer(g.id.clone()), e.renderer_pct));
            out.push((SeriesId::GpuTiler(g.id.clone()), e.tiler_pct));
        }
    }
    for n in &s.npus {
        out.push((SeriesId::NpuActive(n.id.clone()), n.active_pct));
    }
    if s.sensors
        .iter()
        .any(|sensor| sensor.kind == super::SensorKind::Temperature)
    {
        out.push((SeriesId::Hotspot, s.hotspot().map(|(_, c)| c).into()));
    }
    for sensor in &s.sensors {
        out.push((SeriesId::Sensor(sensor.id.clone()), sensor.value));
    }
    out
}

/// One [`History`] per series, all the same length.
#[derive(Clone, Debug, PartialEq)]
pub struct HistoryStore {
    capacity: usize,
    series: BTreeMap<SeriesId, History>,
    samples_recorded: u64,
    events: super::device_rates::DeviceRates,
}

impl Default for HistoryStore {
    fn default() -> Self {
        Self::new(DEFAULT_HISTORY_CAPACITY)
    }
}

pub(crate) type Columns = BTreeMap<SeriesId, (usize, Vec<Reading<f32>>)>;
impl HistoryStore {
    pub(super) fn window(
        columns: &Columns,
        end: usize,
        capacity: usize,
        latest: &Snapshot,
    ) -> Self {
        let mut result = Self::new(capacity);
        result.samples_recorded = end as u64;
        // A sequential replay step after a seek ingests the next frame live.
        // Seed its baseline from the raw counters at the selected frame.
        result.events.append(latest, &mut Vec::new());
        let start = end.saturating_sub(capacity);
        for (id, (first, values)) in columns {
            if *first >= end || first + values.len() <= start {
                continue;
            }
            let mut h = History::new(capacity);
            h.pad_unavailable(start.max(*first) as u64);
            for i in start.max(*first)..end {
                h.push(
                    values
                        .get(i - first)
                        .copied()
                        .unwrap_or(Reading::Unavailable),
                );
            }
            result.series.insert(id.clone(), h);
        }
        result
    }

    /// An empty store whose histories hold `capacity` samples each.
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            series: BTreeMap::new(),
            samples_recorded: 0,
            events: Default::default(),
        }
    }

    /// Push one sample from `snapshot` into every series (see the module docs). If a
    /// snapshot repeats a series id (two sensors with one id), the first wins.
    pub fn record(&mut self, snapshot: &Snapshot) {
        let capacity = self.capacity;
        let earlier = self.samples_recorded;
        let mut seen = HashSet::new();
        let mut points = snapshot_series(snapshot);
        self.events.append(snapshot, &mut points);
        for (id, reading) in points {
            if seen.contains(&id) {
                continue;
            }
            let history = self.series.entry(id.clone()).or_insert_with(|| {
                let mut h = History::new(capacity);
                h.pad_unavailable(earlier);
                h
            });
            history.push(reading);
            seen.insert(id);
        }
        for (id, history) in self.series.iter_mut() {
            if !seen.contains(id) {
                history.push(Reading::Unavailable);
            }
        }
        self.series.retain(|id, h| {
            seen.contains(id) || h.len() < h.capacity() || h.iter().any(|r| r.is_value())
        });
        self.samples_recorded += 1;
    }

    /// The history of one series.
    pub fn get(&self, id: &SeriesId) -> Option<&History> {
        self.series.get(id)
    }

    /// Every series held, in `SeriesId` order (CPU totals, then per-core, …, sensors).
    pub fn ids(&self) -> impl Iterator<Item = &SeriesId> {
        self.series.keys()
    }

    /// Series held.
    pub fn len(&self) -> usize {
        self.series.len()
    }

    /// Whether no series is held (nothing recorded yet).
    pub fn is_empty(&self) -> bool {
        self.series.is_empty()
    }

    /// Samples each history holds at most.
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// Snapshots recorded so far.
    pub fn samples_recorded(&self) -> u64 {
        self.samples_recorded
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telemetry::snapshot::{CoreSample, DiskSample, SensorKind, SensorSample};
    use web_time::Instant;

    fn snap(cpu: f32, disks: &[(&str, f64)]) -> Snapshot {
        let mut s = Snapshot::new(Instant::now());
        s.cpu.total_pct = Reading::Value(cpu);
        s.disks = disks
            .iter()
            .map(|(id, rate)| DiskSample {
                id: (*id).into(),
                read_bps: Reading::Value(*rate),
                ..DiskSample::default()
            })
            .collect();
        s
    }

    fn all(store: &HistoryStore, id: &SeriesId) -> Vec<Reading<f32>> {
        store
            .get(id)
            .map(|h| h.iter().collect())
            .unwrap_or_default()
    }

    #[test]
    fn transfer_sizes_keep_fractional_rates_and_leave_independent_gaps() {
        use crate::telemetry::{NetSample, PacketSample};
        use Reading::{Unavailable, Value};
        let mut s = snap(0., &[("d", 1024.)]);
        let mut store = HistoryStore::new(10);
        s.networks.push(NetSample {
            id: "n".into(),
            rx_bps: Value(375.),
            tx_bps: Value(0.),
            ..Default::default()
        });
        store.record(&s);
        let read = SeriesId::DiskReadSize("d".into());
        let rx = SeriesId::NetRxSize("n".into());
        assert!(store.get(&read).is_none() && store.get(&rx).is_none());
        for rate in [0.25, 0., -1., f64::NAN, 2.] {
            s.disks[0].iops = Some([Value(rate), Value(1.)]);
            s.networks[0].packets = Some(PacketSample {
                per_second: [Value(rate), Value(1.)],
                ..Default::default()
            });
            store.record(&s);
        }
        assert_eq!(
            all(&store, &read),
            [
                Unavailable,
                Value(4096.),
                Unavailable,
                Unavailable,
                Unavailable,
                Value(512.)
            ]
        );
        assert_eq!(
            all(&store, &rx),
            [
                Unavailable,
                Value(1500.),
                Unavailable,
                Unavailable,
                Unavailable,
                Value(188.)
            ]
        );
        assert_eq!(all(&store, &SeriesId::NetTxSize("n".into()))[1], Value(0.));
    }

    #[test]
    fn outstanding_requests_preserve_gaps_before_and_after_idle() {
        let mut s = snap(0., &[("disk", 0.)]);
        let mut history = HistoryStore::new(10);
        let id = SeriesId::DiskInFlight("disk".into());
        history.record(&s);
        assert!(history.get(&id).is_none());
        for n in [Some(7), Some(0), None] {
            s.disks[0].in_flight = n;
            history.record(&s);
        }
        assert_eq!(
            all(&history, &id),
            [
                Reading::Unavailable,
                Reading::Value(7.),
                Reading::Value(0.),
                Reading::Unavailable
            ]
        );
    }

    #[test]
    fn gpu_engines_preserve_gaps_and_old_traces() {
        use crate::telemetry::{GpuEngines, GpuSample};
        let mut s = snap(10., &[]);
        let legacy = serde_json::json!({"id":"card","util_pct":{"Value":48.0},"memory_used":"Unavailable","memory_total":"Unsupported"});
        let mut gpu: GpuSample = serde_json::from_value(legacy).expect("legacy GPU");
        assert_eq!(gpu.engines, None);
        let mut history = HistoryStore::new(10);
        s.gpus.push(gpu.clone());
        history.record(&s);
        gpu.engines = Some(GpuEngines {
            renderer_pct: Reading::Value(0.),
            tiler_pct: Reading::Value(35.),
        });
        gpu.memory_used = Reading::Value(1024);
        gpu.shared_used = Some(Reading::Value(0));
        s.gpus[0] = gpu;
        history.record(&s);
        s.gpus.clear();
        history.record(&s);
        for (id, n) in [
            (SeriesId::GpuDedicated("card".into()), 1024.),
            (SeriesId::GpuShared("card".into()), 0.),
            (SeriesId::GpuRenderer("card".into()), 0.),
            (SeriesId::GpuTiler("card".into()), 35.),
        ] {
            assert_eq!(
                all(&history, &id),
                vec![
                    Reading::Unavailable,
                    Reading::Value(n),
                    Reading::Unavailable
                ]
            );
        }
    }

    #[test]
    fn snapshot_lists_every_series() {
        let mut s = snap(10.0, &[("disk0", 5.0)]);
        s.cpu.per_cpu = vec![CoreSample::default(); 2];
        s.sensors.push(SensorSample {
            id: "fan0".into(),
            kind: SensorKind::Fan,
            value: Reading::Value(1200.0),
        });
        s.memory.used = Reading::Value(8 << 30);
        let ids: Vec<SeriesId> = snapshot_series(&s).into_iter().map(|(id, _)| id).collect();
        assert!(ids.contains(&SeriesId::CpuCore(1)));
        assert!(ids.contains(&SeriesId::CpuCoreKernel(0)));
        assert!(ids.contains(&SeriesId::DiskWrite("disk0".into())));
        assert!(ids.contains(&SeriesId::Sensor("fan0".into())));
        let mem = snapshot_series(&s)
            .into_iter()
            .find(|(id, _)| *id == SeriesId::MemoryUsed)
            .map(|(_, r)| r);
        assert_eq!(mem, Some(Reading::Value((8u64 << 30) as f32)));
    }

    #[test]
    fn ids_are_listed_in_order() {
        let mut store = HistoryStore::new(4);
        assert!(store.is_empty());
        store.record(&snap(1.0, &[("b", 1.0), ("a", 1.0)]));
        let ids: Vec<&SeriesId> = store.ids().collect();
        let mut sorted = ids.clone();
        sorted.sort();
        assert_eq!(ids, sorted);
        assert_eq!(ids.first(), Some(&&SeriesId::CpuTotal));
    }

    #[test]
    fn records_one_sample_per_series_per_snapshot() {
        let mut store = HistoryStore::new(10);
        store.record(&snap(10.0, &[]));
        store.record(&snap(20.0, &[]));
        assert_eq!(store.samples_recorded(), 2);
        assert_eq!(
            all(&store, &SeriesId::CpuTotal),
            vec![Reading::Value(10.0), Reading::Value(20.0)]
        );
        // Unmeasured scalars are recorded as the gaps they are.
        assert_eq!(
            all(&store, &SeriesId::CpuTemperature),
            vec![Reading::Unavailable; 2]
        );
        assert!(store
            .ids()
            .all(|id| store.get(id).map(History::len) == Some(2)));
    }

    #[test]
    fn a_vanished_device_leaves_a_gap_not_a_zero() {
        let mut store = HistoryStore::new(10);
        store.record(&snap(1.0, &[("usb", 100.0)]));
        store.record(&snap(1.0, &[]));
        store.record(&snap(1.0, &[("usb", 300.0)]));
        assert_eq!(
            all(&store, &SeriesId::DiskRead("usb".into())),
            vec![
                Reading::Value(100.0),
                Reading::Unavailable,
                Reading::Value(300.0)
            ]
        );
    }

    #[test]
    fn a_new_device_is_backfilled_to_align() {
        let mut store = HistoryStore::new(10);
        store.record(&snap(1.0, &[]));
        store.record(&snap(2.0, &[]));
        store.record(&snap(3.0, &[("disk1", 7.0)]));
        let disk = store
            .get(&SeriesId::DiskRead("disk1".into()))
            .cloned()
            .unwrap();
        let cpu = store.get(&SeriesId::CpuTotal).cloned().unwrap();
        assert_eq!(disk.len(), cpu.len());
        assert_eq!(disk.total_pushed(), cpu.total_pushed());
        assert_eq!(
            disk.iter().collect::<Vec<_>>(),
            vec![
                Reading::Unavailable,
                Reading::Unavailable,
                Reading::Value(7.0)
            ]
        );
    }

    #[test]
    fn backfill_beyond_capacity_keeps_bucket_alignment() {
        let mut store = HistoryStore::new(4);
        for i in 0..9 {
            store.record(&snap(i as f32, &[]));
        }
        store.record(&snap(9.0, &[("disk1", 1.0)]));
        let disk = store
            .get(&SeriesId::DiskRead("disk1".into()))
            .cloned()
            .unwrap();
        let cpu = store.get(&SeriesId::CpuTotal).cloned().unwrap();
        assert_eq!(disk.total_pushed(), cpu.total_pushed());
        assert_eq!(disk.len(), 4);
        assert_eq!(disk.compressed(4, 2).len(), cpu.compressed(4, 2).len());
    }

    #[test]
    fn long_gone_devices_are_dropped() {
        let mut store = HistoryStore::new(3);
        store.record(&snap(1.0, &[("usb", 1.0)]));
        for _ in 0..2 {
            store.record(&snap(1.0, &[]));
            assert!(store.get(&SeriesId::DiskRead("usb".into())).is_some());
        }
        // Its last value has now scrolled out of the ring: nothing left but gaps.
        store.record(&snap(1.0, &[]));
        assert!(store.get(&SeriesId::DiskRead("usb".into())).is_none());
        // Present-but-unmeasured series are never dropped.
        assert!(store.get(&SeriesId::CpuTemperature).is_some());
    }

    #[test]
    fn duplicate_ids_record_the_first() {
        let mut store = HistoryStore::new(3);
        let mut s = snap(1.0, &[("d", 1.0), ("d", 2.0)]);
        s.disks[1].active_pct = Reading::Value(50.0);
        store.record(&s);
        assert_eq!(
            all(&store, &SeriesId::DiskRead("d".into())),
            vec![Reading::Value(1.0)]
        );
    }
}
