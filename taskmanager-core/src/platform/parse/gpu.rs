//! Windows GPU performance counters. Names identify a logical adapter by
//! LUID, a physical device within it, an engine, and (for load) a process.
//! Aggregate processes on the *same* engine before taking the busiest one.
use crate::{telemetry::EngineClass, ProcessKey, Reading};
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Node {
    adapter: u64,
    physical: u32,
    index: u32,
}

fn adapter(name: &str) -> Option<(u64, u32)> {
    let (luid, physical) = name.strip_prefix("luid_")?.split_once("_phys_")?;
    let (hi, lo) = luid.split_once('_')?;
    let hex = |v: &str| u32::from_str_radix(v.strip_prefix("0x")?, 16).ok();
    Some((
        (u64::from(hex(hi)?) << 32) | u64::from(hex(lo)?),
        physical.parse().ok()?,
    ))
}

fn engine(name: &str) -> Option<(u32, Node, EngineClass)> {
    let (pid, rest) = name.strip_prefix("pid_")?.split_once('_')?;
    let (key, rest) = rest.split_once("_eng_")?;
    let (index, kind) = rest.split_once("_engtype_")?;
    let (adapter, physical) = adapter(key)?;
    let kind = match kind.to_ascii_lowercase().as_str() {
        "3d" => EngineClass::Graphics,
        "copy" => EngineClass::Copy,
        "videodecode" => EngineClass::Decode,
        "videoencode" => EngineClass::Encode,
        "videoprocessing" => EngineClass::Video,
        s if s.starts_with("compute") => EngineClass::Compute,
        "" => return None,
        _ => EngineClass::Other,
    };
    Some((
        pid.parse().ok()?,
        Node {
            adapter,
            physical,
            index: index.parse().ok()?,
        },
        kind,
    ))
}

#[derive(Default)]
pub struct Utilization {
    pub adapters: HashMap<u64, BTreeMap<EngineClass, f32>>,
    pub processes: HashMap<u32, f32>,
}

pub fn utilization(rows: impl IntoIterator<Item = (String, f64)>) -> Utilization {
    let mut nodes = HashMap::new();
    let mut seen = HashSet::new();
    let mut usage = Utilization::default();
    for (name, pct) in rows {
        let Some((pid, node, kind)) = engine(&name) else {
            continue;
        };
        if !(0.0..=100.).contains(&pct) || !seen.insert((pid, node)) {
            continue;
        }
        let (_, sum) = nodes.entry(node).or_insert((kind, 0.0));
        *sum += pct;
        let busy = usage.processes.entry(pid).or_default();
        *busy = busy.max(pct as f32);
    }
    for (node, (kind, pct)) in nodes {
        let value = usage
            .adapters
            .entry(node.adapter)
            .or_default()
            .entry(kind)
            .or_default();
        *value = value.max(pct.min(100.) as f32);
    }
    usage
}

/// Memory counters already cover all processes. Sum each physical device once.
pub fn memory(rows: impl IntoIterator<Item = (String, f64)>) -> HashMap<u64, u64> {
    let mut totals = HashMap::<u64, u64>::new();
    let mut seen = HashSet::new();
    for (name, bytes) in rows {
        let Some(key) = adapter(&name) else { continue };
        if !(0.0..=9_007_199_254_740_992.).contains(&bytes)
            || bytes.fract() != 0.
            || !seen.insert(key)
        {
            continue;
        }
        let total = totals.entry(key.0).or_default();
        *total = total.saturating_add(bytes as u64);
    }
    totals
}

/// A percentage spans two polls. Only attribute it to a process we also
/// measured at the previous boundary of the interval.
pub fn process_load(
    previous: &HashSet<ProcessKey>,
    key: ProcessKey,
    loads: &HashMap<u32, f32>,
) -> Reading<f32> {
    if !previous.contains(&key) {
        return Reading::Unavailable;
    }
    loads.get(&key.pid.0).copied().into()
}

#[cfg(test)]
mod tests {
    use super::*;
    const A: &str = "luid_0x00000000_0x0000002A_phys_0";
    #[test]
    fn distinct_adapters_nodes_and_busiest_process() {
        let u = utilization([
            (format!("pid_14_{A}_eng_0_engtype_3D"), 15.),
            (format!("pid_18_{A}_eng_0_engtype_3D"), 25.),
            (format!("pid_14_{A}_eng_1_engtype_3D"), 29.),
            (format!("pid_14_{A}_eng_2_engtype_Copy"), 0.),
            (
                "pid_18_luid_0x00000000_0x0000002a_phys_1_eng_0_engtype_3D".into(),
                12.,
            ),
            (
                "pid_19_luid_0xffffffff_0x0000002a_phys_0_eng_0_engtype_Compute_0".into(),
                91.,
            ),
        ]);
        assert_eq!(u.adapters[&42][&EngineClass::Graphics], 40.);
        assert_eq!(u.adapters[&42][&EngineClass::Copy], 0.);
        assert_eq!(
            u.adapters[&0xffff_ffff_0000_002a][&EngineClass::Compute],
            91.
        );
        assert_eq!(u.processes[&14], 29.);
        let key = ProcessKey::new(14, 1);
        let prev = HashSet::from([key]);
        assert_eq!(process_load(&prev, key, &u.processes), Reading::Value(29.));
        assert_eq!(
            process_load(&prev, ProcessKey::new(14, 2), &u.processes),
            Reading::Unavailable
        );
    }
    #[test]
    fn malformed_missing_and_duplicate_instances_do_not_inflate_load() {
        let row = format!("pid_1_{A}_eng_0_engtype_VideoDecode");
        let u = utilization([
            (row.clone(), 53.),
            (row, 53.),
            ("bad".into(), 78.),
            (format!("pid_2_{A}_eng_1_engtype_Copy"), f64::NAN),
        ]);
        assert_eq!(
            u.adapters[&42],
            BTreeMap::from([(EngineClass::Decode, 53.)])
        );
        assert_eq!(
            memory([
                (A.into(), 5.),
                (A.into(), 5.),
                (A.replace("phys_0", "phys_1"), 7.),
                ("garbage".into(), 0.)
            ]),
            HashMap::from([(42, 12)])
        );
        assert!(memory([(A.into(), -1.)]).is_empty());
        assert!(utilization([]).adapters.is_empty());
    }
}
