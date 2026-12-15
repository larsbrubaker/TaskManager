//! Derive interface events from adjacent raw samples for both live history
//! and the recorder index. Keep integer precision until after subtraction.
use super::{SeriesId, Snapshot};
use crate::Reading;
use std::collections::BTreeMap;
use web_time::Instant;

#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct NetworkRates {
    at: Option<Instant>,
    counters: BTreeMap<String, [[Reading<u64>; 2]; 2]>,
}

impl NetworkRates {
    pub(crate) fn append(&mut self, s: &Snapshot, points: &mut Vec<(SeriesId, Reading<f32>)>) {
        use SeriesId::*;
        let elapsed = self
            .at
            .replace(s.taken_at)
            .and_then(|at| s.taken_at.checked_duration_since(at))
            .filter(|dt| !dt.is_zero());
        let previous = std::mem::take(&mut self.counters);
        for net in &s.networks {
            let Some(p) = net.packets else { continue };
            let id = &net.id;
            let now = [p.errors, p.drops];
            if self.counters.contains_key(id) {
                continue;
            }
            self.counters.insert(id.clone(), now);
            let (Some(old), Some(dt)) = (previous.get(id), elapsed) else {
                continue;
            };
            let rate = |current: Reading<u64>, prior: Reading<u64>| {
                current.and_then(|n| {
                    prior.and_then(|p| {
                        n.checked_sub(p)
                            .map(|delta| (delta as f64 / dt.as_secs_f64()) as f32)
                            .into()
                    })
                })
            };
            for (i, pair) in now.into_iter().enumerate() {
                let rates = [rate(pair[0], old[i][0]), rate(pair[1], old[i][1])];
                // Absent metrics consume no recorder columns. After the first
                // measurement both histories advance together, including gaps.
                if rates.iter().any(|v| v.is_value()) {
                    let keys = if i == 0 {
                        [NetRxErrors(id.clone()), NetTxErrors(id.clone())]
                    } else {
                        [NetRxDrops(id.clone()), NetTxDrops(id.clone())]
                    };
                    points.extend(keys.into_iter().zip(rates));
                }
            }
        }
    }
}
