//! Shared definitions for Performance and Summary. Each chart has an explicit
//! unit and range, and each device references the same series on both pages.

mod network;
mod storage;
use super::{display, percent};
use crate::format::{format_bytes, format_rate, format_temperature, format_uptime};
use crate::settings::Settings;
use crate::telemetry::{MemorySample, PressureLevel, SensorKind};
use crate::theme::Channel;
use crate::ui::instruments::TraceGraph;
use crate::{Reading, SeriesId as Id, Snapshot, TelemetryState};

/// The byte counters and the reported line rates use different units.
#[derive(Clone, Copy)]
pub struct Direction {
    pub speed: u64,
    pub level: Reading<f32>,
    pub previous: Reading<f32>,
}

impl Direction {
    fn new(speed: u64, rate: Reading<f64>, id: &Id, data: &TelemetryState) -> Self {
        let percent = |bytes: f64| {
            let used = (bytes * 800. / speed as f64) as f32;
            (used.is_finite() && used >= 0.).then_some(used).into()
        };
        let previous = data
            .history()
            .get(id)
            .and_then(|h| h.iter().rev().nth(1))
            .unwrap_or_default()
            .map(f64::from);
        Self {
            speed,
            level: rate.and_then(percent),
            previous: previous.and_then(percent),
        }
    }
}

pub fn link_percent(value: Reading<f32>) -> String {
    match value {
        Reading::Value(p) if p > 0. && p < 0.1 => "<0.1%".into(),
        _ => percent(value),
    }
}

pub struct Device {
    pub link: Option<[Direction; 2]>,
    pub id: Id,
    sensor_kind: Option<SensorKind>,
    pub name: String,
    pub subtitle: String,
    pub channel: Channel,
    pub value: String,
    pub level: Reading<f32>,
    pub scale: String,
    pub traces: Vec<(Id, Channel, &'static str)>,
    pub stats: Vec<(&'static str, String)>,
    ceiling: f64,
    prior_ceiling: Option<f64>,
    // Some(Unavailable) keeps the activity scale across a sampling gap.
    previous_activity: Option<Reading<f32>>,
}

impl Device {
    fn new(id: Id, channel: Channel, name: &str, subtitle: String, level: Reading<f32>) -> Self {
        Self {
            link: None,
            id: id.clone(),
            sensor_kind: None,
            name: name.into(),
            subtitle,
            channel,
            value: percent(level),
            level,
            scale: "0–100%".into(),
            traces: vec![(id, channel, "Utilization")],
            stats: vec![],
            ceiling: 100.,
            prior_ceiling: None,
            previous_activity: None,
        }
    }
    fn stat(&mut self, key: &'static str, value: String) {
        self.stats.push((key, value));
    }
    fn scaled(&mut self, value: Reading<f64>, limit: f64, fmt: impl Fn(f64) -> String) {
        self.value = display(value, &fmt);
        self.level = value.map(|v| (100. * v / limit) as f32);
        self.ceiling = limit;
        self.scale = format!("0 – {}", fmt(limit));
    }
    pub fn meter_scale(&self, fonts: &super::Fonts) -> String {
        if self.previous_activity.is_some() {
            format!("{} · 0–100%", fonts.tr("Active time"))
        } else {
            self.scale.clone()
        }
    }
    // Start at the displayed level from the previous sample, including its scale.
    // Transfer meters show the faster direction and require both counters.
    pub fn previous_level(&self, data: &TelemetryState) -> Reading<f32> {
        if let Some(level) = self.previous_activity {
            return level;
        }
        let previous = |id: &Id| {
            data.history()
                .get(id)
                .and_then(|h| h.iter().rev().nth(1))
                .unwrap_or_default()
        };
        let value = match &self.id {
            Id::DiskRead(id) => previous(&self.id)
                .and_then(|a| previous(&Id::DiskWrite(id.clone())).map(|b| a.max(b))),
            Id::NetRx(id) => {
                previous(&self.id).and_then(|a| previous(&Id::NetTx(id.clone())).map(|b| a.max(b)))
            }
            _ => previous(&self.id),
        };
        let prior = self.prior_ceiling.unwrap_or(self.ceiling);
        if prior.is_finite() && prior > 0. {
            value.map(|v| (100. * f64::from(v) / prior) as f32)
        } else {
            Reading::Unavailable
        }
    }
    pub fn is_fan(&self) -> bool {
        self.sensor_kind == Some(SensorKind::Fan)
    }

    pub fn transfer_graph(
        &self,
        data: &TelemetryState,
        style: Settings,
        fonts: &super::Fonts,
    ) -> TraceGraph {
        let old = self.prior_ceiling.unwrap_or(self.ceiling);
        self.graph(data, style)
            .rate_axes(fonts, old, self.ceiling)
            .inspect(fonts, &data.timeline, data.history().get(&self.id))
    }
    pub fn fan_graph(
        &self,
        data: &TelemetryState,
        style: Settings,
        fonts: &crate::Fonts,
    ) -> TraceGraph {
        self.graph(data, style).on_dark_panel().count_axes(
            fonts,
            self.prior_ceiling.unwrap_or(self.ceiling),
            self.ceiling,
        )
    }

    pub fn power_graph(
        &self,
        data: &TelemetryState,
        style: Settings,
        fonts: &crate::Fonts,
    ) -> TraceGraph {
        self.graph(data, style).on_dark_panel().watt_axes(
            fonts,
            self.prior_ceiling.unwrap_or(self.ceiling),
            self.ceiling,
        )
    }
    pub fn graph(&self, data: &TelemetryState, style: Settings) -> TraceGraph {
        if matches!(self.id, Id::Hotspot | Id::Sensor(_)) && !self.is_fan() {
            return TraceGraph::new(self.channel)
                .styled(style)
                .sampled(data.sampled_at)
                .temperature(data.history().get(&self.id), None, false);
        }
        self.traces.iter().fold(
            TraceGraph::new(self.channel)
                .styled(style)
                .sampled(data.sampled_at),
            |graph, (id, c, _)| {
                graph.with_scale(
                    *c,
                    data.history().get(id),
                    self.prior_ceiling.unwrap_or(self.ceiling),
                    self.ceiling,
                )
            },
        )
    }
    pub fn key(&self) -> String {
        match &self.id {
            Id::CpuTotal => "cpu".into(),
            Id::MemoryUsed => "memory".into(),
            Id::DiskRead(id) => format!("disk-{id}"),
            Id::NetRx(id) => format!("net-{id}"),
            Id::GpuUtil(id) => format!("gpu-{id}"),
            Id::NpuActive(id) => format!("npu-{id}"),
            Id::SystemPower => "energy".into(),
            Id::Hotspot => "thermals".into(),
            Id::Sensor(id) => format!("sensor-{id}"),
            _ => format!("{:?}", self.id),
        }
    }
}

pub fn ratio(used: Reading<u64>, total: Reading<u64>) -> Reading<f32> {
    used.and_then(|u| {
        total.and_then(|t| {
            if t > 0 {
                Reading::Value(100. * u as f32 / t as f32)
            } else {
                Reading::Unavailable
            }
        })
    })
}

pub fn memory_pct(m: &MemorySample) -> Reading<f32> {
    ratio(m.used, m.total)
}

pub fn pressure(m: &MemorySample) -> String {
    display(m.pressure_level, |p| {
        match p {
            PressureLevel::Normal => "Normal",
            PressureLevel::Elevated => "Elevated",
            PressureLevel::Critical => "Critical",
        }
        .into()
    })
}

fn peak(data: &TelemetryState, ids: &[&Id], min: f64, style: Settings, prior: bool) -> f64 {
    ids.iter()
        .filter_map(|id| data.history().get(id))
        .flat_map(|h| {
            if prior {
                h.previous_window(style.columns(), style.regions()).0
            } else {
                style.visible(h)
            }
        })
        .filter_map(Reading::into_value)
        .map(f64::from)
        .fold(min, f64::max)
}

// Leave room above the trace and keep the scale steady across small changes.
pub(super) fn power_ceiling(data: &TelemetryState, id: &Id, style: Settings, prior: bool) -> f64 {
    let step = peak(data, &[id], 1., style, prior) * 1.05 / 4.;
    let unit = 10f64.powf(step.log10().floor());
    [1., 1.5, 2., 2.5, 3., 4., 5., 6., 8., 10.]
        .into_iter()
        .map(|n| n * unit)
        .find(|&n| n >= step)
        .unwrap_or(step)
        * 4.
}

pub fn previous_power(data: &TelemetryState, style: Settings) -> Reading<f32> {
    data.history()
        .get(&Id::SystemPower)
        .and_then(|h| h.iter().rev().nth(1))
        .unwrap_or_default()
        .map(|w| 100. * w / power_ceiling(data, &Id::SystemPower, style, true) as f32)
}

fn count<T: std::fmt::Display>(r: Reading<T>) -> String {
    display(r, |n| n.to_string())
}
fn mean_bytes(bytes: Reading<f64>, operations: Reading<f64>) -> Reading<u64> {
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

fn size(r: Reading<u64>) -> String {
    display(r, format_bytes)
}
fn watts(w: f64) -> String {
    format!("{w:.1} W")
}

pub fn devices(data: &TelemetryState, s: &Snapshot, style: Settings) -> Vec<Device> {
    let temp = |c| format_temperature(c, style.temperature);
    let m = data.machine();
    let mut cpu = Device::new(
        Id::CpuTotal,
        Channel::Cpu,
        "CPU",
        count(m.cpu.brand.as_ref()),
        s.cpu.total_pct,
    );
    cpu.traces.push((Id::CpuKernel, Channel::Kernel, "Kernel"));
    cpu.stat("Utilization", percent(s.cpu.total_pct));
    cpu.stat("Kernel", percent(s.cpu.kernel_pct));
    cpu.stat(
        "Speed",
        display(s.cpu.frequency_mhz, |mhz| format!("{:.2} GHz", mhz / 1000.)),
    );
    cpu.stat("Up time", display(s.uptime, format_uptime));
    cpu.stat("Processes", count(s.process_count));
    cpu.stat("Threads", count(s.thread_count));
    cpu.stat("Physical cores", count(m.cpu.physical_cores));
    cpu.stat(
        "Logical CPUs",
        if m.cpu.logical_cores == 0 {
            "Unavailable".into()
        } else {
            m.cpu.logical_cores.to_string()
        },
    );
    for (key, bytes) in [
        ("L1 cache", m.cpu.l1),
        ("L2 cache", m.cpu.l2),
        ("L3 cache", m.cpu.l3),
    ] {
        if bytes.is_value() {
            cpu.stat(key, size(bytes));
        }
    }
    if let Reading::Value(c) = s.cpu.temperature_c {
        cpu.stat("Temperature", temp(c.into()));
    }
    let nodes = m.cpu.numa_count();
    if nodes > 0 {
        cpu.stat("NUMA nodes", nodes.to_string());
    }
    if let Reading::Value(n) = m.cpu.sockets {
        cpu.stat("Sockets", n.to_string());
    }
    if let Reading::Value(mhz) = m.cpu.base_mhz {
        cpu.stat("Base speed", format!("{:.2} GHz", mhz / 1000.));
    }
    if let Reading::Value(vm) = m.cpu.is_vm {
        cpu.stat("Virtual machine", if vm { "Yes" } else { "No" }.into());
    }
    if let Reading::Value(support) = &m.cpu.virtualization {
        cpu.stat("Virtualization", support.clone());
    }
    let ram = &s.memory;
    let mut memory = Device::new(
        Id::MemoryUsed,
        Channel::Memory,
        "Memory",
        if !ram.used.is_value() && !ram.total.is_value() {
            size(ram.used)
        } else {
            format!(
                "{} / {}",
                style.language.text(&size(ram.used)),
                style.language.text(&size(ram.total))
            )
        },
        memory_pct(ram),
    );
    memory.ceiling = ram.total.value().copied().map_or(f64::NAN, |t| t as f64);
    memory.scale = format!("0 – {}", size(ram.total));
    memory.traces[0].2 = "In use";
    let [limit, commit_peak] =
        [ram.commit_limit, ram.commit_peak].map(|r| r.unwrap_or(Reading::Unsupported));
    for (key, val) in [
        ("In use", ram.used),
        ("Available", ram.available),
        ("Cached", ram.cached),
        ("Total", ram.total),
        ("Committed", ram.committed),
        ("Commit limit", limit),
        ("Peak commit", commit_peak),
        ("Compressed", ram.compressed),
        ("Wired", ram.wired),
        ("App memory", ram.app),
        ("Swap used", ram.swap_used),
        ("Swap total", ram.swap_total),
    ] {
        if !val.is_unsupported() {
            memory.stat(key, size(val));
        }
    }
    if let (Reading::Value(total), Reading::Value(used)) = (ram.swap_total, ram.swap_used) {
        if let Some(free) = total.checked_sub(used) {
            memory.stat("Swap available", format_bytes(free));
        }
    }
    memory.stat("Pressure", pressure(ram));
    memory.stat("Pressure load", percent(ram.pressure_pct));
    for (key, val) in [
        ("Type", count(m.memory.kind.as_ref())),
        (
            "Speed",
            display(m.memory.speed_mts, |n| format!("{n} MT/s")),
        ),
        ("Form factor", count(m.memory.form_factor.as_ref())),
        (
            "Slots used",
            m.memory.occupancy().map_or_else(
                || count(m.memory.slots_used),
                |(used, total)| format!("{used} / {total}"),
            ),
        ),
    ] {
        if val != "Unavailable" && val != "—" {
            memory.stat(key, val);
        }
    }
    let mut list = vec![cpu, memory];
    for (i, g) in m.gpus.iter().enumerate() {
        let sample = s.gpu(&g.id);
        let mut d = Device::new(
            Id::GpuUtil(g.id.clone()),
            Channel::Gpu,
            &format!("GPU {i}"),
            g.name.clone(),
            sample.map(|g| g.util_pct).unwrap_or_default(),
        );
        if !g.cores.is_unsupported() {
            d.stat("Cores", count(g.cores));
        }
        if let Some(g) = sample {
            if let Some(shared) = g.shared_used {
                d.traces[0].2 = "Busiest engine";
                d.stat("Dedicated", size(g.memory_used));
                d.stat("Shared memory", size(shared));
            } else {
                if !g.memory_used.is_unsupported() {
                    d.stat("Memory in use", size(g.memory_used));
                }
                if g.memory_total != Reading::Unsupported {
                    d.stat("Memory budget", size(g.memory_total));
                }
            }
        }
        if let Some(h) = data.history().get(&d.id) {
            d.stat("Minimum", percent(h.min().into()));
            d.stat("Maximum", percent(h.max().into()));
        }
        list.push(d);
    }
    for (i, n) in m.npus.iter().enumerate() {
        let mut d = Device::new(
            Id::NpuActive(n.id.clone()),
            Channel::Npu,
            &format!("NPU {i}"),
            n.name.clone(),
            s.npu(&n.id).map(|n| n.active_pct).unwrap_or_default(),
        );
        d.traces[0].2 = "Active residency";
        d.stat("Hardware blocks", count(n.blocks));
        if let Some([_, avg, peak]) = data
            .history()
            .get(&d.id)
            .and_then(|h| h.window_stats(style.columns(), style.regions()))
        {
            d.stat("Average", format!("{avg:.1}%"));
            d.stat("Peak", format!("{peak:.1}%"));
        }
        list.push(d);
    }
    for disk in &m.disks {
        let sample = s.disk(&disk.id);
        let kind = match disk.kind {
            crate::telemetry::DiskKind::Ssd => Some("SSD"),
            crate::telemetry::DiskKind::Hdd => Some("HDD"),
            crate::telemetry::DiskKind::Virtual => Some("Virtual disk"),
            crate::telemetry::DiskKind::Unknown => None,
        };
        let mut d = Device::new(
            Id::DiskRead(disk.id.clone()),
            Channel::Disk,
            &disk.name,
            disk.model
                .value()
                .filter(|model| **model != disk.name)
                .cloned()
                .or_else(|| kind.filter(|_| disk.name == disk.id).map(str::to_owned))
                .unwrap_or_else(|| disk.id.clone()),
            Reading::Unavailable,
        );
        let read = sample.map(|d| d.read_bps).unwrap_or_default();
        let write = sample.map(|d| d.write_bps).unwrap_or_default();
        transfer(
            data,
            &mut d,
            Id::DiskWrite(disk.id.clone()),
            read,
            write,
            ("Read", "Write"),
            style,
        );
        // Keep the read/write chart on its own adaptive byte scale. Only
        // switch the meter once the provider has actually measured busy time.
        if let Some(activity) = data
            .history()
            .get(&Id::DiskActive(disk.id.clone()))
            .filter(|h| h.values().any(f32::is_finite))
        {
            d.level = activity.latest().unwrap_or_default();
            d.value = percent(d.level);
            d.previous_activity = Some(activity.iter().rev().nth(1).unwrap_or_default());
        }
        d.stat("Capacity", size(disk.capacity));
        d.stat("Identifier", disk.id.clone());
        if let Some(kind) = kind {
            d.stat("Type", kind.into());
        }
        if disk.is_system {
            d.stat("System disk", "Yes".into());
        } else if m.disks.iter().any(|other| other.is_system) {
            d.stat("System disk", "No".into());
        }
        if let Some(s) = sample {
            d.stat("Total read", size(s.total_read));
            d.stat("Total written", size(s.total_written));
            storage::operations(&mut d, s);
        }
        list.push(d);
    }
    let has_watts = s.power.system_w.is_value()
        || data
            .history()
            .get(&Id::SystemPower)
            .is_some_and(|h| h.values().next().is_some());
    {
        let mut d = Device::new(
            Id::SystemPower,
            Channel::Energy,
            "Energy",
            "System power".into(),
            Reading::Unavailable,
        );
        if has_watts {
            d.traces[0].2 = "Power draw";
            d.prior_ceiling = Some(power_ceiling(data, &Id::SystemPower, style, true));
            d.scaled(
                s.power.system_w.map(f64::from),
                power_ceiling(data, &Id::SystemPower, style, false),
                watts,
            );
        } else {
            d.traces.clear();
            d.subtitle = "Power source".into();
            d.value = display(s.power.source, |source| match source {
                crate::telemetry::PowerSource::Ac => "AC power".into(),
                crate::telemetry::PowerSource::Battery => "Battery".into(),
            });
        }
        list.push(d);
    }
    let nets = m.ordered_networks();
    // Place the overview by the primary interface, ahead of virtual links.
    let mut thermal_index = list.len() + usize::from(!nets.is_empty());
    for n in nets {
        let net = s.network(&n.id);
        let mut d = Device::new(
            Id::NetRx(n.id.clone()),
            Channel::Network,
            &n.name,
            n.id.clone(),
            Reading::Unavailable,
        );
        let receive = net.map(|n| n.rx_bps).unwrap_or_default();
        let send = net.map(|n| n.tx_bps).unwrap_or_default();
        let tx_id = Id::NetTx(n.id.clone());
        if let Some((rx, tx)) = n.link_speeds() {
            d.link = Some([
                Direction::new(rx, receive, &d.id, data),
                Direction::new(tx, send, &tx_id, data),
            ]);
        }
        transfer(
            data,
            &mut d,
            tx_id,
            receive,
            send,
            ("Receive", "Send"),
            style,
        );
        network::stats(&mut d, n, net, data);
        list.push(d);
    }
    if m.sensors.iter().any(|s| s.kind == SensorKind::Temperature) {
        let mut d = Device::new(
            Id::Hotspot,
            Channel::Thermals,
            "Thermals",
            "Hotspot".into(),
            Reading::Unavailable,
        );
        d.scaled(s.hotspot().map(|(_, v)| f64::from(v)).into(), 110., temp);
        d.scale = format!("{} – {}", temp(0.), temp(110.));
        list.insert(thermal_index, d);
        thermal_index += 1;
    }
    for sensor in m.sensors.iter().filter(|s| s.kind == SensorKind::Fan) {
        let id = Id::Sensor(sensor.id.clone());
        let mut d = Device::new(
            id.clone(),
            Channel::Network,
            &sensor.name,
            "Fan speed".into(),
            Reading::Unavailable,
        );
        d.sensor_kind = Some(sensor.kind);
        let rpm = |n: f64| format!("{} RPM", n.round() as u32);
        let value = s
            .sensor(&sensor.id)
            .filter(|v| v.kind == SensorKind::Fan)
            .and_then(|v| v.value.into_value())
            .map(f64::from);
        // A stopped fan sits on the baseline. Ease the scale in steps of 1,000 RPM.
        let ceiling = |prior| {
            (peak(data, &[&id], 0., style, prior) * 1.05 / 1000.)
                .ceil()
                .max(3.)
                * 1000.
        };
        d.prior_ceiling = Some(ceiling(true));
        d.scaled(value.into(), ceiling(false), rpm);
        let stats = data
            .history()
            .get(&id)
            .and_then(|h| h.window_stats(style.columns(), style.regions()));
        for (i, key) in ["Minimum", "Average", "Maximum"].into_iter().enumerate() {
            d.stat(key, display(stats.map(|v| v[i]).into(), rpm));
        }
        list.insert(thermal_index, d);
        thermal_index += 1;
    }
    for sensor in m
        .sensors
        .iter()
        .filter(|s| s.kind == SensorKind::Temperature)
    {
        let mut d = Device::new(
            Id::Sensor(sensor.id.clone()),
            Channel::Thermals,
            &sensor.name,
            "Temperature".into(),
            Reading::Unavailable,
        );
        d.sensor_kind = Some(sensor.kind);
        let c = s
            .sensor(&sensor.id)
            .filter(|s| s.kind == SensorKind::Temperature)
            .map(|s| s.value.and_then(|v| v.is_finite().then_some(v).into()))
            .unwrap_or_default();
        d.scaled(c.map(f64::from), 110., temp);
        d.scale = format!("{} – {}", temp(0.), temp(110.));
        d.traces[0].2 = "Temperature";
        if let Some(h) = data.history().get(&d.id) {
            d.stat("Minimum", display(h.min().into(), |n| temp(n.into())));
            d.stat("Maximum", display(h.max().into(), |n| temp(n.into())));
        }
        list.push(d);
    }
    list
}

fn transfer(
    data: &TelemetryState,
    d: &mut Device,
    second: Id,
    a: Reading<f64>,
    b: Reading<f64>,
    (left, right): (&'static str, &'static str),
    style: Settings,
) {
    // Leave space for the tip and round up in quarter steps within each
    // power of two. Nearby peaks then share a stable, readable byte scale.
    let ceiling = |prior| {
        let target = (peak(data, &[&d.id, &second], 0., style, prior) * 1.05).max(1024.);
        let step = 2_f64.powi(target.log2().floor() as i32 - 2);
        (target / step).ceil() * step
    };
    let limit = ceiling(false);
    d.prior_ceiling = Some(ceiling(true));
    d.scaled(a.and_then(|a| b.map(|b| a.max(b))), limit, format_rate);
    d.traces[0].2 = left;
    d.traces.push((second, Channel::Thermals, right));
    d.stat(left, display(a, format_rate));
    d.stat(right, display(b, format_rate));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{telemetry::DiskSample, MachineInfo};
    use agg_gui::{clock, Framebuffer, GfxCtx, Rect, Widget};
    use std::sync::Arc;

    #[test]
    fn traffic_peaks_keep_space_above_the_line_and_small_fluctuations_share_a_scale() {
        let mut data = TelemetryState::with_default_capacity(Arc::new(MachineInfo::default()));
        let mut ceilings = vec![];
        for (generation, mb) in [(1, 4.19), (2, 4.22), (3, 5.20)] {
            let mut sample = Snapshot::new(clock::now());
            sample.generation = generation;
            let rate = Reading::Value(mb * 1048576.);
            sample.disks.push(DiskSample {
                id: "disk".into(),
                read_bps: rate,
                write_bps: Reading::Value(0.),
                ..Default::default()
            });
            data.ingest(Arc::new(sample));
            let mut d = Device::new(
                Id::DiskRead("disk".into()),
                Channel::Disk,
                "disk",
                String::new(),
                Reading::Unavailable,
            );
            transfer(
                &data,
                &mut d,
                Id::DiskWrite("disk".into()),
                rate,
                Reading::Value(0.),
                ("Read", "Write"),
                Settings::default(),
            );
            assert!(d.level.into_value().unwrap() < 98.);
            ceilings.push(d.ceiling);
        }
        assert_eq!(ceilings[0], ceilings[1]);
        assert!(ceilings[2] > ceilings[1]);
    }

    #[test]
    fn transfer_peak_changes_do_not_move_the_first_frame() {
        let _clock = clock::scoped_virtual(None);
        let mut data = TelemetryState::with_default_capacity(Arc::new(MachineInfo::default()));
        let mut before = vec![];
        let mut previous = Reading::Unavailable;
        for generation in 1..=61 {
            let mut sample = Snapshot::new(clock::now());
            sample.generation = generation;
            sample.disks.push(DiskSample {
                id: "disk".into(),
                read_bps: Reading::Value(if generation == 61 { 8192. } else { 1024. }),
                write_bps: Reading::Value(512.),
                ..Default::default()
            });
            data.ingest(Arc::new(sample));
            if generation == 60 {
                clock::advance(std::time::Duration::from_secs(1));
            }
            if generation >= 60 {
                let mut d = Device::new(
                    Id::DiskRead("disk".into()),
                    Channel::Disk,
                    "disk",
                    String::new(),
                    Reading::Unavailable,
                );
                let sample = &data.latest().unwrap().disks[0];
                transfer(
                    &data,
                    &mut d,
                    Id::DiskWrite("disk".into()),
                    sample.read_bps,
                    sample.write_bps,
                    ("Read", "Write"),
                    Settings::default(),
                );
                let mut graph = d.graph(&data, Settings::default());
                graph.set_bounds(Rect::new(0., 0., 320., 120.));
                let mut fb = Framebuffer::new(320, 120);
                graph.paint(&mut GfxCtx::new(&mut fb));
                if generation == 60 {
                    before = fb.pixels_flipped();
                    previous = d.level;
                    assert_eq!(previous, Reading::Value(80.));
                } else {
                    assert!(
                        fb.pixels_flipped() == before,
                        "chart jumped to the new scale before the slide"
                    );
                    assert_eq!(d.previous_level(&data), previous);
                }
            }
        }
    }
}
