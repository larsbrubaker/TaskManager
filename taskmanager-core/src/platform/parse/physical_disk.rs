//! Windows PhysicalDisk instance names and PDH measurements.
//! Instances include a device number followed by zero or more drive letters.
//! Join by full instance name, never by array position or a prefix.
use crate::{telemetry::DiskSample, Reading};
use std::collections::BTreeMap;

pub fn number(instance: &str) -> Option<u32> {
    let token = instance.split_ascii_whitespace().next()?;
    token
        .bytes()
        .all(|b| b.is_ascii_digit())
        .then(|| token.parse().ok())?
}

pub fn has_mount(instance: &str, drive: &str) -> bool {
    let drive = drive.trim_end_matches('\\');
    !drive.is_empty()
        && instance
            .split_ascii_whitespace()
            .skip(1)
            .any(|s| s.eq_ignore_ascii_case(drive))
}

#[derive(Default)]
pub struct Counters {
    /// Raw bytes read/written followed by completed reads/writes, in PDH path order.
    pub totals: [BTreeMap<String, u64>; 4],
    pub in_flight: BTreeMap<String, u64>,
    pub rates: [BTreeMap<String, f64>; 9],
}

impl Counters {
    pub fn instances(&self) -> BTreeMap<u32, String> {
        self.totals[0]
            .keys()
            .filter_map(|name| {
                self.totals[1]
                    .contains_key(name)
                    .then_some((number(name)?, name.clone()))
            })
            .collect()
    }
    pub fn sample(&self, id: String, name: &str) -> DiskSample {
        let rate = |index: usize| {
            self.rates[index]
                .get(name)
                .copied()
                .filter(|v| v.is_finite() && *v >= 0.)
        };
        let ops = [rate(2), rate(3)];
        let latency = |index, active| {
            rate(index)
                .filter(|_| active)
                .map(|seconds| (seconds * 1000.) as f32)
                .filter(|v| v.is_finite())
                .into()
        };
        DiskSample {
            id,
            total_read: self.totals[0].get(name).copied().into(),
            total_written: self.totals[1].get(name).copied().into(),
            read_bps: rate(0).into(),
            write_bps: rate(1).into(),
            avg_queue: rate(8).map(|v| v as f32).filter(|v| v.is_finite()),
            in_flight: self.in_flight.get(name).copied(),
            operations: Some([2, 3].map(|i| self.totals[i].get(name).copied().into())),
            iops: Some(ops.map(Reading::from)),
            active_pct: rate(4)
                .filter(|v| *v <= 100.)
                .map(|v| (100. - v) as f32)
                .into(),
            response_ms: latency(5, ops.iter().flatten().any(|v| *v > 0.)),
            latency_ms: Some([0, 1].map(|i| latency(6 + i, ops[i].is_some_and(|v| v > 0.)))),
            ..Default::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn queue_average_is_fractional_and_instance_specific() {
        let mut data = Counters::default();
        let key = "0 C:";
        let read = |data: &Counters| data.sample("id".into(), key).avg_queue.map(f64::from);
        data.rates.last_mut().unwrap().insert("1 D:".into(), 99.);
        assert_eq!(read(&data), None);
        for n in [1.25, 0., -1., f64::NAN, f64::INFINITY, f64::MAX] {
            data.rates.last_mut().unwrap().insert(key.into(), n);
            assert_eq!(
                read(&data),
                (0.0..=f64::from(f32::MAX)).contains(&n).then_some(n)
            );
        }
    }
    #[test]
    fn multiple_mounts_one_device_and_numeric_order() {
        let mut counters = Counters::default();
        for name in ["_Total", "2 C: E:", "10", "1#1", "2x"] {
            for map in &mut counters.totals {
                map.insert(name.into(), 50);
            }
        }
        counters.totals[0].insert("3 D:".into(), 10);
        assert_eq!(
            counters.instances(),
            BTreeMap::from([(2, "2 C: E:".into()), (10, "10".into())])
        );
        assert!(has_mount("2 C: E:", "e:\\"));
        assert!(!has_mount("2 C: E:", "D:"));
        assert!(!has_mount("2 C: E:", "C:\\Folder"));
    }

    #[test]
    fn physical_counters_join_by_name_keep_precision_and_skip_idle_latency() {
        let key = "0 C:";
        let mut data = Counters::default();
        data.in_flight.insert("1 D:".into(), 12);
        assert_eq!(data.sample("id".into(), key).in_flight, None);
        data.in_flight.insert(key.into(), 7);
        assert_eq!(data.sample("id".into(), key).in_flight, Some(7));
        data.in_flight.insert(key.into(), 0);
        data.totals[0].insert(key.into(), (1 << 54) + 1);
        data.totals[2].insert("1 D:".into(), 42);
        data.totals[3].insert(key.into(), 12345);
        for (map, v) in data
            .rates
            .iter_mut()
            .zip([16., 512., 0., 2., 75., 0.0015, 0.005, 0.0015])
        {
            map.insert("1 D:".into(), 99.);
            map.insert(key.into(), v);
        }
        let d = data.sample("id".into(), key);
        assert_eq!(d.in_flight, Some(0));
        assert_eq!(d.total_read, Reading::Value((1 << 54) + 1));
        assert!(d.total_written.is_unavailable());
        assert_eq!(d.write_bps, Reading::Value(512.));
        assert_eq!(d.active_pct, Reading::Value(25.));
        assert_eq!(d.response_ms, Reading::Value(1.5));
        assert_eq!(
            d.latency_ms,
            Some([Reading::Unavailable, Reading::Value(1.5)])
        );
        assert_eq!(
            d.operations,
            Some([Reading::Unavailable, Reading::Value(12345)])
        );
        assert_eq!(d.iops, Some([Reading::Value(0.), Reading::Value(2.)]));
        data.rates[3].insert(key.into(), 0.);
        data.rates[0].insert(key.into(), f64::NAN);
        data.rates[1].insert(key.into(), -1.);
        data.rates[4].insert(key.into(), 100.);
        let idle = data.sample("id".into(), key);
        assert!(idle.response_ms.is_unavailable());
        assert!(idle.read_bps.is_unavailable() && idle.write_bps.is_unavailable());
        assert_eq!(idle.active_pct, Reading::Value(0.));
        let gone = data.sample("id".into(), "0 F:");
        assert!(gone.active_pct.is_unavailable() && gone.total_read.is_unavailable());
    }
}
