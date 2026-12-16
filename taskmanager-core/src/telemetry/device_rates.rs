//! Per-direction rates for cumulative disk and network diagnostics. Live
//! sampling and recorder indexing use identical capture-time deltas.
use super::{SeriesId, Snapshot};
use crate::Reading;
use std::collections::BTreeMap;
use web_time::Instant;

type Counters<const N: usize> = [[Reading<u64>; 2]; N];
type DeviceMap<const N: usize> = BTreeMap<String, Counters<N>>;
type SeriesPair = [fn(String) -> SeriesId; 2];

#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct DeviceRates {
    at: Option<Instant>,
    disks: DeviceMap<2>,
    networks: DeviceMap<3>,
}

impl DeviceRates {
    pub(crate) fn append(&mut self, s: &Snapshot, points: &mut Vec<(SeriesId, Reading<f32>)>) {
        use SeriesId::*;
        let seconds = self
            .at
            .replace(s.taken_at)
            .and_then(|at| s.taken_at.checked_duration_since(at))
            .filter(|dt| !dt.is_zero())
            .map(|dt| dt.as_secs_f64());
        // Only retain counters present on this tick. An absent device must
        // establish a new baseline when it returns, even under the same ID.
        fn record<'a, const N: usize>(
            map: &mut DeviceMap<N>,
            samples: impl Iterator<Item = (&'a String, Counters<N>)>,
            keys: [SeriesPair; N],
            seconds: Option<f64>,
            points: &mut Vec<(SeriesId, Reading<f32>)>,
        ) {
            let previous = std::mem::take(map);
            for (id, current) in samples {
                if map.contains_key(id) {
                    continue;
                }
                map.insert(id.clone(), current);
                let (Some(old), Some(dt)) = (previous.get(id), seconds) else {
                    continue;
                };
                for ((now, prior), pair) in current.into_iter().zip(old).zip(keys) {
                    let rates = [0, 1].map(|i| {
                        now[i].and_then(|n| {
                            prior[i].and_then(|p| {
                                n.checked_sub(p)
                                    .map(|delta| (delta as f64 / dt) as f32)
                                    .into()
                            })
                        })
                    });
                    // Allocate no recorder columns for unsupported metrics.
                    // Keep both directions aligned even when one has gaps.
                    if rates.iter().any(Reading::is_value) {
                        points.extend(pair.map(|key| key(id.clone())).into_iter().zip(rates));
                    }
                }
            }
        }
        record(
            &mut self.networks,
            s.networks.iter().filter_map(|n| {
                let p = n.packets?;
                Some((&n.id, [p.errors, p.drops, p.multicast.unwrap_or_default()]))
            }),
            [
                [NetRxErrors, NetTxErrors],
                [NetRxDrops, NetTxDrops],
                [NetRxMulticast, NetTxMulticast],
            ],
            seconds,
            points,
        );
        record(
            &mut self.disks,
            s.disks
                .iter()
                .filter(|d| d.errors.is_some() || d.retries.is_some())
                .map(|d| {
                    (
                        &d.id,
                        [d.errors.unwrap_or_default(), d.retries.unwrap_or_default()],
                    )
                }),
            [
                [DiskReadErrors, DiskWriteErrors],
                [DiskReadRetries, DiskWriteRetries],
            ],
            seconds,
            points,
        );
    }
}
