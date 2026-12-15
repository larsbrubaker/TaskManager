//! Sparse columns start when a device first appears. A seek copies just the
//! visible history and restores sensor ranges from the nearest checkpoint.
use super::{
    diagnostics::{Diagnostics, Frame, Sensor},
    recorder::{Trace, MAX_FRAMES, MAX_ROWS},
};
use crate::{telemetry::snapshot_series, Reading, SeriesId, Snapshot, TelemetryState};
use std::collections::BTreeMap;

const BLOCK: usize = 64;
const WINDOW: usize = 960;
const MAX_COLUMNS: usize = 4096;

#[derive(Default)]
pub(super) struct Index {
    columns: BTreeMap<SeriesId, (usize, Vec<Reading<f32>>)>,
    ranges: Vec<BTreeMap<String, Sensor>>,
    charts: Diagnostics,
    count: usize,
    network: crate::telemetry::network_rates::NetworkRates,
}
impl Index {
    pub fn append(&mut self, s: &Snapshot) -> Result<Frame, String> {
        let mut points = snapshot_series(s);
        self.network.append(s, &mut points);
        if points.len() > MAX_COLUMNS
            || (self.columns.len() + points.len() > MAX_COLUMNS
                && self.columns.len()
                    + points
                        .iter()
                        .filter(|(key, _)| !self.columns.contains_key(key))
                        .count()
                    > MAX_COLUMNS)
        {
            return Err("Too many recorded sensor channels".into());
        }
        if self.count.is_multiple_of(BLOCK) {
            self.ranges.push(self.charts.sensors.clone());
        }
        for (id, value) in points {
            let (first, values) = self
                .columns
                .entry(id)
                .or_insert_with(|| (self.count, Vec::new()));
            let offset = self.count - *first;
            if values.len() <= offset {
                values.resize(offset, Reading::Unavailable);
                values.push(value);
            }
        }
        self.charts.observe(s);
        self.count += 1;
        self.charts
            .live
            .back()
            .copied()
            .ok_or_else(|| "Missing chart frame".into())
    }
    pub fn seek(&self, trace: &Trace, i: usize) -> (TelemetryState, Diagnostics) {
        let mut sensors = Diagnostics {
            sensors: self.ranges[i / BLOCK].clone(),
            ..Default::default()
        };
        for s in &trace.samples[i / BLOCK * BLOCK..=i] {
            sensors.observe(s);
        }
        let data = TelemetryState::recorded(
            trace.machine.clone(),
            &trace.samples,
            i,
            WINDOW,
            &self.columns,
        );
        (data, sensors)
    }
}

/// Build on the file worker before exchanging the visible recording.
pub struct IndexedTrace {
    pub(super) trace: Trace,
    pub(super) index: Index,
    pub(super) frames: Vec<Frame>,
}
impl IndexedTrace {
    pub fn new(trace: Trace) -> Result<Self, String> {
        if !(1..=MAX_FRAMES).contains(&trace.samples.len()) {
            return Err("Invalid recording length".into());
        }
        let mut index = Index::default();
        let mut frames = Vec::with_capacity(trace.samples.len());
        let mut rows = 0;
        let mut last = 0;
        let mut time = trace.samples[0].taken_at;
        for s in &trace.samples {
            rows += super::recorder::rows(s);
            if rows > MAX_ROWS || s.generation <= last || s.taken_at < time {
                return Err("Invalid trace sequence".into());
            }
            last = s.generation;
            time = s.taken_at;
            frames.push(index.append(s)?);
        }
        Ok(Self {
            trace,
            index,
            frames,
        })
    }
}
