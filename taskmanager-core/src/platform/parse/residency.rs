//! Apple CPU and media counters count time spent at each operating point.
//! Use one complete interval from one block. A reset, a missing state or
//! an unknown time bucket invalidates the interval.
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default)]
pub struct Residency(BTreeMap<String, u64>);

impl Residency {
    pub fn parse(states: impl IntoIterator<Item = (String, i64)>) -> Option<Self> {
        Self::parse_states(states, "IDLE")
    }

    /// SOC Floor records time by requested voltage level. The fraction above
    /// minimum can remain high after a hardware encode finishes.
    pub fn floor(states: impl IntoIterator<Item = (String, i64)>) -> Option<Self> {
        Self::parse_states(states, "VMIN")
    }

    fn parse_states(
        states: impl IntoIterator<Item = (String, i64)>,
        baseline: &str,
    ) -> Option<Self> {
        let mut counters = BTreeMap::new();
        let digits = |v: &str| !v.is_empty() && v.bytes().all(|c| c.is_ascii_digit());
        for (name, ticks) in states {
            // E.g. V0P7. Never treat an unknown state as active.
            if baseline == "VMIN" {
                if !matches!(name.as_str(), "VMIN" | "VNOM" | "VMAX" | "VOVD" | "VOVD2") {
                    return None;
                }
            } else if name != "IDLE"
                && !name
                    .strip_prefix('V')
                    .and_then(|v| v.split_once('P'))
                    .is_some_and(|(v, p)| digits(v) && digits(p))
            {
                return None;
            }
            if counters.insert(name, ticks.try_into().ok()?).is_some() {
                return None;
            }
        }
        (counters.len() > 1 && counters.contains_key(baseline)).then_some(Self(counters))
    }

    pub fn active_pct(&self, old: &Self) -> Option<f32> {
        if self.0.len() != old.0.len() {
            return None;
        }
        let mut total = 0u64;
        let mut idle = 0;
        for (state, ticks) in &self.0 {
            let delta = ticks.checked_sub(*old.0.get(state)?)?;
            total = total.checked_add(delta)?;
            if state == "IDLE" || state == "VMIN" {
                idle = delta
            }
        }
        (total > 0).then(|| (100. * (total - idle) as f64 / total as f64) as f32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn parse(input: &[(&str, i64)]) -> Option<Residency> {
        Residency::parse(input.iter().map(|(s, n)| (s.to_string(), *n)))
    }
    #[test]
    fn residency_uses_deltas_across_all_active_states_in_any_order() {
        let sample = |idle, a, b| parse(&[("IDLE", idle), ("V1P6", a), ("V0P7", b)]).unwrap();
        let old = parse(&[("V0P7", 40), ("IDLE", 1500), ("V1P6", 20)]).unwrap();
        assert_eq!(sample(1575, 40, 45).active_pct(&old), Some(25.));
        assert_eq!(sample(1600, 20, 40).active_pct(&old), Some(0.));
        assert_eq!(sample(1500, 30, 40).active_pct(&old), Some(100.));
        assert_eq!(old.active_pct(&old), None);
        assert_eq!(sample(1600, 19, 42).active_pct(&old), None);
        assert_eq!(
            parse(&[("IDLE", 1600), ("V0P7", 45)])
                .unwrap()
                .active_pct(&old),
            None
        );
    }
    #[test]
    fn incomplete_and_unrecognized_buckets_are_rejected() {
        for name in ["V1P", "OFF", "VxP1", "IDLE", "V0P7"] {
            assert!(parse(&[("IDLE", 0), ("V0P7", 0), (name, 1)]).is_none());
        }
        assert!(parse(&[("IDLE", 0), ("V0P7", -1)]).is_none());
        assert!(parse(&[("V0P7", 0), ("V1P6", 1)]).is_none());
    }
}
