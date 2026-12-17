//! `TelemetryState`: the consuming (UI) side of telemetry (PLAN §4.2).
//!
//! Receives `Arc<Snapshot>`s from a [`SampleProducer`](super::SampleProducer) (directly
//! in the single-threaded [`Sampler`](super::Sampler), or drained from a channel
//! natively) and keeps what the pages read: the latest snapshot, the
//! [`HistoryStore`], the shared [`MachineInfo`] and the provider health that came with
//! the latest snapshot.

use std::{collections::VecDeque, sync::Arc, time::Duration};
use web_time::Instant;

use super::history::DEFAULT_HISTORY_CAPACITY;
use super::machine::MachineInfo;
use super::series::HistoryStore;
use super::snapshot::Snapshot;
use crate::platform::ProviderHealth;

/// One clock shared by all graph views of a snapshot. Retained widgets
/// keep the matching timestamps until their next sample-driven rebuild.
#[derive(Clone, Debug, Default)]
pub(crate) struct Timeline {
    stamps: Arc<VecDeque<Instant>>,
    origin: Option<Instant>,
}

impl Timeline {
    fn push(&mut self, stamp: Instant, capacity: usize) {
        let stamps = Arc::make_mut(&mut self.stamps);
        if stamps.len() == capacity {
            stamps.pop_front();
        }
        stamps.push_back(stamp);
    }

    pub(crate) fn replaying(&self) -> bool {
        self.origin.is_some()
    }

    /// Ages count from the newest reading, even for a partially filled
    /// compressed bucket. Replay offsets count from the start of the file.
    pub(crate) fn time(&self, age: u64) -> Option<Duration> {
        let index = self
            .stamps
            .len()
            .checked_sub(1)?
            .checked_sub(usize::try_from(age).ok()?)?;
        let stamp = self.stamps[index];
        if let Some(origin) = self.origin {
            stamp.checked_duration_since(origin)
        } else {
            self.stamps.back()?.checked_duration_since(stamp)
        }
    }
}

/// Presentation time is separate from the original capture timestamps.
/// Replay also supplies the deadline of the next reading at the selected rate.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SampleTime {
    pub start: Instant,
    pub next: Option<Instant>,
    /// Spacing of consecutive deliveries on the UI clock. Capture timestamps
    /// stay independent so inspection and recording use the true sample times.
    pub delivery_gap: Option<Duration>,
}

impl From<Instant> for SampleTime {
    fn from(start: Instant) -> Self {
        Self {
            start,
            next: None,
            delivery_gap: None,
        }
    }
}

/// What the UI knows about the machine right now, and its history.
#[derive(Clone, Debug)]
pub struct TelemetryState {
    pub(crate) sampled_at: Option<SampleTime>,
    pub(crate) timeline: Timeline,
    history: HistoryStore,
    latest: Option<Arc<Snapshot>>,
    /// One live predecessor to animate process values by PID and start time.
    pub(crate) previous: Option<Arc<Snapshot>>,
    machine: Arc<MachineInfo>,
    health: ProviderHealth,
}

impl TelemetryState {
    pub(crate) fn recorded(
        machine: Arc<MachineInfo>,
        samples: &[Arc<Snapshot>],
        index: usize,
        capacity: usize,
        columns: &super::series::Columns,
    ) -> Self {
        let sample = &samples[index];
        let end = index + 1;
        let timeline = Timeline {
            origin: Some(samples[0].taken_at),
            stamps: Arc::new(
                samples[end.saturating_sub(capacity)..end]
                    .iter()
                    .map(|s| s.taken_at)
                    .collect(),
            ),
        };
        Self {
            machine,
            timeline,
            sampled_at: None,
            history: HistoryStore::window(columns, end, capacity, sample),
            health: sample.health.clone(),
            previous: None,
            latest: Some(sample.clone()),
        }
    }

    /// Empty state for `machine`, keeping `history_capacity` samples per series.
    pub fn new(machine: Arc<MachineInfo>, history_capacity: usize) -> Self {
        Self {
            sampled_at: None,
            history: HistoryStore::new(history_capacity),
            timeline: Timeline::default(),
            previous: None,
            latest: None,
            machine,
            health: ProviderHealth::Healthy,
        }
    }

    /// Empty state for `machine` with the default history capacity.
    pub fn with_default_capacity(machine: Arc<MachineInfo>) -> Self {
        Self::new(machine, DEFAULT_HISTORY_CAPACITY)
    }

    /// Take a new snapshot: record its history and make it the latest. A snapshot whose
    /// generation is not newer than the latest (a duplicate or a stale delivery) is
    /// ignored; returns whether it was taken.
    pub fn ingest(&mut self, snapshot: Arc<Snapshot>) -> bool {
        if snapshot.generation <= self.generation() {
            return false;
        }
        self.history.record(&snapshot);
        self.timeline
            .push(snapshot.taken_at, self.history.capacity());
        let start = agg_gui::clock::now();
        self.sampled_at = Some(SampleTime {
            start,
            next: None,
            delivery_gap: self
                .sampled_at
                .filter(|last| last.next.is_none())
                .and_then(|last| start.checked_duration_since(last.start)),
        });
        self.health = snapshot.health.clone();
        self.previous = self.latest.replace(snapshot);
        true
    }

    /// The latest snapshot, if any.
    pub fn latest(&self) -> Option<&Arc<Snapshot>> {
        self.latest.as_ref()
    }

    /// The latest snapshot's generation (0 before the first).
    pub fn generation(&self) -> u64 {
        self.latest.as_ref().map_or(0, |s| s.generation)
    }

    /// The static machine facts.
    pub fn machine(&self) -> &Arc<MachineInfo> {
        &self.machine
    }

    /// Replace the machine facts (after a refresh on the producer side).
    pub fn set_machine(&mut self, machine: Arc<MachineInfo>) {
        self.machine = machine;
    }

    /// Per-series history.
    pub fn history(&self) -> &HistoryStore {
        &self.history
    }

    /// The provider health that came with the latest snapshot (healthy before any).
    pub fn health(&self) -> &ProviderHealth {
        &self.health
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reading::Reading;
    use crate::telemetry::series::SeriesId;
    use web_time::Instant;

    fn snap(generation: u64, cpu: f32) -> Arc<Snapshot> {
        let mut s = Snapshot::new(Instant::now());
        s.generation = generation;
        s.cpu.total_pct = Reading::Value(cpu);
        s.health = ProviderHealth::Degraded(format!("g{generation}"));
        Arc::new(s)
    }

    #[test]
    fn ingest_records_history_and_keeps_the_arc() {
        let mut state = TelemetryState::new(Arc::new(MachineInfo::default()), 8);
        assert_eq!(state.generation(), 0);
        assert!(state.latest().is_none());
        assert_eq!(state.health(), &ProviderHealth::Healthy);

        let first = snap(1, 10.0);
        assert!(state.ingest(Arc::clone(&first)));
        assert!(state.latest().is_some_and(|l| Arc::ptr_eq(l, &first)));
        assert!(state.ingest(snap(2, 20.0)));
        assert_eq!(state.generation(), 2);
        assert_eq!(state.health(), &ProviderHealth::Degraded("g2".into()));
        let cpu: Vec<_> = state
            .history()
            .get(&SeriesId::CpuTotal)
            .map(|h| h.iter().collect())
            .unwrap_or_default();
        assert_eq!(cpu, vec![Reading::Value(10.0), Reading::Value(20.0)]);
    }

    #[test]
    fn stale_and_duplicate_snapshots_are_ignored() {
        let mut state = TelemetryState::with_default_capacity(Arc::new(MachineInfo::default()));
        assert!(state.ingest(snap(5, 1.0)));
        assert!(!state.ingest(snap(5, 2.0)));
        assert!(!state.ingest(snap(3, 3.0)));
        assert_eq!(state.history().samples_recorded(), 1);
        assert_eq!(state.generation(), 5);
    }

    #[test]
    fn machine_info_is_replaced_by_arc() {
        let mut state = TelemetryState::new(Arc::new(MachineInfo::default()), 4);
        let mut info = MachineInfo::default();
        info.cpu.logical_cores = 12;
        let info = Arc::new(info);
        state.set_machine(Arc::clone(&info));
        assert!(Arc::ptr_eq(state.machine(), &info));
    }
}
