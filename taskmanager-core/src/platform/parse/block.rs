//! Linux whole-device accounting. The first eleven sysfs fields are shared
//! with /proc/diskstats after the latter's three identity fields.
//! https://docs.kernel.org/block/stat.html
use crate::{telemetry::DiskSample, Reading};
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BlockStats {
    bytes: [u64; 2],
    completed: [u64; 2],
    wait_ms: [u64; 2],
    in_flight: u64,
    busy_ms: u64,
    weighted_ms: u64,
}

/// Both sysfs size and the kernel's sector counters use 512-byte units
/// independently of the physical and logical block sizes.
pub fn capacity(size: &str) -> Option<u64> {
    size.trim()
        .parse::<u64>()
        .ok()?
        .checked_mul(512)
        .filter(|n| *n > 0)
}

impl BlockStats {
    pub fn parse(line: &str) -> Option<Self> {
        let mut fields = line.split_ascii_whitespace();
        let mut values = [0u64; 11];
        for value in &mut values {
            *value = fields.next()?.parse().ok()?;
        }
        Some(Self {
            bytes: [values[2].checked_mul(512)?, values[6].checked_mul(512)?],
            completed: [values[0], values[4]],
            wait_ms: [values[3], values[7]],
            in_flight: values[8],
            busy_ms: values[9],
            weighted_ms: values[10],
        })
    }

    fn latency(self, old: Self, i: usize) -> Option<f32> {
        let count = self.completed[i].checked_sub(old.completed[i])?;
        let wait = self.wait_ms[i].checked_sub(old.wait_ms[i])?;
        (count > 0).then_some((wait as f64 / count as f64) as f32)
    }

    fn response(self, old: Self) -> Option<f32> {
        let mut count = 0u64;
        let mut wait = 0u64;
        for i in 0..2 {
            count = count.checked_add(self.completed[i].checked_sub(old.completed[i])?)?;
            wait = wait.checked_add(self.wait_ms[i].checked_sub(old.wait_ms[i])?)?;
        }
        // Idle intervals have no mean. A timed interval with completions
        // can legitimately have a zero delta at millisecond precision.
        (count > 0).then_some((wait as f64 / count as f64) as f32)
    }

    pub fn sample(
        self,
        id: String,
        previous: Option<Self>,
        elapsed: Option<Duration>,
    ) -> DiskSample {
        let mut disk = DiskSample {
            id,
            total_read: Reading::Value(self.bytes[0]),
            total_written: Reading::Value(self.bytes[1]),
            in_flight: Some(self.in_flight),
            operations: Some(self.completed.map(Reading::Value)),
            iops: Some([Reading::Unavailable; 2]),
            ..Default::default()
        };
        let Some((old, dt)) = previous.zip(elapsed.filter(|d| !d.is_zero())) else {
            return disk;
        };
        let seconds = dt.as_secs_f64();
        let rate = |now: u64, before| {
            Reading::from(now.checked_sub(before).map(|delta| delta as f64 / seconds))
        };
        // Field 11 accumulates one millisecond per outstanding request per ms.
        // Overlap can legitimately produce an average above one.
        disk.avg_queue = self
            .weighted_ms
            .checked_sub(old.weighted_ms)
            .map(|ms| (ms as f64 / (1000. * seconds)) as f32);
        disk.read_bps = rate(self.bytes[0], old.bytes[0]);
        disk.write_bps = rate(self.bytes[1], old.bytes[1]);
        disk.iops = Some(std::array::from_fn(|i| {
            rate(self.completed[i], old.completed[i])
        }));
        disk.latency_ms = Some([0, 1].map(|i| self.latency(old, i).into()));
        disk.response_ms = self.response(old).into();
        // Use time with outstanding I/O, never summed request time. Kernel
        // accounting and sampler timestamps can straddle a clock tick.
        disk.active_pct = self
            .busy_ms
            .checked_sub(old.busy_ms)
            .map(|ms| (ms as f64 / (10. * seconds)).min(100.) as f32)
            .into();
        disk
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const FIRST: &str = "10 0 100 22 5 0 200 10 7 90 350";
    #[test]
    fn average_queue_counts_overlapping_requests_even_when_idle_at_sample_time() {
        let old = BlockStats::parse(FIRST).unwrap();
        let sample = |weighted, elapsed| {
            let now =
                BlockStats::parse(&format!("15 0 210 70 6 0 300 45 0 160 {weighted}")).unwrap();
            let disk = now.sample(
                "sda".into(),
                Some(old),
                Some(Duration::from_millis(elapsed)),
            );
            assert_eq!(disk.in_flight, Some(0));
            disk.avg_queue
        };
        assert_eq!(sample(975, 500), Some(1.25));
        assert_eq!(sample(350, 500), Some(0.));
        assert_eq!(sample(349, 500), None);
        assert_eq!(sample(975, 0), None);
    }
    #[test]
    fn directional_latency_preserves_zero_and_skips_idle_or_reset_directions() {
        let old = BlockStats::parse(FIRST).unwrap();
        for (line, expected) in [
            (
                "12 0 100 25 6 0 200 13 0 90 350",
                [Reading::Value(1.5f32), Reading::Value(3.)],
            ),
            (
                "10 0 100 22 6 0 200 10 0 90 350",
                [Reading::Unavailable, Reading::Value(0.)],
            ),
            (
                "11 0 100 24 4 0 200 1 0 90 350",
                [Reading::Value(2.), Reading::Unavailable],
            ),
        ] {
            let disk = BlockStats::parse(line).unwrap().sample(
                "sda".into(),
                Some(old),
                Some(Duration::from_secs(1)),
            );
            assert_eq!(
                serde_json::to_value(disk).unwrap()["latency_ms"],
                serde_json::json!(expected)
            );
        }
    }

    #[test]
    fn one_interval_keeps_overlap_out_of_active_time() {
        let a = BlockStats::parse(FIRST).unwrap();
        let first = serde_json::to_value(a.sample("sda".into(), None, None)).unwrap();
        assert_eq!(first["in_flight"], 7);
        assert_eq!(
            first["operations"],
            serde_json::json!([Reading::Value(10u64), Reading::Value(5u64)])
        );
        let b =
            BlockStats::parse("  13  0 104 622 6 0 208 210 0 215 1700 4 0 12 80 2 4\n").unwrap();
        let d = b.sample("sda".into(), Some(a), Some(Duration::from_millis(500)));
        assert_eq!(serde_json::to_value(&d).unwrap()["in_flight"], 0);
        assert_eq!(d.total_read, Reading::Value(104 * 512));
        assert_eq!(d.read_bps, Reading::Value(4096.));
        assert_eq!(d.write_bps, Reading::Value(8192.));
        assert_eq!(d.active_pct, Reading::Value(25.));
        assert_eq!(d.response_ms, Reading::Value(200.));
        assert_eq!(d.operations, Some([Reading::Value(13), Reading::Value(6)]));
        assert_eq!(d.iops, Some([Reading::Value(6.), Reading::Value(2.)]));
    }
    #[test]
    fn invalid_first_idle_and_reset_are_distinct() {
        for malformed in [
            "",
            "0 0 0 0",
            "0 0 -1 0 0 0 0 0 0 0 0",
            "0 0 18446744073709551615 0 0 0 0 0 0 0 0",
        ] {
            assert!(BlockStats::parse(malformed).is_none());
        }
        assert_eq!(capacity(" 2048\n"), Some(1 << 20));
        assert_eq!(capacity("0"), None);
        let a = BlockStats::parse(FIRST).unwrap();
        let second = Some(Duration::from_secs(1));
        for (old, gap) in [
            (None, second),
            (Some(a), None),
            (Some(a), Some(Duration::ZERO)),
        ] {
            let d = a.sample("a".into(), old, gap);
            assert!(d.read_bps.is_unavailable() && d.active_pct.is_unavailable());
            assert_eq!(d.total_written, Reading::Value(200 * 512));
        }
        let idle = a.sample("a".into(), Some(a), second);
        assert_eq!(idle.active_pct, Reading::Value(0.));
        assert!(idle.response_ms.is_unavailable());
        let reset =
            BlockStats::parse("0 0 1 0 0 0 0 0 0 0 0")
                .unwrap()
                .sample("a".into(), Some(a), second);
        assert!(reset.active_pct.is_unavailable() && reset.response_ms.is_unavailable());
        assert!(reset.iops.unwrap().iter().all(Reading::is_unavailable));
        let fast = BlockStats::parse("11 0 104 22 5 0 200 10 0 1091 1350")
            .unwrap()
            .sample("a".into(), Some(a), second);
        assert_eq!(fast.active_pct, Reading::Value(100.));
        assert_eq!(fast.response_ms, Reading::Value(0.));
    }
}
