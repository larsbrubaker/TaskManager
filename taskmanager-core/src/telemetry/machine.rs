//! `MachineInfo`: the static facts about the machine (PLAN §4.2, §5.2, §5.9).
//!
//! Read once from the [`TelemetryProvider`](crate::platform::TelemetryProvider) when the
//! [`Sampler`](super::Sampler) starts and again on request (a disk or interface was
//! added). Snapshots refer to devices by the `id`s listed here. Anything the platform may
//! not be able to tell us is a [`Reading`].
//!
//! Also derives the [`ProcessorBrand`] (which names the Processor page "Apple Silicon" or
//! "Processor") from the CPU vendor and brand text, so the core never needs `cfg`.

use crate::page::ProcessorBrand;
use crate::reading::Reading;

/// A named channel in the machine inventory, keyed like its per-tick SensorSample.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct SensorInfo {
    pub id: String,
    pub name: String,
    pub kind: super::SensorKind,
}

/// Static facts about the machine.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, Default, PartialEq)]
pub struct MachineInfo {
    /// Host name.
    pub machine_name: Reading<String>,
    /// Hardware model ("MacBook Pro (14-inch, 2024)", DMI product name, …).
    pub model: Reading<String>,
    /// "macOS", "Windows 11 Pro", "Ubuntu", …
    pub os_name: Reading<String>,
    pub os_version: Reading<String>,
    pub cpu: CpuInfo,
    pub memory: MemoryInfo,
    pub disks: Vec<DiskInfo>,
    pub networks: Vec<NetInfo>,
    pub gpus: Vec<GpuInfo>,
    pub npus: Vec<NpuInfo>,
    pub sensors: Vec<SensorInfo>,
    /// The address of the interface carrying the default route.
    pub primary_ip: Reading<String>,
}

impl MachineInfo {
    /// The processor brand for page naming.
    pub fn processor_brand(&self) -> ProcessorBrand {
        self.cpu.processor_brand()
    }

    pub fn sensor(&self, id: &str) -> Option<&SensorInfo> {
        self.sensors.iter().find(|sensor| sensor.id == id)
    }

    /// The disk with this id.
    pub fn disk(&self, id: &str) -> Option<&DiskInfo> {
        self.disks.iter().find(|d| d.id == id)
    }

    /// The network interface with this id.
    pub fn network(&self, id: &str) -> Option<&NetInfo> {
        self.networks.iter().find(|n| n.id == id)
    }

    /// Summary, Performance and the Settings picker share the primary adapter.
    pub(crate) fn ordered_networks(&self) -> Vec<&NetInfo> {
        let mut nets: Vec<_> = self.networks.iter().collect();
        nets.sort_by_key(|n| {
            (
                !self
                    .primary_ip
                    .value()
                    .is_some_and(|ip| n.ipv4.contains(ip) || n.ipv6.contains(ip)),
                n.kind == NetKind::Loopback,
                n.ipv4.is_empty() && n.ipv6.is_empty(),
            )
        });
        nets
    }

    /// The disk holding the OS, if known.
    pub fn system_disk(&self) -> Option<&DiskInfo> {
        self.disks.iter().find(|d| d.is_system)
    }
}

/// Equal-sized caches belonging to one processor class at a single level.
/// L1 combines the instruction and data caches of each physical core.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub struct CacheGroup {
    pub class: String,
    pub count: u64,
    pub bytes: u64,
}

impl CacheGroup {
    pub fn new(class: impl Into<String>, count: u64, bytes: u64) -> Self {
        Self {
            class: class.into(),
            count,
            bytes,
        }
    }

    pub fn total(groups: &[Self]) -> Reading<u64> {
        groups
            .iter()
            .try_fold(0u64, |total, group| {
                let bytes = group.count.checked_mul(group.bytes)?;
                total.checked_add(bytes).filter(|_| bytes > 0)
            })
            .filter(|n| *n > 0)
            .into()
    }
}

/// The processor.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, Default, PartialEq)]
pub struct CpuInfo {
    /// Marketing name, or vendor and architecture when Linux omits the model.
    pub brand: Reading<String>,
    /// Vendor id ("Apple", "GenuineIntel", "AuthenticAMD").
    pub vendor: Reading<String>,
    pub physical_cores: Reading<usize>,
    /// Logical processors; `Snapshot::cpu.per_cpu` has this many entries.
    pub logical_cores: usize,
    pub sockets: Reading<usize>,
    /// Core classes (Performance / Efficiency, …); empty when the CPU has a single class
    /// or the platform cannot tell.
    pub core_classes: Vec<CoreClass>,
    /// NUMA node ID at each logical sample index. Empty for older recordings
    /// and hosts without a complete CPU-to-node mapping.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub numa_nodes: Vec<u32>,
    pub base_mhz: Reading<f32>,
    /// Frequency policy at inventory time. Distinct values are joined only
    /// when every logical processor reports the corresponding field.
    #[serde(default, skip_serializing_if = "Reading::is_unavailable")]
    pub frequency_driver: Reading<String>,
    #[serde(default, skip_serializing_if = "Reading::is_unavailable")]
    pub governor: Reading<String>,
    #[serde(default, skip_serializing_if = "Reading::is_unavailable")]
    pub power_preference: Reading<String>,
    /// Cache sizes in bytes (total across the package).
    pub l1: Reading<u64>,
    pub l2: Reading<u64>,
    pub l3: Reading<u64>,
    /// Optional breakdowns. Older captures have only package totals.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub l1_groups: Vec<CacheGroup>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub l2_groups: Vec<CacheGroup>,
    /// "Enabled", "Disabled", "VT-x", …
    pub virtualization: Reading<String>,
    /// Whether this OS is running in a virtual machine.
    pub is_vm: Reading<bool>,
}

impl CpuInfo {
    /// Keep host hypervisor capability separate from guest detection.
    pub const APPLE_HV_SUPPORTED: &'static str = "Apple Hypervisor supported";
    pub const APPLE_HV_UNSUPPORTED: &'static str = "Apple Hypervisor unsupported";

    /// Positive firmware feature report. A missing feature flag cannot
    /// distinguish disabled firmware from an OS that masks the feature.
    pub const FIRMWARE_VIRTUALIZATION: &'static str = "Enabled in firmware";
    /// Skip grouping work on the common single-node path.
    pub fn numa_count(&self) -> usize {
        if self.numa_nodes.is_empty() || self.numa_nodes.len() != self.logical_cores {
            return 0;
        }
        if self.numa_nodes.iter().all(|&n| n == self.numa_nodes[0]) {
            return 1;
        }
        self.numa_nodes
            .iter()
            .collect::<std::collections::BTreeSet<_>>()
            .len()
    }

    /// Group by the OS node number, which need not be contiguous.
    pub fn numa_groups(&self) -> std::collections::BTreeMap<u32, Vec<usize>> {
        let mut groups = std::collections::BTreeMap::<u32, Vec<usize>>::new();
        if self.numa_nodes.len() == self.logical_cores {
            for (index, &node) in self.numa_nodes.iter().enumerate() {
                groups.entry(node).or_default().push(index);
            }
        }
        groups
    }

    /// The processor brand for page naming (generic when neither text is known).
    pub fn processor_brand(&self) -> ProcessorBrand {
        let vendor = self.vendor.value().map_or("", String::as_str);
        let brand = self.brand.value().map_or("", String::as_str);
        processor_brand(vendor, brand)
    }
}

/// A group of logical CPUs of one kind.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct CoreClass {
    /// "Performance", "Efficiency" or "Super".
    pub name: String,
    /// Indices into `Snapshot::cpu.per_cpu`.
    pub logical_indices: Vec<usize>,
}

/// Installed memory.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, Default, PartialEq)]
pub struct MemoryInfo {
    /// Bytes of physical memory.
    pub total: Reading<u64>,
    /// "LPDDR5", "DDR4", …
    pub kind: Reading<String>,
    /// Transfer rate in MT/s.
    pub speed_mts: Reading<u32>,
    /// "SODIMM", "DIMM", "On package", …
    pub form_factor: Reading<String>,
    pub slots_used: Reading<u32>,
    pub slots_total: Reading<u32>,
}

impl MemoryInfo {
    /// Use a fraction only for internally consistent socket counts.
    pub(crate) fn occupancy(&self) -> Option<(u32, u32)> {
        let used = self.slots_used.into_value()?;
        let total = self.slots_total.into_value()?;
        (total > 0 && used <= total).then_some((used, total))
    }
}

/// What kind of storage a disk is.
#[derive(
    serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, Hash,
)]
pub enum DiskKind {
    Ssd,
    Hdd,
    Virtual,
    #[default]
    Unknown,
}

/// One physical disk.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, Default, PartialEq)]
pub struct DiskInfo {
    /// Stable id ("disk0", "nvme0n1", "PhysicalDrive0"); `DiskSample::id` matches.
    pub id: String,
    /// Display name ("Macintosh HD", "Disk 0 (C:)").
    pub name: String,
    /// Device model ("APPLE SSD AP1024Z").
    pub model: Reading<String>,
    pub kind: DiskKind,
    /// Bytes.
    pub capacity: Reading<u64>,
    /// Logical device block in bytes, independent of filesystem allocation size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub block_bytes: Option<u32>,
    /// Whether the OS boots from this disk.
    pub is_system: bool,
}

impl DiskInfo {
    pub fn block_size(&self) -> Option<u32> {
        self.block_bytes.filter(|&n| n != 0 && n != u32::MAX)
    }
}

/// What kind of link a network interface is.
#[derive(
    serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, Hash,
)]
pub enum NetKind {
    Ethernet,
    WiFi,
    Loopback,
    Virtual,
    #[default]
    Other,
}

/// One network interface.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, Default, PartialEq)]
pub struct NetInfo {
    /// Stable id ("en0", "eth0", the adapter GUID); `NetSample::id` matches.
    pub id: String,
    /// Display name ("Wi-Fi", "Ethernet").
    pub name: String,
    pub kind: NetKind,
    /// Hardware address, "aa:bb:cc:dd:ee:ff".
    pub mac: Reading<String>,
    /// Assigned IPv4 addresses (empty: none assigned).
    pub ipv4: Vec<String>,
    /// Assigned IPv6 addresses (empty: none assigned).
    pub ipv6: Vec<String>,
    /// Negotiated receive speed in bits per second, or both directions if equal.
    pub link_speed_bps: Reading<u64>,
    /// Distinct send speed on asymmetric links. Older traces use one speed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tx_link_speed_bps: Option<u64>,
    /// Configured interface MTU in bytes at inventory refresh. Absent in older traces.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mtu_bytes: Option<u32>,
}

impl NetInfo {
    pub fn mtu(&self) -> Option<u32> {
        self.mtu_bytes.filter(|&n| n != 0 && n != u32::MAX)
    }

    pub fn link_speeds(&self) -> Option<(u64, u64)> {
        let rx = self.link_speed_bps.into_value()?;
        let tx = self.tx_link_speed_bps.unwrap_or(rx);
        (rx > 0 && tx > 0 && rx != u64::MAX && tx != u64::MAX).then_some((rx, tx))
    }
}

/// One GPU.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, Default, PartialEq)]
pub struct GpuInfo {
    /// Stable id; `GpuSample::id` matches.
    pub id: String,
    pub name: String,
    /// GPU cores (Apple) / compute units.
    pub cores: Reading<u32>,
}

/// One NPU (neural engine).
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, Default, PartialEq)]
pub struct NpuInfo {
    /// Stable id; `NpuSample::id` matches.
    pub id: String,
    pub name: String,
    /// Physical compute cores. Earlier captures describe only power blocks.
    #[serde(default, skip_serializing_if = "Reading::is_unavailable")]
    pub cores: Reading<u32>,
    /// Independently powered blocks.
    pub blocks: Reading<u32>,
}

/// Derive the processor brand from the CPU vendor id and marketing name.
///
/// Apple silicon reports vendor "Apple" (macOS) or a brand like "Apple M2 Max"; Intel
/// Macs, PCs and VMs report something else. Matching is case-insensitive and ignores
/// surrounding whitespace.
pub fn processor_brand(vendor: &str, brand: &str) -> ProcessorBrand {
    if vendor.trim().eq_ignore_ascii_case("apple") {
        return ProcessorBrand::AppleSilicon;
    }
    let brand = brand.trim().to_ascii_lowercase();
    let mut words = brand.split_whitespace();
    let is_apple_m = words.next() == Some("apple")
        && words.next().is_some_and(|chip| {
            let mut chars = chip.chars();
            chars.next() == Some('m') && chars.next().is_some_and(|c| c.is_ascii_digit())
        });
    if is_apple_m {
        ProcessorBrand::AppleSilicon
    } else {
        ProcessorBrand::Generic
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apple_vendor_is_apple_silicon() {
        assert_eq!(
            processor_brand("Apple", "Apple M3 Pro"),
            ProcessorBrand::AppleSilicon
        );
        assert_eq!(processor_brand(" apple ", ""), ProcessorBrand::AppleSilicon);
    }

    #[test]
    fn apple_m_brand_is_apple_silicon_without_vendor() {
        assert_eq!(
            processor_brand("", "Apple M1"),
            ProcessorBrand::AppleSilicon
        );
        assert_eq!(
            processor_brand("", "  APPLE m4 Max "),
            ProcessorBrand::AppleSilicon
        );
    }

    #[test]
    fn everything_else_is_generic() {
        assert_eq!(
            processor_brand("GenuineIntel", "Intel(R) Core(TM) i9-9980HK CPU @ 2.40GHz"),
            ProcessorBrand::Generic
        );
        assert_eq!(
            processor_brand("AuthenticAMD", "AMD Ryzen 9 7950X 16-Core Processor"),
            ProcessorBrand::Generic
        );
        assert_eq!(processor_brand("", ""), ProcessorBrand::Generic);
        // "Apple" alone, or a word that merely starts with m, is not an M-series chip.
        assert_eq!(processor_brand("", "Apple"), ProcessorBrand::Generic);
        assert_eq!(processor_brand("", "Apple Mobile"), ProcessorBrand::Generic);
        assert_eq!(processor_brand("", "Pineapple M1"), ProcessorBrand::Generic);
    }

    #[test]
    fn machine_info_delegates_brand_and_finds_devices() {
        let info = MachineInfo {
            cpu: CpuInfo {
                vendor: Reading::Value("Apple".into()),
                brand: Reading::Unavailable,
                logical_cores: 8,
                ..CpuInfo::default()
            },
            disks: vec![
                DiskInfo {
                    id: "disk1".into(),
                    ..DiskInfo::default()
                },
                DiskInfo {
                    id: "disk0".into(),
                    is_system: true,
                    kind: DiskKind::Ssd,
                    ..DiskInfo::default()
                },
            ],
            networks: vec![NetInfo {
                id: "en0".into(),
                kind: NetKind::WiFi,
                ..NetInfo::default()
            }],
            ..MachineInfo::default()
        };
        assert_eq!(info.processor_brand(), ProcessorBrand::AppleSilicon);
        assert_eq!(info.system_disk().map(|d| d.id.as_str()), Some("disk0"));
        assert_eq!(info.disk("disk1").map(|d| d.kind), Some(DiskKind::Unknown));
        assert_eq!(info.network("en0").map(|n| n.kind), Some(NetKind::WiFi));
        assert!(info.network("eth0").is_none());
    }

    #[test]
    fn brand_text_alone_is_enough() {
        let cpu = CpuInfo {
            brand: Reading::Value("Apple M4".into()),
            ..CpuInfo::default()
        };
        assert_eq!(cpu.processor_brand(), ProcessorBrand::AppleSilicon);
    }

    #[test]
    fn cache_groups_are_optional_in_recordings_and_never_wrap() {
        let old = CpuInfo {
            l2: Reading::Value(8 << 20),
            ..CpuInfo::default()
        };
        let json = serde_json::to_string(&old).unwrap();
        assert!(!json.contains("_groups"));
        assert_eq!(serde_json::from_str::<CpuInfo>(&json).unwrap(), old);
        let groups = vec![
            CacheGroup::new("Super", 1, 16 << 20),
            CacheGroup::new("Efficiency", 2, 6 << 20),
        ];
        let cpu = CpuInfo {
            l2: CacheGroup::total(&groups),
            l2_groups: groups,
            ..old
        };
        assert_eq!(cpu.l2, Reading::Value(28 << 20));
        assert_eq!(
            serde_json::from_str::<CpuInfo>(&serde_json::to_string(&cpu).unwrap()).unwrap(),
            cpu
        );
        for (count, bytes) in [(0, 5), (2, 0), (2, u64::MAX), (1, u64::MAX)] {
            let groups = [
                CacheGroup::new("A", 1, 1),
                CacheGroup::new("B", count, bytes),
            ];
            assert!(CacheGroup::total(&groups).is_unavailable());
        }
    }

    #[test]
    fn defaults_claim_nothing() {
        let info = MachineInfo::default();
        assert!(info.machine_name.is_unavailable());
        assert!(info.cpu.is_vm.is_unavailable());
        assert!(info.cpu.brand.is_unavailable() && info.cpu.vendor.is_unavailable());
        assert!(info.memory.total.is_unavailable());
        assert!(info.primary_ip.is_unavailable());
        assert_eq!(info.processor_brand(), ProcessorBrand::Generic);
    }
}
