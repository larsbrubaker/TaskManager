//! `DemoMachine`: the whole simulated computer behind the demo provider and services.
//!
//! Holds the seed, the static [`MachineInfo`], the [`Population`] of processes and the
//! running byte counters, and keeps the simulated clock: the first sample is simulated
//! time zero and every later one is the real time since then, so identical seeds sampled
//! at identical offsets give identical snapshots on every target. [`DemoMachine::sample`]
//! evaluates the [`Load`] model, advances the process churn, measures the processes
//! ([`super::rows`]) and assembles the [`Snapshot`]. [`DemoMachine::end_process`] is what
//! the demo's "End task" does.
//!
//! Following the provider contract, values computed over an interval (CPU utilisation,
//! disk and network rates, disk active and response time, page-ins/outs, Neural Engine
//! residency, cluster residency sensors) are `Unavailable` on the first sample; levels
//! read directly (memory, temperatures, power, GPU utilisation, totals) are values from
//! the start.

use std::time::Duration;

use web_time::Instant;

use crate::platform::ActionError;
use crate::process::{ProcessKey, ProcessTable};
use crate::reading::Reading;
use crate::telemetry::{
    CoreSample, DiskSample, EngineClass, GpuEngines, GpuSample, MachineInfo, NetSample, NpuSample,
    PowerSource, PressureLevel, SensorKind, SensorSample, Snapshot, ThermalState,
};

use super::load::Load;
use super::population::Population;
use super::profile::{
    self, NetRole, CLOCK_SENSORS, DISK_ID, GPU_ID, GPU_MEMORY_BUDGET, INTERFACES, MEMORY_TOTAL,
    NPU_ID, POWER_SENSORS, SWAP_TOTAL, TEMPERATURE_SENSORS, UTILIZATION_SENSORS,
};
use super::rng::Rng;
use super::rows::sample_rows;

/// Wall-clock time of the first sample, Unix milliseconds (2026-10-12 08:00 UTC). Fixed so
/// that start times are reproducible.
pub const DEMO_EPOCH_UNIX_MS: u64 = 1_791_792_000_000;

/// The simulated machine. Share it as `Arc<Mutex<DemoMachine>>` between a
/// [`DemoProvider`](super::DemoProvider) and [`DemoServices`](super::DemoServices).
#[derive(Clone, Debug, PartialEq)]
pub struct DemoMachine {
    seed: u64,
    info: MachineInfo,
    population: Population,
    /// The instant of the first sample (simulated time zero).
    origin: Option<Instant>,
    /// The instant of the previous sample.
    last: Option<Instant>,
    boot_unix_ms: u64,
    battery_start_pct: f64,
    load_average: Option<[f64; 3]>,
    disk_operations: [f64; 2],
    disk_read_total: f64,
    disk_written_total: f64,
    /// Per interface in [`INTERFACES`] order: (received, sent) bytes.
    net_totals: Vec<(f64, f64)>,
    packet_totals: Vec<[f64; 2]>,
}

impl DemoMachine {
    /// A machine drawn from `seed`.
    pub fn seeded(seed: u64) -> Self {
        let mut rng = Rng::new(seed, 0);
        let boot_uptime_s = rng.range(1.5, 4.0) * 86_400.0;
        let population = Population::new(seed, boot_uptime_s);
        let net_totals: Vec<_> = INTERFACES
            .iter()
            .map(|&(_, _, _, role)| match role {
                NetRole::Primary => (boot_uptime_s * 60e3, boot_uptime_s * 9e3),
                NetRole::Loopback => (boot_uptime_s * 5e3, boot_uptime_s * 5e3),
                NetRole::Awdl => (boot_uptime_s * 40.0, boot_uptime_s * 25.0),
                NetRole::Idle => (0.0, 0.0),
            })
            .collect();
        Self {
            seed,
            info: profile::machine_info(seed),
            population,
            origin: None,
            last: None,
            boot_unix_ms: DEMO_EPOCH_UNIX_MS - (boot_uptime_s * 1000.0) as u64,
            battery_start_pct: rng.range(70.0, 90.0),
            disk_operations: [boot_uptime_s * 300., boot_uptime_s * 100.],
            disk_read_total: boot_uptime_s * 2.5e6,
            disk_written_total: boot_uptime_s * 1.2e6,
            packet_totals: net_totals
                .iter()
                .map(|(rx, tx)| [rx / 1100., tx / 550.])
                .collect(),
            net_totals,
            load_average: None,
        }
    }

    /// The seed this machine was drawn from.
    pub fn seed(&self) -> u64 {
        self.seed
    }

    /// The static facts.
    pub fn machine_info(&self) -> MachineInfo {
        self.info.clone()
    }

    /// End the simulated process `key` (and its descendants). Refuses with
    /// `IdentityChanged` if the pid now belongs to another process, `NotFound` if it is
    /// gone, and `PermissionDenied` for root-owned processes.
    pub fn end_process(&mut self, key: ProcessKey) -> Result<(), ActionError> {
        self.population.end(key)
    }

    /// Sample the machine at `now`.
    pub fn sample(&mut self, now: Instant) -> Snapshot {
        let origin = *self.origin.get_or_insert(now);
        let t = now.saturating_duration_since(origin).as_secs_f64();
        let elapsed = self.last.map(|last| now.saturating_duration_since(last));
        self.last = Some(now);
        let dt = elapsed.map_or(0.0, |e| e.as_secs_f64());
        let rate = |v: f32| reading(elapsed.is_some(), v);

        let load = Load::at(self.seed, t);
        self.population.advance(t);
        let (rows, threads) = sample_rows(
            self.seed,
            &mut self.population,
            &load,
            t,
            elapsed,
            self.boot_unix_ms,
        );

        let mut s = Snapshot::new(now);
        s.elapsed = elapsed.unwrap_or(Duration::ZERO);
        s.cpu.total_pct = rate(load.total_pct);
        s.cpu.kernel_pct = rate(load.kernel_pct);
        // Apple silicon does not publish a current clock for the whole CPU; the cluster
        // clocks are sensors below.
        s.cpu.frequency_mhz = Reading::Unavailable;
        s.cpu.temperature_c = Reading::Value(load.die_c.iter().sum::<f32>() / 4.0);
        s.cpu.power_w = Reading::Value(load.cpu_power_w);
        s.cpu.per_cpu = load
            .core_util
            .iter()
            .zip(load.core_kernel.iter())
            .map(|(&util, &kernel)| CoreSample {
                util_pct: rate(util),
                kernel_pct: rate(kernel),
            })
            .collect();
        self.fill_memory(&mut s, &load, dt, elapsed.is_some());
        // Model short waits in the demo. Contention rises faster as the
        // simulated CPU and drive approach saturation.
        let stall = |load: f32| {
            let pct = 50. * (load / 100.).powi(2);
            let level = match pct {
                p if p >= 40. => PressureLevel::Critical,
                p if p >= 10. => PressureLevel::Elevated,
                _ => PressureLevel::Normal,
            };
            crate::telemetry::Stall { pct, level }
        };
        // Short bursts of ready threads in the simulated workload.
        let burst = (1. + (t * 1.73).sin()) as f32;
        let queued = (burst * (load.total_pct / 25.).powi(2)).round() as u32;
        s.cpu_demand = Some(crate::telemetry::CpuDemand::Queued(Reading::Value(queued)));
        // Simulate disk bursts independently of ready work.
        let blocked =
            ((load.disk_active_pct / 20.).powi(2) * (1. + (t * 1.17).cos() as f32)).round();
        s.io_blocked = Some(Reading::Value(blocked as u32));
        // Simulate executing plus ready work. Use elapsed time so changing
        // the sample rate does not change the smoothing time constants.
        let active =
            f64::from(load.total_pct) * load.core_util.len() as f64 / 100. + f64::from(queued);
        let averages = self.load_average.get_or_insert([active; 3]);
        for (average, seconds) in averages.iter_mut().zip([60., 300., 900.]) {
            *average += (active - *average) * -(-dt / seconds).exp_m1();
        }
        s.load_average = Some(averages.map(|v| v as f32));
        s.cpu_stall = Some(stall(load.total_pct));
        s.io_stall = Some(stall(load.disk_active_pct));
        self.fill_devices(&mut s, &load, dt, elapsed.is_some());
        s.power.system_w = Reading::Value(load.system_power_w);
        s.power.source = Reading::Value(PowerSource::Ac);
        s.power.battery_pct = Reading::Value((self.battery_start_pct + 0.01 * t).min(100.0) as f32);
        s.power.low_power_mode = Some(false);
        s.power.thermal_state = Reading::Value(ThermalState::Nominal);
        s.sensors = sensors(&load, elapsed.is_some());
        s.processes = Reading::Value(ProcessTable::new(rows).estimate_energy());
        s.thread_count = Reading::Value(threads);
        s.uptime = Reading::Value(Duration::from_secs_f64(self.population.boot_uptime_s() + t));
        s
    }

    fn fill_memory(&self, s: &mut Snapshot, load: &Load, dt: f64, rates: bool) {
        let m = &mut s.memory;
        m.total = Reading::Value(MEMORY_TOTAL);
        m.used = Reading::Value(load.mem_used);
        m.available = Reading::Value(MEMORY_TOTAL - load.mem_used);
        m.cached = Reading::Value(load.mem_cached);
        // In the simulated cache, one eighth is purgeable anonymous data.
        let purgeable = load.mem_cached / 8;
        m.purgeable = Some(Reading::Value(purgeable));
        m.backing = Some(crate::telemetry::PageBacking {
            anonymous: Reading::Value(load.mem_app + purgeable),
            file_backed: Reading::Value(load.mem_cached - purgeable),
        });
        // Model a three-second read-ahead window on top of a small idle reserve.
        let files = load.mem_cached - purgeable;
        let speculative = (files as f64 * 0.04 + 3. * load.disk_read_bps).min(files as f64) as u64;
        m.free_pages = Some(crate::telemetry::FreePages {
            free: Reading::Value((MEMORY_TOTAL - load.mem_used).saturating_sub(load.mem_cached)),
            speculative: Reading::Value(speculative),
        });
        // In the demo, bursts bring more of the simulated working set
        // into active use without changing its backing or counting it twice.
        let resident = load.mem_app + load.mem_cached - speculative;
        let active = (resident as f64 * (0.46 + 0.18 * load.burst)) as u64;
        m.page_lists = Some(crate::telemetry::PageLists {
            active: Reading::Value(active),
            inactive: Reading::Value(resident - active),
        });
        m.compressed = Reading::Value(load.mem_compressed);
        // The simulated workload mixes compressible pages with noisy data.
        let ratio = 1.6 + f64::from(load.pressure_pct) * 0.012;
        m.compressor_original = Some(Reading::Value((load.mem_compressed as f64 * ratio) as u64));
        m.wired = Reading::Value(load.mem_wired);
        // macOS has no commit charge.
        m.committed = Reading::Unsupported;
        m.app = Reading::Value(load.mem_app);
        m.swap_used = Reading::Value(load.swap_used.min(SWAP_TOTAL));
        m.swap_total = Reading::Value(SWAP_TOTAL);
        m.pressure_pct = Reading::Value(load.pressure_pct);
        m.pressure_level = Reading::Value(match load.pressure_pct {
            p if p >= 80.0 => PressureLevel::Critical,
            p if p >= 40.0 => PressureLevel::Elevated,
            _ => PressureLevel::Normal,
        });
        m.page_ins = reading(rates, (load.page_in_rate * dt) as u64);
        m.page_outs = reading(rates, (load.page_out_rate * dt) as u64);
        // Simulate a subset of page traffic reaching swap, with the compressor
        // handling smaller fluctuations in the working set.
        let pages = |rate: f64| reading(rates, (rate * dt).round() as u64);
        let pressure = f64::from(load.pressure_pct) / 100.;
        m.swap_pages = Some([
            pages(load.page_in_rate * pressure * 0.08),
            pages(load.page_out_rate * 0.25),
        ]);
        m.page_faults = Some(crate::telemetry::PageFaults::CopyOnWrite([
            pages(load.page_in_rate * 12. + 3600.),
            pages(load.page_in_rate * 1.4 + 210.),
        ]));
        m.zero_filled = Some(pages(load.page_in_rate * 6. + 1800.));
        m.page_reuse = Some([
            pages(load.page_in_rate * 0.65),
            pages(load.page_out_rate * pressure),
        ]);
        m.compressor_pages = Some([
            pages(load.page_in_rate * pressure + load.page_out_rate),
            pages(load.page_in_rate * 0.3),
        ]);
    }

    fn fill_devices(&mut self, s: &mut Snapshot, load: &Load, dt: f64, rates: bool) {
        self.disk_read_total += load.disk_read_bps * dt;
        self.disk_written_total += load.disk_write_bps * dt;
        // Model small random requests at idle and larger sequential requests
        // during bursts. Keep fractional completions between samples.
        let iops = [
            load.disk_read_bps / (4096. + load.disk_read_bps.min(128e6) / 1024.),
            load.disk_write_bps / (8192. + load.disk_write_bps.min(64e6) / 1024.),
        ];
        for (total, rate) in self.disk_operations.iter_mut().zip(iops) {
            *total += rate * dt;
        }
        // Give the two directions distinct timings while keeping the weighted
        // mean equal to the response time used by the simulated queue.
        let write_share = (iops[1] / (iops[0] + iops[1])) as f32;
        let read_ms = load.disk_response_ms / (1. + write_share);
        let queue = (iops[0] + iops[1]) * f64::from(load.disk_response_ms) / 1000.;
        s.disks.push(DiskSample {
            latency_ms: Some([read_ms, 2. * read_ms].map(|ms| reading(rates, ms))),
            id: DISK_ID.to_string(),
            read_bps: reading(rates, load.disk_read_bps),
            write_bps: reading(rates, load.disk_write_bps),
            active_pct: reading(rates, load.disk_active_pct),
            response_ms: reading(rates, load.disk_response_ms),
            // Approximate concurrent requests in the simulated workload.
            in_flight: Some(queue.round() as u64),
            avg_queue: rates.then_some(queue as f32),
            iops: Some(iops.map(|rate| reading(rates, rate))),
            operations: Some(self.disk_operations.map(|n| Reading::Value(n as u64))),
            // The simulated drive completes its requests without faults.
            errors: Some([Reading::Value(0); 2]),
            retries: Some([Reading::Value(0); 2]),
            total_read: Reading::Value(self.disk_read_total as u64),
            total_written: Reading::Value(self.disk_written_total as u64),
        });
        for ((&(id, _, _, role), totals), counts) in INTERFACES
            .iter()
            .zip(&mut self.net_totals)
            .zip(&mut self.packet_totals)
        {
            let (rx, tx) = match role {
                NetRole::Primary => (load.wifi_rx_bps, load.wifi_tx_bps),
                NetRole::Loopback => (load.loopback_bps, load.loopback_bps),
                NetRole::Awdl => (load.awdl_rx_bps, load.awdl_tx_bps),
                NetRole::Idle => (0.0, 0.0),
            };
            totals.0 += rx * dt;
            totals.1 += tx * dt;
            // Model smaller packets on light traffic and larger payloads
            // during bursts. Loopback sends and receives the same packets.
            let packets =
                |bytes: f64, base: f64| bytes / (base + 900. * bytes / (bytes + 200_000.));
            let rates_now = [
                packets(rx, 500.),
                packets(
                    tx,
                    if matches!(role, NetRole::Loopback) {
                        500.
                    } else {
                        150.
                    },
                ),
            ];
            let before = counts.map(|v| v as u64);
            for i in 0..2 {
                counts[i] += rates_now[i] * dt;
            }
            let after = counts.map(|v| v as u64);
            s.networks.push(NetSample {
                packets: Some(crate::telemetry::PacketSample {
                    per_second: std::array::from_fn(|i| {
                        if rates && dt > 0. {
                            Reading::Value((after[i] - before[i]) as f64 / dt)
                        } else {
                            Reading::Unavailable
                        }
                    }),
                    totals: after.map(Reading::Value),
                    errors: [Reading::Value(0); 2],
                    drops: [Reading::Value(0); 2],
                    // Model a small multicast share on the two radio links.
                    multicast: Some(
                        match role {
                            NetRole::Primary | NetRole::Awdl => [after[0] / 64, after[1] / 128],
                            _ => [0; 2],
                        }
                        .map(Reading::Value),
                    ),
                }),
                id: id.to_string(),
                rx_bps: reading(rates, rx),
                tx_bps: reading(rates, tx),
                total_rx: Reading::Value(totals.0 as u64),
                total_tx: Reading::Value(totals.1 as u64),
            });
        }
        s.gpus.push(GpuSample {
            id: GPU_ID.to_string(),
            util_pct: Reading::Value(load.gpu_pct),
            engines: Some(GpuEngines {
                renderer_pct: Reading::Value(load.renderer_pct),
                tiler_pct: Reading::Value(load.tiler_pct),
            }),
            queues: [
                (EngineClass::Decode, load.decode_pct),
                (EngineClass::Encode, load.encode_pct),
            ]
            .into(),
            shared_used: None,
            shared_limit: None,
            memory_used: Reading::Value(load.gpu_memory_used.min(GPU_MEMORY_BUDGET)),
            memory_total: Reading::Value(GPU_MEMORY_BUDGET),
        });
        s.npus.push(NpuSample {
            id: NPU_ID.to_string(),
            active_pct: reading(rates, load.npu_pct),
        });
    }
}

fn reading<T>(known: bool, value: T) -> Reading<T> {
    if known {
        Reading::Value(value)
    } else {
        Reading::Unavailable
    }
}

fn sensors(load: &Load, rates: bool) -> Vec<SensorSample> {
    let sensor = |id: &str, kind, value| SensorSample {
        id: id.to_string(),
        kind,
        value,
    };
    let temps = [
        load.die_c[0],
        load.die_c[1],
        load.die_c[2],
        load.die_c[3],
        load.cpu_hotspot_c,
        load.soc_hotspot_c,
        load.ssd_c,
    ];
    let powers = [
        load.cpu_power_w,
        load.gpu_power_w,
        load.ane_power_w,
        load.system_power_w,
    ];
    let clocks = [
        load.super_clock_mhz,
        load.efficiency_clock_mhz,
        load.gpu_clock_mhz,
    ];
    // In the simulated machine each core can wake its cluster. Model
    // independent work so residency differs from mean core utilization.
    let awake = |cores: &[f32]| 100. * (1. - cores.iter().map(|v| 1. - v / 100.).product::<f32>());
    let (fast, efficient) = load.core_util.split_at(profile::SUPER_CORES);
    let active = [awake(fast), awake(efficient)];
    let mut out = Vec::new();
    // Simulate the fan controller following the lagged die temperature.
    let rpm = (1400. + (load.die_c.iter().sum::<f32>() / 4. - 46.).max(0.) * 135.).round();
    out.push(sensor("system/fan-0", SensorKind::Fan, Reading::Value(rpm)));
    for ((id, _), v) in TEMPERATURE_SENSORS.iter().zip(temps) {
        out.push(sensor(id, SensorKind::Temperature, Reading::Value(v)));
    }
    for ((id, _), v) in POWER_SENSORS.iter().zip(powers) {
        out.push(sensor(id, SensorKind::Power, Reading::Value(v)));
    }
    for ((id, _), v) in CLOCK_SENSORS.iter().zip(clocks) {
        out.push(sensor(id, SensorKind::Clock, Reading::Value(v)));
    }
    for ((id, _), v) in UTILIZATION_SENSORS.iter().zip(active) {
        out.push(sensor(id, SensorKind::Utilization, reading(rates, v)));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::demo::profile::GIB;

    #[test]
    fn demo_disk_counts_keep_fractional_completions_between_updates() {
        let mut machine = DemoMachine::seeded(8);
        let load = Load::at(8, 0.);
        let mut sample = |dt| {
            let mut s = Snapshot::new(Instant::now());
            machine.fill_devices(&mut s, &load, dt, dt > 0.);
            s.disks.remove(0)
        };
        let counts = |d: DiskSample| d.operations.unwrap().map(|n| n.into_value().unwrap());
        let initial = counts(sample(0.));
        for _ in 0..19 {
            sample(0.5);
        }
        let last = sample(0.5);
        let rates = last.iops.unwrap();
        let end = counts(last);
        for i in 0..2 {
            let completed = (end[i] - initial[i]) as f64;
            assert!((completed - rates[i].into_value().unwrap() * 10.).abs() < 1.);
        }
    }

    #[test]
    fn read_ahead_tracks_disk_reads_and_stays_within_file_cache() {
        let machine = DemoMachine::seeded(8);
        let mut load = Load::at(8, 0.);
        let amounts = [0., 100e6, 1e12].map(|rate| {
            load.disk_read_bps = rate;
            let mut sample = Snapshot::new(Instant::now());
            machine.fill_memory(&mut sample, &load, 1., true);
            let ram = sample.memory;
            let pool = ram.free_pages.unwrap();
            let lists = ram.page_lists.unwrap();
            let speculative = pool.speculative.into_value().unwrap();
            assert!(speculative <= ram.backing.unwrap().file_backed.into_value().unwrap());
            assert_eq!(
                pool.free,
                Reading::Value(MEMORY_TOTAL - load.mem_used - load.mem_cached)
            );
            assert_eq!(
                lists.active.into_value().unwrap()
                    + lists.inactive.into_value().unwrap()
                    + speculative,
                load.mem_app + load.mem_cached
            );
            speculative
        });
        assert!(amounts[0] < amounts[1] && amounts[1] < amounts[2]);
    }

    #[test]
    fn memory_parts_fit_the_total() {
        let mut m = DemoMachine::seeded(8);
        let t0 = Instant::now();
        for i in 0..50u64 {
            let s = m.sample(t0 + Duration::from_secs(i * 37));
            let mem = &s.memory;
            let used = mem.used.value().copied().unwrap_or(0);
            let parts = mem.wired.value().copied().unwrap_or(0)
                + mem.compressed.value().copied().unwrap_or(0)
                + mem.app.value().copied().unwrap_or(0);
            assert!(parts <= used + GIB / 1024, "{parts} > {used}");
            let avail = mem.available.value().copied().unwrap_or(0);
            assert!(mem.cached.value().copied().unwrap_or(u64::MAX) <= avail);
        }
    }

    #[test]
    fn started_times_are_before_the_epoch_and_uptime_grows() {
        let mut m = DemoMachine::seeded(8);
        let t0 = Instant::now();
        let first = m.sample(t0);
        let later = m.sample(t0 + Duration::from_secs(10));
        let up = |s: &Snapshot| s.uptime.value().copied().unwrap_or_default();
        let grew = (up(&later) - up(&first)).as_secs_f64();
        assert!((grew - 10.0).abs() < 1e-3, "{grew}");
        let table = first.processes.value().cloned().unwrap_or_default();
        let later_table = later.processes.value().expect("second sample");
        let first_row = table
            .iter()
            .find(|p| later_table.get(&p.key).is_some_and(|r| !r.is_exited()))
            .expect("stable process");
        let other = later_table.get(&first_row.key).expect("same process");
        assert_eq!(other.uptime_secs, first_row.uptime_secs.map(|v| v + 10));
        assert!(first_row.uptime_secs.is_value());
        assert!(table.iter().all(|r| r
            .started_unix_ms
            .value()
            .is_some_and(|&ms| ms <= DEMO_EPOCH_UNIX_MS)));
    }
}
