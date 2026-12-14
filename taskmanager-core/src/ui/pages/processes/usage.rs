//! Keep animated fills attached to a process or owner while the table reorders.
//! Text always reports the latest measurement. Missing readings clear the fill.
use super::{devices, Entry, ProcessRow, Snapshot};
use crate::TelemetryState;
use crate::{settings::Motion, ui::instruments::transition::Transition};
use std::collections::HashMap;

/// Only interpolate visible cells. The preceding snapshot is indexed by
/// process key, so sorting, filtering and recycled PIDs cannot transfer a bar.
pub(super) fn process_fraction(
    p: &ProcessRow,
    current: &Snapshot,
    field: usize,
    data: &TelemetryState,
    motion: Motion,
) -> Option<f64> {
    let level = |row: &ProcessRow, snapshot: &Snapshot| {
        let pct = match field {
            4 => row.cpu_pct,
            5 => devices::ratio(row.memory, snapshot.memory.total),
            _ => return None,
        };
        pct.into_value()
            .filter(|n| n.is_finite())
            .map(|n| (f64::from(n) / 100.).clamp(0., 1.))
    };
    let target = level(p, current)?;
    let (Some(at), Some(previous)) = (data.sampled_at, data.previous.as_ref()) else {
        return Some(target);
    };
    let from = previous
        .processes
        .value()
        .and_then(|t| t.get(&p.key))
        .filter(|old| !old.is_exited())
        .and_then(|old| level(old, previous));
    Some(from.map_or(target, |v| Transition::at(v, target, motion, at).tick()))
}

struct Bar {
    target: f64,
    slide: Transition,
}

#[derive(Default)]
pub(super) struct Usage(HashMap<String, [Option<Bar>; 2]>);

impl Usage {
    pub fn update(&mut self, rows: &[Entry], scale: f32, total: Option<u64>, motion: Motion) {
        let mut previous = std::mem::take(&mut self.0);
        for row in rows {
            let Entry::Group(owner, sum) = row else {
                continue;
            };
            let mut bars = previous.remove(owner).unwrap_or_default();
            let cpu = sum.cpu.map(|v| v / 100. / f64::from(scale));
            let memory = sum
                .memory
                .zip(total.filter(|&v| v > 0))
                .map(|(used, total)| used as f64 / total as f64);
            for (bar, value) in bars.iter_mut().zip([cpu, memory]) {
                let Some(value) = value else {
                    *bar = None;
                    continue;
                };
                let target = value.clamp(0., 1.);
                if motion != Motion::Off && bar.as_ref().is_some_and(|b| b.target == target) {
                    continue;
                }
                let from = bar.as_mut().map_or(target, |b| b.slide.tick());
                *bar = Some(Bar {
                    target,
                    slide: Transition::new(from, target, motion),
                });
            }
            self.0.insert(owner.clone(), bars);
        }
    }
    pub fn fraction(&mut self, owner: &str, index: usize) -> Option<f64> {
        Some(self.0.get_mut(owner)?[index].as_mut()?.slide.tick())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::pages::processes::order::Totals;
    use agg_gui::clock;
    use std::time::Duration;
    #[test]
    fn process_cells_follow_keys_across_reordering_and_skip_gaps() {
        use crate::{ProcessKey, ProcessTable, Reading};
        let _time = clock::scoped_virtual(None);
        let mut data = TelemetryState::new(Default::default(), 10);
        let mut p = ProcessRow::new(ProcessKey::new(10, 1), "app");
        p.cpu_pct = Reading::Value(20.);
        p.memory = Reading::Value(32);
        let mut first = Snapshot::new(clock::now());
        first.generation = 1;
        first.memory.total = Reading::Value(128);
        let other = ProcessRow::new(ProcessKey::new(11, 1), "other");
        first.processes = Reading::Value(ProcessTable::new(vec![other.clone(), p.clone()]));
        data.ingest(first.into());
        p.cpu_pct = Reading::Value(80.);
        p.memory = Reading::Value(192);
        let mut second = Snapshot::new(clock::now());
        second.generation = 2;
        second.memory.total = Reading::Value(256);
        second.processes = Reading::Value(ProcessTable::new(vec![p.clone(), other]));
        data.ingest(second.clone().into());
        let fraction =
            |row: &ProcessRow, field| process_fraction(row, &second, field, &data, Motion::Fps60);
        assert!((fraction(&p, 4).unwrap() - 0.2).abs() < 1e-6);
        assert_eq!(fraction(&p, 5), Some(0.25));
        clock::advance(Duration::from_millis(90));
        assert!((0.2..0.8).contains(&fraction(&p, 4).unwrap()));
        assert_eq!(
            process_fraction(&p, &second, 5, &data, Motion::Off),
            Some(0.75)
        );
        p.key = ProcessKey::new(10, 2);
        assert_eq!(fraction(&p, 4), Some(0.8));
        p.cpu_pct = Reading::Unavailable;
        assert_eq!(fraction(&p, 4), None);
    }

    #[test]
    fn owner_fills_follow_identity_and_never_bridge_gaps() {
        let _clock = clock::scoped_virtual(None);
        let mut usage = Usage::default();
        let row = |name: &str, cpu| {
            Entry::Group(
                name.into(),
                Totals {
                    cpu,
                    memory: Some(20),
                    ..Default::default()
                },
            )
        };
        usage.update(
            &[row("a", Some(10.)), row("b", Some(50.))],
            1.,
            Some(100),
            Motion::Fps60,
        );
        usage.update(
            &[row("b", Some(60.)), row("a", Some(90.))],
            1.,
            Some(100),
            Motion::Fps60,
        );
        assert!((usage.fraction("a", 0).expect("measured") - 0.1).abs() < 1e-6);
        clock::advance(Duration::from_millis(110));
        assert!(usage.fraction("a", 0).is_some_and(|v| v > 0.1 && v < 0.9));
        usage.update(&[row("a", None)], 1., None, Motion::Fps60);
        assert_eq!(usage.fraction("a", 0), None);
        assert_eq!(usage.fraction("a", 1), None);
        assert_eq!(usage.fraction("b", 0), None);
        usage.update(&[row("a", Some(40.))], 2., Some(100), Motion::Fps60);
        assert_eq!(usage.fraction("a", 0), Some(0.2));
        usage.update(&[row("a", Some(120.))], 2., Some(200), Motion::Off);
        assert_eq!(usage.fraction("a", 0), Some(0.6));
        assert_eq!(usage.fraction("a", 1), Some(0.1));
    }
}
