//! Disks, network interfaces and temperature sensors for both the static
//! [`MachineInfo`] lists and the per-tick [`Snapshot`] samples.
//!
//! - The fallback disk list uses sysinfo mounted volumes and cumulative byte counts.
//!   IOKit, Linux sysfs and Windows PDH supply whole-device counters when available.
//! - Interfaces are identified by their OS name (`en0`, `eth0`, the Windows friendly name);
//!   rates come from cumulative byte counters. The OS module then renames / re-classifies
//!   them (`machine_extras`).
//! - Every sysinfo component with a temperature becomes a `SensorKind::Temperature` sensor,
//!   id `temp/<label>` (de-duplicated with `#2`, `#3`, … when labels repeat).
//!
//! [`Snapshot`]: taskmanager_core::Snapshot

use std::collections::HashMap;
use std::net::UdpSocket;
use std::time::{Duration, Instant};

#[cfg(not(target_os = "linux"))]
use sysinfo::Networks;
use sysinfo::{Components, Disk, DiskRefreshKind, Disks};
use taskmanager_core::platform::parse::net::InterfaceCounters;
use taskmanager_core::telemetry::{
    DiskInfo, DiskKind, DiskSample, NetInfo, NetKind, NetSample, PacketSample, SensorInfo,
    SensorKind, SensorSample,
};
use taskmanager_core::Reading;

use super::os;
use super::rates::CounterTracker;

/// The stable id of a volume: its mount point.
pub fn disk_id(disk: &Disk) -> String {
    disk.mount_point().to_string_lossy().into_owned()
}

/// Whether a sysinfo volume is worth listing: it has capacity, and it is not a second
/// mount of a volume already listed (same device name and capacity, as with macOS's
/// read-only system volume and its data volume sharing one APFS container).
fn listed_disks(disks: &Disks) -> Vec<&Disk> {
    let mut seen: Vec<(String, u64)> = Vec::new();
    let mut out = Vec::new();
    for disk in disks.list() {
        if disk.total_space() == 0 {
            continue;
        }
        let ident = (
            disk.name().to_string_lossy().into_owned(),
            disk.total_space(),
        );
        if seen.contains(&ident) {
            continue;
        }
        seen.push(ident);
        out.push(disk);
    }
    out
}

/// The static description of each listed volume.
pub fn disk_infos(disks: &Disks) -> Vec<DiskInfo> {
    listed_disks(disks)
        .into_iter()
        .map(|disk| {
            let name = disk.name().to_string_lossy().trim().to_string();
            DiskInfo {
                id: disk_id(disk),
                name: if name.is_empty() { disk_id(disk) } else { name },
                model: Reading::Unavailable,
                kind: match disk.kind() {
                    sysinfo::DiskKind::SSD => DiskKind::Ssd,
                    sysinfo::DiskKind::HDD => DiskKind::Hdd,
                    sysinfo::DiskKind::Unknown(_) => DiskKind::Unknown,
                },
                capacity: Reading::Value(disk.total_space()),
                block_bytes: None,
                is_system: os::is_system_mount(disk.mount_point()),
            }
        })
        .collect()
}

/// The static description of each interface.
#[cfg(not(target_os = "linux"))]
pub fn net_infos(networks: &Networks) -> Vec<NetInfo> {
    use std::net::IpAddr;
    use taskmanager_core::platform::parse::net::net_kind_from_name;
    let mut infos: Vec<NetInfo> = networks
        .list()
        .iter()
        .map(|(name, data)| {
            let mac = data.mac_address();
            let mut ipv4 = Vec::new();
            let mut ipv6 = Vec::new();
            for net in data.ip_networks() {
                match net.addr {
                    IpAddr::V4(addr) => ipv4.push(addr.to_string()),
                    IpAddr::V6(addr) => ipv6.push(addr.to_string()),
                }
            }
            NetInfo {
                id: name.clone(),
                name: name.clone(),
                kind: net_kind_from_name(name),
                mac: if mac.is_unspecified() {
                    Reading::Unavailable
                } else {
                    Reading::Value(mac.to_string())
                },
                ipv4,
                ipv6,
                link_speed_bps: Reading::Unavailable,
                tx_link_speed_bps: None,
                mtu_bytes: u32::try_from(data.mtu()).ok(),
            }
        })
        .collect();
    infos.sort_by(|a, b| a.id.cmp(&b.id));
    infos
}

/// The address of the interface carrying the default route: the local address the OS
/// picks for a UDP "connection" to a documentation address (RFC 5737; `connect` on UDP
/// sends nothing). Falls back to the first non-loopback IPv4 address.
pub fn primary_ip(networks: &[NetInfo]) -> Reading<String> {
    let routed = UdpSocket::bind(("0.0.0.0", 0))
        .and_then(|socket| {
            socket.connect(("198.51.100.1", 9))?;
            socket.local_addr()
        })
        .ok()
        .map(|addr| addr.ip())
        .filter(|ip| !ip.is_unspecified() && !ip.is_loopback());
    if let Some(ip) = routed {
        return Reading::Value(ip.to_string());
    }
    networks
        .iter()
        .filter(|n| n.kind != NetKind::Loopback)
        .find_map(|n| n.ipv4.first().cloned())
        .into()
}

/// Per-tick disk, network and sensor sampling with the previous counters it needs.
#[derive(Debug, Default)]
pub struct DeviceSampler {
    disk_read: CounterTracker<String>,
    disk_written: CounterTracker<String>,
    net_rx: CounterTracker<String>,
    net_tx: CounterTracker<String>,
    packets: [CounterTracker<String>; 2],
}

impl DeviceSampler {
    /// Refresh the volumes' I/O counters and report their rates.
    pub fn disks(&mut self, disks: &mut Disks, elapsed: Option<Duration>) -> Vec<DiskSample> {
        disks.refresh_specifics(true, DiskRefreshKind::nothing().with_io_usage());
        self.disk_read.begin_tick();
        self.disk_written.begin_tick();
        listed_disks(disks)
            .into_iter()
            .map(|disk| {
                let id = disk_id(disk);
                let usage = disk.usage();
                DiskSample {
                    read_bps: self
                        .disk_read
                        .rate(id.clone(), usage.total_read_bytes, elapsed),
                    write_bps: self.disk_written.rate(
                        id.clone(),
                        usage.total_written_bytes,
                        elapsed,
                    ),
                    total_read: Reading::Value(usage.total_read_bytes),
                    total_written: Reading::Value(usage.total_written_bytes),
                    id,
                    ..DiskSample::default()
                }
            })
            .collect()
    }

    fn interface(
        &mut self,
        name: &str,
        counts: InterfaceCounters,
        elapsed: Option<Duration>,
    ) -> NetSample {
        let [rx, tx] = counts.bytes;
        NetSample {
            id: name.into(),
            rx_bps: self.net_rx.rate(name.into(), rx, elapsed),
            tx_bps: self.net_tx.rate(name.into(), tx, elapsed),
            total_rx: Reading::Value(rx),
            total_tx: Reading::Value(tx),
            packets: Some(PacketSample {
                per_second: std::array::from_fn(|i| {
                    self.packets[i].rate(name.into(), counts.packets[i], elapsed)
                }),
                totals: counts.packets.map(Reading::Value),
                errors: counts.errors.map(Reading::Value),
                multicast: counts
                    .multicast
                    .iter()
                    .any(Option::is_some)
                    .then(|| counts.multicast.map(Reading::from)),
                drops: counts.drops.map(Reading::from),
            }),
        }
    }

    fn begin_networks(&mut self) {
        self.net_rx.begin_tick();
        self.net_tx.begin_tick();
        for tracker in &mut self.packets {
            tracker.begin_tick();
        }
    }

    #[cfg(target_os = "linux")]
    pub fn networks(&mut self, elapsed: Option<Duration>) -> Vec<NetSample> {
        self.linux_samples(super::linux::network::counters(), elapsed)
    }

    #[cfg(target_os = "linux")]
    pub(super) fn linux_samples(
        &mut self,
        input: std::collections::BTreeMap<String, super::linux::network::Counters>,
        elapsed: Option<Duration>,
    ) -> Vec<NetSample> {
        use super::linux::network::Counters;
        self.begin_networks();
        input
            .into_iter()
            .map(|(name, counts)| match counts {
                Counters::Full(counts) => self.interface(&name, counts, elapsed),
                Counters::Bytes([rx, tx]) => NetSample {
                    rx_bps: rx
                        .map(|n| self.net_rx.rate(name.clone(), n, elapsed))
                        .unwrap_or_default(),
                    tx_bps: tx
                        .map(|n| self.net_tx.rate(name.clone(), n, elapsed))
                        .unwrap_or_default(),
                    total_rx: rx.into(),
                    total_tx: tx.into(),
                    id: name,
                    ..Default::default()
                },
            })
            .collect()
    }

    #[cfg(not(target_os = "linux"))]
    /// Source the counters together. A failed read must not reset a
    /// baseline to zero and create a spike on the following tick.
    pub fn networks(
        &mut self,
        networks: &mut Networks,
        elapsed: Option<Duration>,
    ) -> Vec<NetSample> {
        self.begin_networks();
        #[cfg(target_os = "macos")]
        let live = os::link::live_counters().unwrap_or_else(|| {
            networks.refresh(true);
            networks
                .list()
                .keys()
                .map(|name| (name.clone(), os::link::counters(name)))
                .collect()
        });
        #[cfg(target_os = "macos")]
        let counters = live.iter().map(|(name, counts)| (name, *counts));
        #[cfg(windows)]
        networks.refresh(true);
        #[cfg(windows)]
        let read = |name: &str, data: &sysinfo::NetworkData| {
            Some(InterfaceCounters {
                // Non-unicast packets include broadcasts. Multicast octets
                // cannot be converted to packet counts.
                multicast: [None; 2],
                drops: os::link_drops(name),
                bytes: [data.total_received(), data.total_transmitted()],
                packets: [
                    data.total_packets_received(),
                    data.total_packets_transmitted(),
                ],
                errors: [
                    data.total_errors_on_received(),
                    data.total_errors_on_transmitted(),
                ],
            })
        };
        #[cfg(windows)]
        let counters = networks
            .list()
            .iter()
            .map(|(name, data)| (name, read(name, data)));
        let mut samples: Vec<_> = counters
            .map(|(id, values)| match values {
                Some(counts) => self.interface(id, counts, elapsed),
                None => NetSample {
                    id: id.clone(),
                    ..Default::default()
                },
            })
            .collect();
        samples.sort_by(|a, b| a.id.cmp(&b.id));
        samples
    }
}

/// Assign exactly the same ids to the inventory and live readings, including
/// when several components share a label.
fn named_components(
    components: &Components,
) -> impl Iterator<Item = (String, &sysinfo::Component)> {
    let mut seen: HashMap<&str, usize> = HashMap::new();
    components
        .list()
        .iter()
        .filter(|c| is_probe(c.label()))
        .map(move |component| {
            let label = component.label().trim();
            let label = if label.is_empty() { "sensor" } else { label };
            let n = seen.entry(label).or_default();
            *n += 1;
            let name = if *n == 1 {
                label.to_owned()
            } else {
                format!("{label} #{n}")
            };
            (name, component)
        })
}

// Apple PMU calibration references are fixed trim values, not probes.
fn is_probe(label: &str) -> bool {
    !label
        .split_whitespace()
        .next_back()
        .is_some_and(|word| word.eq_ignore_ascii_case("tcal"))
}

#[derive(Default)]
pub(super) struct Temperatures {
    list: Components,
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    scanned: Option<Instant>,
}

impl Temperatures {
    pub(super) fn inventory(&mut self) -> Vec<SensorInfo> {
        self.discover(Instant::now());
        named_components(&self.list)
            .map(|(name, _)| SensorInfo {
                id: format!("temp/{name}"),
                name,
                kind: SensorKind::Temperature,
            })
            .collect()
    }

    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    fn discover(&mut self, now: Instant) {
        // A new client also replaces dead service handles with the same label.
        self.list = Components::new_with_refreshed_list();
        self.scanned = Some(now);
    }

    #[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
    fn discover(&mut self, _now: Instant) {
        self.list.refresh(true);
    }

    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    fn refresh(&mut self, now: Instant) {
        if self.list.list().is_empty()
            || self
                .scanned
                .is_none_or(|last| now.saturating_duration_since(last) >= Duration::from_secs(60))
        {
            self.discover(now);
            return;
        }
        // Each component holds its own HID service. Refresh the actual
        // reading every tick, skipping the full match and metadata queries.
        for sensor in self.list.list_mut() {
            if is_probe(sensor.label()) {
                let present = sensor.temperature().is_some();
                sensor.refresh();
                if present && sensor.temperature().is_none() {
                    // Publish the gap now and look for a replacement next tick.
                    self.scanned = None;
                }
            }
        }
    }

    pub(super) fn sample(&mut self, now: Instant) -> Vec<SensorSample> {
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        self.refresh(now);
        #[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
        self.discover(now);
        named_components(&self.list)
            .map(|(name, component)| SensorSample {
                id: format!("temp/{name}"),
                kind: SensorKind::Temperature,
                value: component
                    .temperature()
                    .and_then(taskmanager_core::platform::parse::power::component_celsius)
                    .map_or(Reading::Unavailable, Reading::Value),
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Reading::{Unavailable, Value};

    #[test]
    fn packet_deltas_keep_directions_and_interfaces_independent() {
        let mut sampler = DeviceSampler::default();
        let mut tick = |inputs: &[(&str, [u64; 2])]| {
            sampler.begin_networks();
            inputs
                .iter()
                .map(|(name, packets)| {
                    let sample = sampler.interface(
                        name,
                        InterfaceCounters {
                            bytes: [400, 400],
                            packets: *packets,
                            errors: [0, 11],
                            multicast: [Some(9), None],
                            drops: [Some(21), None],
                        },
                        Some(Duration::from_millis(500)),
                    );
                    let data = sample.packets.unwrap();
                    assert_eq!(data.errors, [Value(0), Value(11)]);
                    assert_eq!(data.multicast, Some([Value(9), Unavailable]));
                    assert_eq!(data.drops, [Value(21), Unavailable]);
                    assert_eq!(data.totals, packets.map(Value));
                    data.per_second
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(
            tick(&[("a", [1, 20]), ("b", [5, 7])]),
            [[Unavailable; 2]; 2]
        );
        assert_eq!(
            tick(&[("b", [7, 7]), ("a", [0, 21])]),
            [[Value(4.), Value(0.)], [Unavailable, Value(2.)]]
        );
        tick(&[]);
        assert_eq!(tick(&[("b", [507, 507])]), [[Unavailable; 2]]);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn live_network_sampling_discovers_interfaces_without_refreshing_inventory() {
        let before = Networks::new_with_refreshed_list();
        let mut inventory = Networks::new();
        let mut sampler = DeviceSampler::default();
        let samples = sampler.networks(&mut inventory, None);
        assert!(samples.iter().any(|s| s.id == "lo0" && s.packets.is_some()));
        assert!(samples.windows(2).all(|pair| pair[0].id < pair[1].id));
        assert!(
            inventory.list().is_empty(),
            "refreshed static interface metadata"
        );
        // Ignore interfaces that connected or disconnected during the test.
        let after = Networks::new_with_refreshed_list();
        for name in before
            .list()
            .keys()
            .filter(|n| after.list().contains_key(*n))
        {
            assert!(
                samples.iter().any(|sample| &sample.id == name),
                "missing {name}"
            );
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn live_packet_totals_are_bracketed_by_os_readings() {
        // No traffic generation. Compare to the OS snapshots sysinfo
        // collects before and after the sampler reads each interface.
        let mut networks = Networks::new_with_refreshed_list();
        let totals = |data: &sysinfo::NetworkData| {
            [
                data.total_packets_received(),
                data.total_packets_transmitted(),
                data.total_errors_on_received(),
                data.total_errors_on_transmitted(),
            ]
        };
        let before = totals(&networks.list()["lo0"]);
        let mut sampler = DeviceSampler::default();
        let read = |sampler: &mut DeviceSampler, networks: &mut Networks, elapsed| {
            sampler
                .networks(networks, elapsed)
                .into_iter()
                .find(|n| n.id == "lo0")
                .unwrap()
                .packets
                .unwrap()
        };
        let first = read(&mut sampler, &mut networks, None);
        assert_eq!(first.per_second, [Unavailable; 2]);
        let elapsed = Duration::from_millis(250);
        std::thread::sleep(elapsed);
        let second = read(&mut sampler, &mut networks, Some(elapsed));
        networks.refresh(true);
        let after = totals(&networks.list()["lo0"]);
        for i in 0..2 {
            let a = first.totals[i].into_value().unwrap();
            let b = second.totals[i].into_value().unwrap();
            assert!(before[i] <= a && a <= b && b <= after[i]);
            assert_eq!(
                second.per_second[i],
                Value((b - a) as f64 / elapsed.as_secs_f64())
            );
            let dropped = second.drops[i].into_value().unwrap();
            assert!(dropped >= first.drops[i].into_value().unwrap());
            let errors = second.errors[i].into_value().unwrap();
            assert!((before[i + 2]..=after[i + 2]).contains(&errors));
        }
        println!(
            "Loopback packets {:?}, errors {:?}, drops {:?}",
            second.totals, second.errors, second.drops
        );
    }
    #[test]
    fn skip_only_temperature_calibration_labels() {
        assert!(!is_probe("PMU tcal"));
        assert!(!is_probe("PMU TCAL  "));
        assert!(is_probe("PMU tdev1"));
        assert!(is_probe("tcal board"));
        assert!(is_probe("unlabelled-tcal"));
        assert!(is_probe(""));
    }

    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    #[test]
    fn apple_temperature_inventory_recovers_after_an_empty_scan() {
        use crate::platform::{native_platform, TelemetryProvider};
        use std::collections::BTreeSet;
        if std::env::var_os("TASKMANAGER_CHECK_TEMPERATURES").is_none() {
            return;
        }
        let reference = Components::new_with_refreshed_list();
        let probes: BTreeSet<_> = named_components(&reference)
            .map(|(name, _)| format!("temp/{name}"))
            .collect();
        assert!(!probes.is_empty());
        let (mut provider, _) = native_platform();
        // Simulate a transient empty device list before a manual inventory reload.
        provider.components = Default::default();
        let inventory: BTreeSet<_> = provider
            .machine_info()
            .sensors
            .into_iter()
            .map(|s| s.id)
            .filter(|id| id.starts_with("temp/"))
            .collect();
        assert_eq!(inventory, probes);
        let start = Instant::now();
        let initial_scan = provider.components.scanned;
        assert!(initial_scan.is_some());
        for seconds in [0, 1, 61, 62] {
            let sample = provider.sample(start + Duration::from_secs(seconds));
            if seconds < 60 {
                assert_eq!(provider.components.scanned, initial_scan);
            } else {
                assert_eq!(
                    provider.components.scanned,
                    Some(start + Duration::from_secs(61))
                );
            }
            let readings: Vec<_> = sample
                .sensors
                .iter()
                .filter(|s| s.id.starts_with("temp/"))
                .collect();
            assert_eq!(readings.len(), probes.len());
            assert_eq!(
                readings
                    .iter()
                    .map(|s| s.id.clone())
                    .collect::<BTreeSet<_>>(),
                probes
            );
            let measured = readings.iter().filter(|s| s.value.is_value()).count();
            assert!(measured > 0);
            eprintln!(
                "t={seconds}s, {measured} measured of {} temperature probes",
                probes.len()
            );
        }
    }
}
