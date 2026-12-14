//! Session-wide sensor extremes and a bounded flight recording.
//! Chart frames accompany shared snapshots held by the recorder.
use crate::{telemetry::SensorKind, AppState, Reading, Snapshot};
use std::{
    cell::RefMut,
    collections::{BTreeMap, VecDeque},
};

#[derive(Clone)]
pub struct Sensor {
    pub name: String,
    pub kind: SensorKind,
    pub current: Reading<f32>,
    pub previous: Reading<f32>,
    pub range: Option<(f32, f32)>,
}

pub type Frame = [Reading<f32>; 12];
pub const LIMIT: usize = 3600;
pub(crate) struct BenchmarkResult {
    pub kind: usize,
    pub value: f64,
    pub other: f64,
    pub workers: usize,
    pub source: Option<String>,
}

#[derive(Default)]
pub struct Diagnostics {
    pub sensors: BTreeMap<String, Sensor>,
    pub live: VecDeque<Frame>,
    pub live_count: u64,
    pub tape: Vec<Frame>,
    pub recording: bool,
    pub playing: bool,
    pub cursor: Option<usize>,
    pub version: u64,
    pub scans: VecDeque<(
        crate::platform::disk::Target,
        crate::platform::inventory::Report,
    )>,
    pub last_suite: Option<[f64; 3]>,
    pub(crate) scores: VecDeque<BenchmarkResult>,
}

impl Diagnostics {
    pub fn observe(&mut self, s: &Snapshot) {
        use SensorKind::*;
        for sensor in self.sensors.values_mut() {
            sensor.previous = sensor.current;
            sensor.current = Reading::Unavailable;
        }
        let mut put = |key: String, name: &str, kind: SensorKind, value: Reading<f32>| {
            // A channel joins the tree on its first measurement. A later
            // gap leaves the measured range intact and the current cell empty.
            let Some(v) = value.into_value().filter(|v| v.is_finite()) else {
                return;
            };
            let row = self.sensors.entry(key).or_insert_with(|| Sensor {
                name: name.into(),
                kind,
                current: value,
                previous: Reading::Unavailable,
                range: None,
            });
            row.current = value;
            let (lo, hi) = row.range.unwrap_or((v, v));
            row.range = Some((lo.min(v), hi.max(v)));
        };
        put("0".into(), "System power", Power, s.power.system_w);
        put("1".into(), "Battery", Utilization, s.power.battery_pct);
        put("2".into(), "CPU frequency", Clock, s.cpu.frequency_mhz);
        put(
            "3".into(),
            "CPU temperature",
            Temperature,
            s.cpu.temperature_c,
        );
        put("4".into(), "CPU power", Power, s.cpu.power_w);
        put("5".into(), "CPU utilization", Utilization, s.cpu.total_pct);
        put("6".into(), "Kernel time", Utilization, s.cpu.kernel_pct);
        for (index, core) in s.cpu.per_cpu.iter().enumerate() {
            put(
                format!("cpu/{index:05}"),
                &format!("Logical CPU {index}"),
                Utilization,
                core.util_pct,
            );
        }
        for (index, gpu) in s.gpus.iter().enumerate() {
            put(
                format!("gpu/{}", gpu.id),
                &format!("GPU {index}"),
                Utilization,
                gpu.util_pct,
            );
            for (&class, &value) in &gpu.queues {
                put(
                    format!("gpu/{}/{class:?}", gpu.id),
                    &format!("GPU {index} · {}", class.label()),
                    Utilization,
                    Reading::Value(value),
                );
            }
            if let Some(engines) = &gpu.engines {
                put(
                    format!("gpu/{}/renderer", gpu.id),
                    &format!("GPU {index} · Renderer"),
                    Utilization,
                    engines.renderer_pct,
                );
                put(
                    format!("gpu/{}/tiler", gpu.id),
                    &format!("GPU {index} · Tiler"),
                    Utilization,
                    engines.tiler_pct,
                );
            }
        }
        for disk in &s.disks {
            put(
                format!("disk/{}", disk.id),
                &format!("Disk · {}", disk.id),
                Utilization,
                disk.active_pct,
            );
        }
        for sensor in &s.sensors {
            put(
                format!("sensor/{}", sensor.id),
                &sensor.id,
                sensor.kind,
                sensor.value,
            );
        }
        let memory = match (s.memory.used, s.memory.total) {
            (Reading::Value(n), Reading::Value(t)) if t > 0 => {
                Reading::Value(100. * n as f32 / t as f32)
            }
            _ => Reading::Unavailable,
        };
        // Keep alternatives for hosts without accelerator and power counters.
        // Missing data is never substituted into a different series.
        let traffic = |rx: bool| {
            let mut total = 0.;
            for link in &s.networks {
                match if rx { link.rx_bps } else { link.tx_bps } {
                    Reading::Value(v) => total += v,
                    _ => return Reading::Unavailable,
                }
            }
            if s.networks.is_empty() {
                Reading::Unsupported
            } else {
                Reading::Value((total / 1024.) as f32)
            }
        };
        let frame = [
            s.cpu.total_pct,
            s.gpus.first().map_or(Reading::Unsupported, |g| g.util_pct),
            s.npus
                .first()
                .map_or(Reading::Unsupported, |n| n.active_pct),
            s.power.system_w,
            s.cpu.temperature_c,
            memory,
            s.cpu.kernel_pct,
            s.process_count.map(|n| n as f32),
            traffic(true),
            traffic(false),
            // Report the busiest measured video engine on the graphed adapter.
            s.gpus
                .first()
                .and_then(|gpu| {
                    gpu.queues
                        .iter()
                        .filter(|(kind, value)| kind.is_media() && value.is_finite())
                        .map(|(_, &value)| value)
                        .reduce(f32::max)
                })
                .into(),
            // Never mix time above VMIN with measured video utilization.
            s.sensors
                .iter()
                .filter(|sensor| {
                    sensor.kind == Residency
                        && crate::telemetry::media_floor_key(&sensor.id).is_some()
                })
                .filter_map(|s| s.value.into_value())
                .filter(|v| (0.0..=100.).contains(v))
                .reduce(f32::max)
                .into(),
        ];
        self.live_count += 1;
        if self.live.len() == 960 {
            self.live.pop_front();
        }
        self.live.push_back(frame);
        if self.recording {
            self.tape.push(frame);
            if self.tape.len() >= LIMIT {
                self.recording = false;
                self.cursor = Some(LIMIT - 1);
            }
        }
        if self.cursor.is_none() || self.recording {
            self.version += 1;
        }
    }
    pub fn reset(&mut self) {
        for row in self.sensors.values_mut() {
            row.range = row
                .current
                .into_value()
                .filter(|v| v.is_finite())
                .map(|x| (x, x));
        }
    }
    pub fn toggle(&mut self) {
        self.playing = false;
        self.recording = !self.recording;
        if self.recording {
            self.cursor = None;
            self.tape.clear();
            if let Some(last) = self.live.back() {
                self.tape.push(*last);
            }
        } else {
            self.cursor = self.tape.len().checked_sub(1);
        }
    }
}

impl AppState {
    pub(crate) fn diagnostics(&self) -> RefMut<'_, Diagnostics> {
        self.inner.diagnostics.borrow_mut()
    }
    pub(crate) fn edit_diagnostics(&self, edit: impl FnOnce(&mut Diagnostics)) {
        let mut d = self.diagnostics();
        edit(&mut d);
        d.version += 1;
        drop(d);
        self.sync_recorder();
        agg_gui::animation::request_draw();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn measurements_open_a_channel_and_gaps_break_interpolation() {
        let mut d = Diagnostics::default();
        let mut s = Snapshot::new(agg_gui::clock::now());
        s.cpu.per_cpu.push(Default::default());
        d.observe(&s);
        assert!(d.sensors.is_empty());
        for n in [80., 0., 35.] {
            s.cpu.per_cpu[0].util_pct = Reading::Value(n);
            d.observe(&s);
        }
        let cpu = &d.sensors["cpu/00000"];
        assert_eq!(cpu.previous, Reading::Value(0.));
        assert_eq!(cpu.range, Some((0., 80.)));
        s.cpu.per_cpu[0].util_pct = Reading::Unavailable;
        d.observe(&s);
        let cpu = &d.sensors["cpu/00000"];
        assert_eq!(cpu.range, Some((0., 80.)));
        assert_eq!(cpu.current, Reading::Unavailable);
        s.cpu.per_cpu[0].util_pct = Reading::Value(50.);
        d.observe(&s);
        assert_eq!(d.sensors["cpu/00000"].previous, Reading::Unavailable);
        d.reset();
        assert_eq!(d.sensors["cpu/00000"].range, Some((50., 50.)));
    }
}
