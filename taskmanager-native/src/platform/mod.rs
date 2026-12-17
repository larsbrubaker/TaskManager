//! `NativePlatform`: the real machine behind TaskManager's platform seam (PLAN §4.3).
//!
//! [`native_platform`] builds the two halves `taskmanager-core` asks for:
//! - [`NativeProvider`] (`TelemetryProvider`, runs on the sampler's worker thread):
//!   sysinfo for the cross-platform base (CPU load and clocks, memory and swap, processes,
//!   volumes, interfaces, temperatures, users, uptime) plus the per-OS module for what
//!   sysinfo lacks: fine-grained process start stamps, the kernel CPU split, memory
//!   composition and pressure, thread counts, Application detection, core classes and
//!   caches. Rates are `Unavailable` on the first sample and computed over the time since
//!   the previous one after that. Any subsystem that fails a tick makes the provider's
//!   health `Degraded` with a description; a failed process listing returns
//!   `processes: Unavailable` (the producer carries the last table forward and the health
//!   tells the UI it is stale).
//! - [`NativeServices`] (`PlatformServices`, `is_demo() == false`): end a process after
//!   re-checking its identity, open URLs.
//!
//! The halves share an `Arc<Mutex<Shared>>` (see `taskmanager_core::platform`): the
//! provider records which published keys carry a fallback start stamp, and the services
//! refuse to act on those keys (we could not read the process's identity, so we cannot
//! verify it before acting).
//!
//! `Instant` is `std::time::Instant`: on native targets the core's `web_time::Instant` is
//! a re-export of it.
//!
//! Per-OS code lives in `macos.rs`, `windows.rs` and `linux.rs` (the items each provides
//! are listed in [`os_api`]); `unix.rs` holds what macOS and Linux share.

mod devices;
mod gpu;
mod inventory;
mod machine;
mod os_api;
mod paging;
mod power;
#[cfg(any(target_os = "linux", all(test, unix)))]
mod proc_task;
mod processes;
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
mod ram;
mod rates;
mod stats;
#[cfg(any(test, target_os = "linux", windows))]
mod topology;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(all(test, unix, not(target_os = "linux")))]
#[path = "linux/storage.rs"]
mod linux_storage;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "linux")]
use linux as os;
#[cfg(target_os = "macos")]
use macos as os;
#[cfg(windows)]
use windows as os;

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
compile_error!("TaskManager's native platform supports macOS, Windows and Linux only");

use std::collections::HashSet;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use sysinfo::{CpuRefreshKind, DiskRefreshKind, Disks, System, Users};
use taskmanager_core::telemetry::{CoreSample, CpuSample, MemorySample};
use taskmanager_core::{
    ActionError, MachineInfo, PlatformServices, ProcessKey, ProviderHealth, Reading, Snapshot,
    TelemetryProvider,
};

use devices::DeviceSampler;
use processes::ProcessSampler;

/// Build the native provider and services over one shared state.
pub fn native_platform() -> (NativeProvider, NativeServices) {
    let shared = Arc::new(Mutex::new(Shared::default()));
    let provider = NativeProvider::new(Arc::clone(&shared));
    (provider, NativeServices { shared })
}

/// What the provider and services share.
#[derive(Debug, Default)]
struct Shared {
    /// Keys in the latest table whose start stamp is a fallback (see `processes`).
    fallback_keys: HashSet<ProcessKey>,
}

/// Lock the shared state; a panic elsewhere while holding it leaves plain data behind, so
/// a poisoned lock is still usable.
fn lock(shared: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The native telemetry provider.
pub struct NativeProvider {
    shared: Arc<Mutex<Shared>>,
    sys: System,
    disks: Disks,
    #[cfg(not(target_os = "linux"))]
    networks: sysinfo::Networks,
    components: devices::Temperatures,
    users: Users,
    graphics: gpu::Sampler,
    #[cfg(target_os = "macos")]
    residency: macos::residency::Sampler,
    #[cfg(target_os = "macos")]
    smc: macos::smc::Sampler,
    #[cfg(any(target_os = "macos", target_os = "linux", windows))]
    storage: os::storage::Sampler,
    kernel: os::KernelCpu,
    memory: os::MemoryExtras,
    threads: os::Threads,
    processes: ProcessSampler,
    devices: DeviceSampler,
    previous_at: Option<Instant>,
    health: ProviderHealth,
    /// `TASKMANAGER_STATS=1`: print per-sample timing ([`stats`]).
    stats: bool,
}

impl NativeProvider {
    fn new(shared: Arc<Mutex<Shared>>) -> Self {
        let mut sys = System::new();
        sys.refresh_cpu_list(CpuRefreshKind::nothing().with_frequency());
        sys.refresh_memory();
        Self {
            shared,
            sys,
            disks: Disks::new_with_refreshed_list_specifics(DiskRefreshKind::everything()),
            #[cfg(not(target_os = "linux"))]
            networks: sysinfo::Networks::new_with_refreshed_list(),
            components: devices::Temperatures::default(),
            users: Users::new_with_refreshed_list(),
            graphics: gpu::Sampler::default(),
            #[cfg(target_os = "macos")]
            residency: macos::residency::Sampler::default(),
            #[cfg(target_os = "macos")]
            smc: macos::smc::Sampler::default(),
            #[cfg(any(target_os = "macos", target_os = "linux", windows))]
            storage: os::storage::Sampler::default(),
            kernel: os::KernelCpu::new(),
            memory: os::MemoryExtras::new(),
            threads: os::Threads::new(),
            processes: ProcessSampler::new(),
            devices: DeviceSampler::default(),
            previous_at: None,
            health: ProviderHealth::Healthy,
            stats: stats::stats_enabled(std::env::var(stats::STATS_ENV).ok().as_deref()),
        }
    }

    fn sample_disks(
        &mut self,
        elapsed: Option<Duration>,
    ) -> Vec<taskmanager_core::telemetry::DiskSample> {
        #[cfg(any(target_os = "macos", target_os = "linux", windows))]
        if let Some(drives) = self.storage.sample(elapsed) {
            return drives;
        }
        self.devices.disks(&mut self.disks, elapsed)
    }

    /// CPU load (sysinfo), clocks and the kernel split (OS module). Load needs two
    /// readings, so it is `Unavailable` on the first sample.
    fn sample_cpu(&mut self, measured: bool, issues: &mut Vec<String>) -> CpuSample {
        #[cfg(windows)]
        if let Some(sample) = self.kernel.grouped_sample(issues) {
            return sample;
        }
        self.sys
            .refresh_cpu_specifics(CpuRefreshKind::nothing().with_cpu_usage().with_frequency());
        let kernel = self.kernel.sample().unwrap_or_else(|why| {
            issues.push(format!("kernel CPU time unavailable: {why}"));
            None
        });
        let cpus = self.sys.cpus();
        let clocks: Vec<f32> = cpus
            .iter()
            .map(|c| c.frequency() as f32)
            .filter(|f| *f > 0.0)
            .collect();
        let mut sample = CpuSample {
            // A nominal clock (macOS) would read as a misleading constant "speed".
            frequency_mhz: if clocks.is_empty() || !os::LIVE_CPU_FREQUENCY {
                Reading::Unavailable
            } else {
                Reading::Value(clocks.iter().sum::<f32>() / clocks.len() as f32)
            },
            ..CpuSample::default()
        };
        if !measured {
            sample.per_cpu = vec![CoreSample::default(); cpus.len()];
            return sample;
        }
        let total = self.sys.global_cpu_usage().clamp(0.0, 100.0);
        sample.total_pct = Reading::Value(total);
        // Kernel time is part of utilisation; the two come from different counters, so
        // clamp the kernel share to the load it belongs to.
        sample.kernel_pct = kernel
            .as_ref()
            .and_then(|k| k.total)
            .map(|k| k.min(total))
            .into();
        sample.per_cpu = cpus
            .iter()
            .enumerate()
            .map(|(i, cpu)| {
                let util = cpu.cpu_usage().clamp(0.0, 100.0);
                let kernel_pct = kernel
                    .as_ref()
                    .filter(|k| k.per_cpu.len() == cpus.len())
                    .and_then(|k| k.per_cpu.get(i).copied().flatten())
                    .map(|k| k.min(util));
                CoreSample {
                    util_pct: Reading::Value(util),
                    kernel_pct: kernel_pct.into(),
                }
            })
            .collect();
        sample
    }

    /// On macOS one Mach reply supplies both the RAM readings and the page
    /// counters. Asking sysinfo to sample RAM too can return cached VM data.
    fn sample_memory(&mut self, issues: &mut Vec<String>) -> MemorySample {
        if cfg!(target_os = "macos") && self.sys.total_memory() > 0 {
            self.sys
                .refresh_memory_specifics(sysinfo::MemoryRefreshKind::nothing().with_swap());
        } else {
            self.sys.refresh_memory();
        }
        let total = self.sys.total_memory();
        if total == 0 {
            // Do not bridge a failed tick with the next interval's page deltas.
            self.memory = os::MemoryExtras::new();
            issues.push("memory counters unavailable".into());
            return MemorySample::default();
        }
        let mut memory = MemorySample {
            total: Reading::Value(total),
            #[cfg(not(target_os = "macos"))]
            used: Reading::Value(self.sys.used_memory().min(total)),
            #[cfg(not(target_os = "macos"))]
            available: Reading::Value(self.sys.available_memory()),
            swap_total: Reading::Value(self.sys.total_swap()),
            swap_used: Reading::Value(self.sys.used_swap()),
            ..MemorySample::default()
        };
        if let Err(why) = self.memory.fill(&mut memory) {
            issues.push(format!("memory: {why}"));
        }
        memory
    }
}

impl TelemetryProvider for NativeProvider {
    fn machine_info(&mut self) -> MachineInfo {
        // Brand, vendor and core count come from the CPU list read at start-up. Re-listing
        // CPUs here would recreate sysinfo's per-CPU state and turn the next load reading
        // into an average since boot.
        if !cfg!(target_os = "macos") || self.sys.total_memory() == 0 {
            self.sys.refresh_memory();
        }
        self.disks
            .refresh_specifics(true, DiskRefreshKind::everything());
        #[cfg(target_os = "linux")]
        let networks = linux::network::inventory();
        #[cfg(not(target_os = "linux"))]
        let networks = {
            self.networks.refresh(true);
            devices::net_infos(&self.networks)
        };
        let mut info = machine::read_machine_info(&self.sys, &self.disks, networks);
        #[cfg(windows)]
        self.kernel.configure(&info.cpu);
        info.sensors = self.components.inventory();
        info.gpus = self.graphics.discover();
        #[cfg(target_os = "macos")]
        {
            info.npus = macos::neural::inventory();
            self.smc.discover(&mut info.sensors);
            self.residency.discover(&mut info);
        }
        #[cfg(any(target_os = "macos", target_os = "linux", windows))]
        self.storage.discover(&mut info.disks);
        info
    }

    fn sample(&mut self, now: Instant) -> Snapshot {
        let elapsed = self.previous_at.map(|at| now.saturating_duration_since(at));
        self.previous_at = Some(now);
        let mut snapshot = Snapshot::new(now);
        snapshot.elapsed = elapsed.unwrap_or_default();
        let mut issues = Vec::new();
        let mut timer = stats::SampleTimer::start(self.stats);

        snapshot.cpu = self.sample_cpu(elapsed.is_some(), &mut issues);
        #[cfg(target_os = "linux")]
        {
            snapshot.io_blocked = Some(self.kernel.blocked);
            snapshot.cpu_demand = Some(taskmanager_core::telemetry::CpuDemand::Runnable(
                self.kernel.demand,
            ));
        }
        #[cfg(windows)]
        {
            snapshot.cpu_demand = Some(taskmanager_core::telemetry::CpuDemand::Queued(
                self.kernel.demand,
            ));
        }
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        {
            snapshot.load_average = unix::load_average();
        }
        timer.mark("cpu");
        snapshot.memory = self.sample_memory(&mut issues);
        #[cfg(target_os = "linux")]
        os::stalls(&mut snapshot);
        timer.mark("memory");
        snapshot.gpus = self.graphics.sample();
        timer.mark("gpu");
        let threads = self.threads.sample().map_err(|why| {
            issues.push(format!("thread count unavailable: {why}"));
        });
        let threads = threads.ok();
        timer.mark("threads");
        let thread_total = threads.as_ref().map_or(Reading::Unavailable, |t| t.total);
        match self.processes.sample(
            &mut self.sys,
            &mut self.users,
            threads.as_ref(),
            elapsed,
            &mut issues,
        ) {
            Ok(listing) => {
                snapshot.thread_count = if thread_total.is_value() {
                    thread_total
                } else {
                    listing.thread_sum.into()
                };
                let table = listing.table;
                #[cfg(windows)]
                let table = self.graphics.annotate(table, &listing.fallback_keys);
                lock(&self.shared).fallback_keys = listing.fallback_keys;
                snapshot.processes = Reading::Value(table.estimate_energy());
            }
            Err(why) => {
                #[cfg(windows)]
                self.graphics.reset_processes();
                issues.push(why);
                snapshot.thread_count = thread_total;
                snapshot.processes = Reading::Unavailable;
            }
        }
        timer.mark("processes");
        snapshot.disks = self.sample_disks(elapsed);
        timer.mark("disks");
        #[cfg(target_os = "linux")]
        {
            snapshot.networks = self.devices.networks(elapsed);
        }
        #[cfg(not(target_os = "linux"))]
        {
            snapshot.networks = self.devices.networks(&mut self.networks, elapsed);
        }
        timer.mark("networks");
        #[cfg(not(target_os = "macos"))]
        {
            snapshot.sensors = self.components.sample(now);
            timer.mark("sensors");
        }
        // Keep IOReport close to process collection on macOS. Waiting for
        // HID temperatures first increases CPU time on Apple silicon.
        #[cfg(target_os = "macos")]
        {
            self.residency.sample(&mut snapshot.sensors);
            timer.mark("residency");
        }
        snapshot.power = power::sample();
        timer.mark("power");
        #[cfg(target_os = "macos")]
        {
            self.smc.sample(now, &mut snapshot);
            timer.mark("smc");
            // Keep the original order in snapshots and saved recordings.
            let mut temperatures = self.components.sample(now);
            temperatures.append(&mut snapshot.sensors);
            snapshot.sensors = temperatures;
            timer.mark("sensors");
        }
        snapshot.uptime = match System::uptime() {
            0 => Reading::Unavailable,
            secs => Reading::Value(Duration::from_secs(secs)),
        };

        self.health = if issues.is_empty() {
            ProviderHealth::Healthy
        } else {
            ProviderHealth::Degraded(issues.join("; "))
        };
        timer.finish();
        snapshot
    }

    fn health(&self) -> ProviderHealth {
        self.health.clone()
    }
}

/// The native platform services.
pub struct NativeServices {
    shared: Arc<Mutex<Shared>>,
}

/// Re-read both identity and path on the worker. A process can replace its
/// executable without changing PID or creation stamp on Unix.
fn verified_executable(key: ProcessKey, expected: &str) -> Result<std::path::PathBuf, ActionError> {
    let check = || {
        let id = os::read_identity(key.pid.0).map_err(os_api::StampError::into_action_error)?;
        if id.stamp == key.start_time {
            Ok(())
        } else {
            Err(ActionError::IdentityChanged)
        }
    };
    check()?;
    // Darwin reports the resolved executable even if argv used a symlink.
    // Compare a fresh read from the same source as the table.
    #[cfg(target_os = "macos")]
    let mut buffer = [0; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    #[cfg(target_os = "macos")]
    let path = os::listing::executable(key.pid.0, &mut buffer).ok_or(ActionError::NotFound)?;
    #[cfg(not(target_os = "macos"))]
    let mut system = System::new();
    #[cfg(not(target_os = "macos"))]
    let path = {
        use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, UpdateKind};
        let pid = sysinfo::Pid::from_u32(key.pid.0);
        system.refresh_processes_specifics(
            ProcessesToUpdate::Some(&[pid]),
            true,
            ProcessRefreshKind::nothing()
                .without_tasks()
                .with_exe(UpdateKind::Always),
        );
        system
            .process(pid)
            .and_then(|p| p.exe())
            .ok_or(ActionError::NotFound)?
    };
    if !path.is_absolute() || path.to_string_lossy() != expected {
        return Err(ActionError::Failed("executable path changed".into()));
    }
    if !path.is_file() {
        return Err(ActionError::NotFound);
    }
    check()?;
    Ok(path.to_path_buf())
}

impl PlatformServices for NativeServices {
    #[cfg(any(target_os = "macos", target_os = "linux", windows))]
    fn process_icons(&self) -> Option<taskmanager_core::platform::inventory::apps::ProcessIcons> {
        inventory::process_icons()
    }

    fn supports_reveal(&self) -> bool {
        true
    }

    #[cfg(target_os = "macos")]
    fn reveal_driver(
        &self,
        id: String,
        path: String,
        reply: std::sync::mpsc::Sender<Result<(), ActionError>>,
    ) {
        std::thread::spawn(move || {
            let result = inventory::drivers::verified(&id, &path)
                .ok_or(ActionError::PermissionDenied)
                .and_then(|p| opener::reveal(p).map_err(|e| ActionError::Failed(e.to_string())));
            let _ = reply.send(result);
            agg_gui::animation::signal_async_state_change();
        });
    }
    fn reveal_executable(
        &self,
        key: ProcessKey,
        path: String,
        reply: std::sync::mpsc::Sender<Result<(), ActionError>>,
    ) {
        if lock(&self.shared).fallback_keys.contains(&key) {
            let _ = reply.send(Err(ActionError::PermissionDenied));
            return;
        }
        std::thread::spawn(move || {
            let result = verified_executable(key, &path).and_then(|path| {
                opener::reveal(path).map_err(|e| ActionError::Failed(e.to_string()))
            });
            let _ = reply.send(result);
            agg_gui::animation::signal_async_state_change();
        });
    }

    #[cfg(windows)]
    fn supports_inventory_settings(
        &self,
        page: taskmanager_core::platform::inventory::Request,
    ) -> bool {
        use taskmanager_core::platform::inventory::Request;
        matches!(page, Request::Startup | Request::Applications)
    }

    #[cfg(windows)]
    fn open_inventory_settings(
        &self,
        page: taskmanager_core::platform::inventory::Request,
        reply: std::sync::mpsc::Sender<bool>,
    ) {
        use taskmanager_core::platform::inventory::Request;
        let uri = match page {
            Request::Startup => "ms-settings:startupapps",
            Request::Applications => "ms-settings:appsfeatures",
            _ => {
                let _ = reply.send(false);
                return;
            }
        };
        std::thread::spawn(move || {
            let _ = reply.send(opener::open(uri).is_ok());
            agg_gui::animation::signal_async_state_change();
        });
    }

    #[cfg(any(target_os = "macos", target_os = "linux", windows))]
    fn change_startup(
        &self,
        change: taskmanager_core::platform::inventory::StartupChange,
        reply: taskmanager_core::platform::inventory::Reply,
    ) {
        std::thread::spawn(move || {
            #[cfg(target_os = "macos")]
            use inventory::launch as startup;
            #[cfg(windows)]
            use inventory::windows::logon as startup;
            #[cfg(target_os = "linux")]
            use inventory::xdg as startup;
            let _ = reply.send(startup::change(change));
            agg_gui::animation::signal_async_state_change();
        });
    }

    #[cfg(any(target_os = "macos", target_os = "linux", windows))]
    fn change_service(
        &self,
        change: taskmanager_core::platform::inventory::ServiceChange,
        reply: taskmanager_core::platform::inventory::Reply,
    ) {
        std::thread::spawn(move || {
            let _ = reply.send(inventory::jobs::change(change));
            agg_gui::animation::signal_async_state_change();
        });
    }
    #[cfg(any(target_os = "macos", target_os = "linux", windows))]
    fn uninstall(
        &self,
        removal: taskmanager_core::platform::inventory::apps::Removal,
        reply: taskmanager_core::platform::inventory::Reply,
    ) {
        std::thread::spawn(move || {
            #[cfg(target_os = "macos")]
            use inventory::apps::uninstall;
            #[cfg(target_os = "linux")]
            use inventory::linux::uninstall;
            #[cfg(windows)]
            use inventory::windows::uninstall;
            let _ = reply.send(uninstall(removal));
            agg_gui::animation::signal_async_state_change();
        });
    }
    #[cfg(target_os = "linux")]
    fn refresh_services(
        &self,
        manager: &str,
        name: &str,
        reply: taskmanager_core::platform::inventory::Reply,
    ) {
        // A same-named system service must never trigger a user unit lookup.
        let target = (manager == "systemd · user").then(|| name.to_owned());
        std::thread::spawn(move || {
            let _ = reply.send(inventory::linux::jobs(target.as_deref()));
            agg_gui::animation::signal_async_state_change();
        });
    }
    fn request_inventory(
        &self,
        request: taskmanager_core::platform::inventory::Request,
        reply: taskmanager_core::platform::inventory::Reply,
    ) {
        std::thread::spawn(move || {
            let _ = reply.send(inventory::read(request));
            agg_gui::animation::signal_async_state_change();
        });
    }
    fn is_demo(&self) -> bool {
        false
    }

    fn closes_window(&self) -> bool {
        cfg!(windows)
    }

    /// Re-read the target's start stamp, refuse if it changed (or the process is gone),
    /// then use the requested action. A Windows close request never escalates
    /// to a forced quit.
    ///
    /// A key whose stamp is a fallback (the OS refused to tell us the process's creation
    /// time: Windows protected processes) is refused with `PermissionDenied`: we cannot
    /// verify its identity, and the OS would not let us end it anyway.
    fn end_process(&self, key: ProcessKey, force: bool) -> Result<(), ActionError> {
        if lock(&self.shared).fallback_keys.contains(&key) {
            return Err(ActionError::PermissionDenied);
        }
        os::end_verified(key, force)
    }

    /// Open an `http`/`https` URL in the user's browser; other schemes are refused so
    /// this cannot be used to launch files or programs.
    fn open_url(&self, url: &str) -> Result<(), ActionError> {
        let lower = url.trim_start().to_ascii_lowercase();
        if !(lower.starts_with("https://") || lower.starts_with("http://")) {
            return Err(ActionError::Unsupported);
        }
        opener::open_browser(url).map_err(|e| ActionError::Failed(e.to_string()))
    }
}

#[cfg(test)]
mod tests;
