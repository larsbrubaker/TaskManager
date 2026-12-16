//! `Snapshot`: one sample of the whole machine (PLAN §4.2).
//!
//! A [`TelemetryProvider`](crate::platform::TelemetryProvider) produces one `Snapshot` per
//! sampler tick: system CPU totals and per-CPU load, memory composition, per-disk and
//! per-NIC rates, GPU/NPU activity, power and thermals, sensors and the process table.
//! The provider computes rates and deltas itself (it owns the previous counters); the
//! [`SampleProducer`](super::SampleProducer) stamps the generation number and the
//! provider's health, and the [`TelemetryState`](super::TelemetryState) records it into
//! the [`HistoryStore`](super::HistoryStore). Snapshots are immutable once produced and
//! cross from the sampling thread to the UI as `Arc<Snapshot>`.
//!
//! Every measured field is a [`Reading`], and every sub-struct's `Default` is "nothing
//! measured" (`Unavailable` everywhere, empty device lists), so a provider fills in only
//! what it actually measured. Device lists are keyed by a stable `id` that matches the
//! corresponding entry in [`MachineInfo`](super::MachineInfo).

use std::time::Duration;

use web_time::Instant;

use crate::platform::ProviderHealth;
use crate::process::ProcessTable;
use crate::reading::Reading;

/// Instantaneous scheduler counts. Only Runnable includes executing threads.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq)]
pub enum CpuDemand {
    Queued(Reading<u32>),
    Runnable(Reading<u32>),
}

/// One sample of the whole machine.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub struct Snapshot {
    /// Monotonic sample number, assigned by the [`SampleProducer`](super::SampleProducer)
    /// (the first snapshot is generation 1; providers leave it 0).
    pub generation: u64,
    /// When the sample was taken.
    #[serde(skip, default = "Instant::now")]
    pub taken_at: Instant,
    /// Time since the provider's previous sample (the window its rates cover); zero for
    /// the first sample, whose rates are `Unavailable`.
    pub elapsed: Duration,
    pub cpu: CpuSample,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpu_demand: Option<CpuDemand>,
    /// Tasks currently waiting for I/O completion, independent of CPU demand.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub io_blocked: Option<Reading<u32>>,
    /// System load averages over 1, 5 and 15 minutes, in that order.
    /// These are levels, independent of CPU percentages and queue depth.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub load_average: Option<[f32; 3]>,
    pub memory: MemorySample,
    /// Time waiting for CPU or I/O. Older recordings have neither field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpu_stall: Option<Stall>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub io_stall: Option<Stall>,
    pub disks: Vec<DiskSample>,
    pub networks: Vec<NetSample>,
    pub gpus: Vec<GpuSample>,
    pub npus: Vec<NpuSample>,
    pub power: PowerSample,
    pub sensors: Vec<SensorSample>,
    /// The process list. A provider whose listing failed returns `Unavailable`; the
    /// producer then substitutes the last known table with its live measurements
    /// `Unavailable` (see `ProcessTable::carried_forward`), so after the producer this is
    /// `Value` whenever any listing has ever succeeded.
    pub processes: Reading<ProcessTable>,
    /// Stamped by the producer before replacing a failed listing with retained rows.
    pub process_count: Reading<usize>,
    /// Threads across all processes.
    pub thread_count: Reading<u64>,
    /// Time since the machine booted.
    pub uptime: Reading<Duration>,
    /// The provider's health as of this sample, stamped by the producer (providers leave
    /// it at the default).
    pub health: ProviderHealth,
}

impl Snapshot {
    /// An empty snapshot taken at `taken_at`: nothing measured, no devices, no processes.
    /// Providers start from this and fill in what they measured.
    pub fn new(taken_at: Instant) -> Self {
        Self {
            generation: 0,
            taken_at,
            elapsed: Duration::ZERO,
            cpu: CpuSample::default(),
            cpu_demand: None,
            io_blocked: None,
            load_average: None,
            memory: MemorySample::default(),
            cpu_stall: None,
            io_stall: None,
            disks: Vec::new(),
            networks: Vec::new(),
            gpus: Vec::new(),
            npus: Vec::new(),
            power: PowerSample::default(),
            sensors: Vec::new(),
            processes: Reading::Unavailable,
            process_count: Reading::Unavailable,
            thread_count: Reading::Unavailable,
            uptime: Reading::Unavailable,
            health: ProviderHealth::Healthy,
        }
    }

    /// The disk sample with this id.
    pub fn disk(&self, id: &str) -> Option<&DiskSample> {
        self.disks.iter().find(|d| d.id == id)
    }

    /// The network interface sample with this id.
    pub fn network(&self, id: &str) -> Option<&NetSample> {
        self.networks.iter().find(|n| n.id == id)
    }

    /// The GPU sample with this id.
    pub fn gpu(&self, id: &str) -> Option<&GpuSample> {
        self.gpus.iter().find(|g| g.id == id)
    }

    /// The NPU sample with this id.
    pub fn npu(&self, id: &str) -> Option<&NpuSample> {
        self.npus.iter().find(|n| n.id == id)
    }

    /// Highest finite temperature at this instant. Keep the sensor identity
    /// with the reading so the label and trace always refer to the same source.
    pub fn hotspot(&self) -> Option<(&str, f32)> {
        self.sensors
            .iter()
            .filter(|s| s.kind == SensorKind::Temperature)
            .filter_map(|s| {
                let value = s.value.into_value().filter(|t| t.is_finite())?;
                Some((s.id.as_str(), value))
            })
            .max_by(|a, b| a.1.total_cmp(&b.1).then_with(|| b.0.cmp(a.0)))
    }

    /// The sensor sample with this id.
    pub fn sensor(&self, id: &str) -> Option<&SensorSample> {
        self.sensors.iter().find(|s| s.id == id)
    }
}

/// Whole-CPU load, clocks and per-logical-CPU load.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, Default, PartialEq)]
pub struct CpuSample {
    /// Utilisation across all logical CPUs, 0–100.
    pub total_pct: Reading<f32>,
    /// Time spent in the kernel across all logical CPUs, 0–100 (part of `total_pct`).
    pub kernel_pct: Reading<f32>,
    /// Current (average) clock.
    pub frequency_mhz: Reading<f32>,
    /// Package / die temperature.
    pub temperature_c: Reading<f32>,
    /// Package power.
    pub power_w: Reading<f32>,
    /// One entry per logical CPU, indexed like `CpuInfo::core_classes` indices.
    pub per_cpu: Vec<CoreSample>,
}

/// One logical CPU's load.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub struct CoreSample {
    /// Utilisation, 0–100.
    pub util_pct: Reading<f32>,
    /// Kernel time, 0–100 (part of `util_pct`).
    pub kernel_pct: Reading<f32>,
}

/// Share of time with at least one task waiting, and the severity at
/// capture time. A full stall can be critical even at a low percentage.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Stall {
    pub pct: f32,
    pub level: PressureLevel,
}

/// Severity in ascending order, so the dashboard can show the worst resource.
#[derive(
    serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord,
)]
pub enum PressureLevel {
    Normal,
    Elevated,
    Critical,
}

/// Events since the previous sample. Each pair holds the total and one
/// subset, tagged so recordings retain the distinction across platforms.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq)]
pub enum PageFaults {
    CopyOnWrite([Reading<u64>; 2]),
    Major([Reading<u64>; 2]),
}

/// Resident bytes classified by backing, before purgeable pages are
/// reassigned from anonymous memory to cache in the app memory summary.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub struct PageBacking {
    pub anonymous: Reading<u64>,
    pub file_backed: Reading<u64>,
}

/// Resident bytes on the OS active and inactive lists. These overlap the
/// page backing classification. Neither list measures free memory.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub struct PageLists {
    pub active: Reading<u64>,
    pub inactive: Reading<u64>,
}

/// Bytes covered by tagged pages. Compressed pages are counted at
/// their original size, excluding the separate storage for memory tags.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub struct TaggedPages {
    pub resident: Reading<u64>,
    pub compressed: Reading<u64>,
}

/// Disjoint parts of the Mach free count, in bytes.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub struct FreePages {
    pub free: Reading<u64>,
    pub speculative: Reading<u64>,
}

/// Memory composition. Sizes are bytes.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, Default, PartialEq)]
pub struct MemorySample {
    pub total: Reading<u64>,
    pub used: Reading<u64>,
    pub available: Reading<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backing: Option<PageBacking>,
    /// Linux active and inactive lists only. Excludes unevictable pages.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub list_backing: Option<PageBacking>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tagged_pages: Option<TaggedPages>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page_lists: Option<PageLists>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub free_pages: Option<FreePages>,
    /// File cache, including purgeable anonymous pages on macOS.
    pub cached: Reading<u64>,
    /// Resident purgeable bytes already counted in cached memory.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub purgeable: Option<Reading<u64>>,
    /// Physical bytes occupied by the memory compressor or zswap pool.
    pub compressed: Reading<u64>,
    /// Original bytes represented by the compressor (Mach) or zswap.
    /// Includes pages the OS may have swapped out. The difference from
    /// physical occupancy cannot be interpreted as available RAM.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compressor_original: Option<Reading<u64>>,
    /// Wired / non-paged.
    pub wired: Reading<u64>,
    /// Committed (Windows commit charge, Linux `Committed_AS`).
    pub committed: Reading<u64>,
    /// Current system commit limit in bytes. Linux can overcommit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit_limit: Option<Reading<u64>>,
    /// Highest simultaneous commit charge since boot, when reported.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit_peak: Option<Reading<u64>>,
    /// App memory (macOS anonymous pages).
    pub app: Reading<u64>,
    pub swap_used: Reading<u64>,
    pub swap_total: Reading<u64>,
    /// Memory pressure, 0–100.
    pub pressure_pct: Reading<f32>,
    pub pressure_level: Reading<PressureLevel>,
    /// Pages read in from backing store since the previous sample.
    pub page_ins: Reading<u64>,
    /// Pages written out to backing store since the previous sample.
    pub page_outs: Reading<u64>,
    /// Pages swapped [in, out] since the previous sample, if tracked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub swap_pages: Option<[Reading<u64>; 2]>,
    /// Pages [compressed, decompressed] since the previous sample.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compressor_pages: Option<[Reading<u64>; 2]>,
    /// Pages zero filled by Mach since the previous sample.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zero_filled: Option<Reading<u64>>,
    /// Mach pages [reactivated, purged] since the previous sample.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page_reuse: Option<[Reading<u64>; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page_faults: Option<PageFaults>,
}

/// One physical disk's activity.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, Default, PartialEq)]
pub struct DiskSample {
    /// Matches `DiskInfo::id`.
    pub id: String,
    /// Bytes per second.
    pub read_bps: Reading<f64>,
    /// Bytes per second.
    pub write_bps: Reading<f64>,
    /// Active time, 0–100.
    pub active_pct: Reading<f32>,
    /// Average response time in milliseconds.
    pub response_ms: Reading<f32>,
    /// Mean duration of completed [read, write] requests this interval, in ms.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latency_ms: Option<[Reading<f32>; 2]>,
    /// Outstanding requests at sample time. A gauge, available before any rate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub in_flight: Option<u64>,
    /// Time-weighted outstanding requests over the sample interval.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avg_queue: Option<f32>,
    /// Completed operations per second [read, write] when the driver exposes counts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub iops: Option<[Reading<f64>; 2]>,
    /// Completed [read, write] requests since the device counters last reset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operations: Option<[Reading<u64>; 2]>,
    /// Cumulative driver totals [read, write]. Older recordings omit these.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub errors: Option<[Reading<u64>; 2]>,
    /// Cumulative driver retries [read, write], distinct from errors.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retries: Option<[Reading<u64>; 2]>,
    /// Bytes read since boot.
    pub total_read: Reading<u64>,
    /// Bytes written since boot.
    pub total_written: Reading<u64>,
}

/// One network interface's throughput.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, Default, PartialEq)]
pub struct NetSample {
    /// Matches `NetInfo::id`.
    pub id: String,
    /// Bytes per second received.
    pub rx_bps: Reading<f64>,
    /// Bytes per second sent.
    pub tx_bps: Reading<f64>,
    /// Bytes received since the interface came up.
    pub total_rx: Reading<u64>,
    /// Bytes sent since the interface came up.
    pub total_tx: Reading<u64>,
    /// Older traces have only byte counters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub packets: Option<PacketSample>,
}

/// Interface counters ordered by direction [receive, send]. Errors are
/// cumulative driver counts, not a measure of end-to-end packet loss.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub struct PacketSample {
    pub per_second: [Reading<f64>; 2],
    pub totals: [Reading<u64>; 2],
    pub errors: [Reading<u64>; 2],
    /// Cumulative local discards. Recordings predating this counter have no reading.
    #[serde(default)]
    pub drops: [Reading<u64>; 2],
    /// Cumulative multicast packets [receive, send] where exposed by the driver.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub multicast: Option<[Reading<u64>; 2]>,
}

/// Independent engine percentages. Neither can stand in for whole-device load.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, Default, PartialEq)]
pub struct GpuEngines {
    pub renderer_pct: Reading<f32>,
    pub tiler_pct: Reading<f32>,
}

/// Engine categories exposed by graphics drivers. One graph per category
/// keeps the history bounded even when processes and queue counts change.
#[derive(
    serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash,
)]
pub enum EngineClass {
    Graphics,
    Compute,
    Copy,
    Decode,
    Encode,
    Video,
    Other,
}
impl EngineClass {
    pub(crate) fn is_media(self) -> bool {
        matches!(self, Self::Decode | Self::Encode | Self::Video)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Graphics => "3D",
            Self::Compute => "Compute",
            Self::Copy => "Copy",
            Self::Decode => "Video decode",
            Self::Encode => "Video encode",
            Self::Video => "Video processing",
            Self::Other => "Other",
        }
    }
}

/// One GPU's activity.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, Default, PartialEq)]
pub struct GpuSample {
    /// Matches `GpuInfo::id`.
    pub id: String,
    /// Utilisation, 0–100.
    pub util_pct: Reading<f32>,
    /// Absent for older traces and devices without these engine counters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub engines: Option<GpuEngines>,
    /// Busiest measured engine in each class, in percent.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub queues: std::collections::BTreeMap<EngineClass, f32>,
    /// When the driver accounts for shared memory separately, memory_used
    /// and memory_total below refer to dedicated memory only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shared_used: Option<Reading<u64>>,
    /// Maximum system memory the adapter may share, in bytes. Distinct
    /// from dedicated memory and from the current driver allocation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shared_limit: Option<u64>,
    /// Bytes of GPU memory in use.
    pub memory_used: Reading<u64>,
    /// Bytes of GPU memory available to it (dedicated, or the unified-memory budget).
    pub memory_total: Reading<u64>,
}

/// One NPU's activity.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, Default, PartialEq)]
pub struct NpuSample {
    /// Matches `NpuInfo::id`.
    pub id: String,
    /// Active residency, 0–100.
    pub active_pct: Reading<f32>,
}

/// Where the machine is drawing power from.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PowerSource {
    Ac,
    Battery,
}

/// The OS's thermal state.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ThermalState {
    Nominal,
    Fair,
    Serious,
    Critical,
}

/// Machine-wide power and thermal state.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, Default, PartialEq)]
pub struct PowerSample {
    /// Whole-system power draw.
    pub system_w: Reading<f32>,
    pub source: Reading<PowerSource>,
    /// Battery charge, 0–100 (`Unsupported` without a battery).
    pub battery_pct: Reading<f32>,
    pub thermal_state: Reading<ThermalState>,
    /// Whether OS energy saving is active, absent on older traces.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub low_power_mode: Option<bool>,
}

/// What a sensor measures (and so its unit).
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SensorKind {
    /// Degrees Celsius.
    Temperature,
    /// Watts.
    Power,
    /// Megahertz.
    Clock,
    /// Percent, 0–100.
    Utilization,
    /// Percentage of an interval spent in a named set of hardware states.
    Residency,
    /// Revolutions per minute.
    Fan,
    /// Volts.
    Voltage,
}

/// One hardware sensor reading.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub struct SensorSample {
    /// Stable id, unique across the machine (e.g. `"cpu/die"`).
    pub id: String,
    pub kind: SensorKind,
    /// In the unit `kind` implies.
    pub value: Reading<f32>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_snapshot_measured_nothing() {
        let s = Snapshot::new(Instant::now());
        assert_eq!(s.generation, 0);
        assert!(s.cpu.total_pct.is_unavailable());
        assert!(s.memory.total.is_unavailable());
        assert!(s.memory.pressure_level.is_unavailable());
        assert!(s.power.source.is_unavailable());
        assert!(s.uptime.is_unavailable());
        assert!(s.disks.is_empty() && s.processes.is_unavailable());
        assert_eq!(s.health, ProviderHealth::Healthy);
    }

    #[test]
    fn network_traces_distinguish_absent_counters_from_idle_links() {
        let mut net = NetSample::default();
        let old = serde_json::to_value(&net).unwrap();
        assert!(old.get("packets").is_none());
        assert_eq!(serde_json::from_value::<NetSample>(old).unwrap(), net);
        net.packets = Some(PacketSample {
            per_second: [Reading::Value(0.), Reading::Unavailable],
            totals: [Reading::Value(123), Reading::Value(456)],
            errors: [Reading::Unavailable, Reading::Value(0)],
            multicast: Some([Reading::Value(u64::MAX), Reading::Unavailable]),
            drops: [Reading::Value(0), Reading::Value(u64::MAX)],
        });
        let json = serde_json::to_value(&net).unwrap();
        assert_eq!(
            serde_json::from_value::<NetSample>(json.clone()).unwrap(),
            net
        );
        let mut previous = json;
        previous["packets"]
            .as_object_mut()
            .unwrap()
            .remove("multicast");
        previous["packets"].as_object_mut().unwrap().remove("drops");
        let packets = serde_json::from_value::<NetSample>(previous)
            .unwrap()
            .packets
            .unwrap();
        assert_eq!(packets.multicast, None);
        assert_eq!(packets.drops, [Reading::Unavailable; 2]);
        assert_eq!(packets.errors, [Reading::Unavailable, Reading::Value(0)]);
    }

    #[test]
    fn disk_operations_round_trip_and_old_traces_keep_missing_counters() {
        let mut disk = DiskSample::default();
        let old = serde_json::to_value(&disk).unwrap();
        assert!(old.get("iops").is_none() && old.get("operations").is_none());
        assert!(old.get("errors").is_none() && old.get("retries").is_none());
        assert_eq!(serde_json::from_value::<DiskSample>(old).unwrap(), disk);
        assert_eq!(disk.in_flight, None);
        assert_eq!(disk.latency_ms, None);
        disk.latency_ms = Some([Reading::Value(0.125), Reading::Unavailable]);
        assert_eq!(disk.avg_queue, None);
        disk.avg_queue = Some(1.25);
        disk.in_flight = Some(0);
        disk.operations = Some([Reading::Value((1 << 54) + 1), Reading::Unavailable]);
        disk.iops = Some([Reading::Value(0.), Reading::Unavailable]);
        let data = serde_json::to_value(&disk).unwrap();
        assert_eq!(serde_json::from_value::<DiskSample>(data).unwrap(), disk);
    }

    #[test]
    fn devices_are_found_by_id() {
        let mut s = Snapshot::new(Instant::now());
        s.disks.push(DiskSample {
            id: "disk0".into(),
            read_bps: Reading::Value(1.0),
            ..DiskSample::default()
        });
        s.networks.push(NetSample {
            id: "en0".into(),
            ..NetSample::default()
        });
        s.sensors.push(SensorSample {
            id: "cpu/die".into(),
            kind: SensorKind::Temperature,
            value: Reading::Value(51.0),
        });
        assert_eq!(
            s.disk("disk0").map(|d| d.read_bps),
            Some(Reading::Value(1.0))
        );
        assert!(s.disk("disk1").is_none());
        assert!(s.network("en0").is_some());
        assert!(s.gpu("gpu0").is_none() && s.npu("ane0").is_none());
        assert_eq!(
            s.sensor("cpu/die").map(|x| x.value),
            Some(Reading::Value(51.0))
        );
    }
}
