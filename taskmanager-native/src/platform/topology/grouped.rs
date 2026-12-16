//! Windows Processor Information instances have a numeric pair for each
//! logical CPU. Never confuse a node subtotal with the machine total.
use std::collections::BTreeMap;
use taskmanager_core::telemetry::{CoreSample, CpuSample};

type Instance = (u32, u32);
type Rows = Vec<(String, f64)>;

fn instance(name: &str) -> Option<Instance> {
    let (node, cpu) = name.split_once(',')?;
    Some((node.parse().ok()?, cpu.parse().ok()?))
}

#[derive(Default)]
struct Counter {
    value: Option<f32>,
    seen: bool,
}

impl Counter {
    fn insert(&mut self, value: f64) {
        self.value = (!self.seen && (0.0..=100.).contains(&value)).then_some(value as f32);
        self.seen = true;
    }
}

#[derive(Default)]
struct Pair {
    load: Counter,
    kernel: Counter,
}

impl Pair {
    fn reading(&self) -> CoreSample {
        let util = self.load.value;
        CoreSample {
            util_pct: util.into(),
            kernel_pct: util.zip(self.kernel.value).map(|(u, k)| k.min(u)).into(),
        }
    }
}

pub(in crate::platform) struct Layout {
    count: usize,
    nodes: Vec<u32>,
    ids: Vec<Instance>,
}

impl Layout {
    pub(in crate::platform) fn new(count: usize, nodes: Vec<u32>) -> Self {
        Self {
            count,
            nodes,
            ids: Vec::new(),
        }
    }

    #[cfg(windows)]
    pub(in crate::platform) fn matches(&self, cpu: &taskmanager_core::telemetry::CpuInfo) -> bool {
        self.count == cpu.logical_cores && self.nodes == cpu.numa_nodes
    }

    // Frequency is a gauge. A missing processor or duplicate must not
    // silently weight the displayed mean toward another node.
    pub(in crate::platform) fn frequency(&self, rows: Vec<(String, u64)>) -> Option<f32> {
        if self.ids.is_empty() {
            return None;
        }
        let mut clocks = BTreeMap::new();
        for (name, mhz) in rows {
            let Some(id) = instance(&name) else { continue };
            if mhz == 0 || clocks.insert(id, u32::try_from(mhz).ok()?).is_some() {
                return None;
            }
        }
        if !clocks.keys().eq(&self.ids) {
            return None;
        }
        let sum: u64 = clocks.values().map(|&n| u64::from(n)).sum();
        Some(sum as f32 / self.count as f32)
    }

    pub(in crate::platform) fn sample(&mut self, load: Rows, privileged: Rows) -> CpuSample {
        let mut cores = BTreeMap::<Instance, Pair>::new();
        let mut total = Pair::default();
        for (kernel, rows) in [(false, load), (true, privileged)] {
            for (name, value) in rows {
                let pair = if name.eq_ignore_ascii_case("_Total") {
                    &mut total
                } else {
                    let Some(id) = instance(&name) else { continue };
                    cores.entry(id).or_default()
                };
                let counter = if kernel {
                    &mut pair.kernel
                } else {
                    &mut pair.load
                };
                counter.insert(value);
            }
        }
        // Bind only a complete inventory. Later missing instances leave holes,
        // even when a new instance appears with the same overall count.
        if self.ids.is_empty()
            && cores.len() == self.count
            && (self.nodes.is_empty() || cores.keys().map(|k| k.0).eq(self.nodes.iter().copied()))
        {
            self.ids.extend(cores.keys().copied());
        }
        let mut per_cpu = vec![CoreSample::default(); self.count];
        for (slot, key) in per_cpu.iter_mut().zip(&self.ids) {
            if let Some(pair) = cores.get(key) {
                *slot = pair.reading();
            }
        }
        let all = total.reading();
        CpuSample {
            total_pct: all.util_pct,
            kernel_pct: all.kernel_pct,
            per_cpu,
            ..Default::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use taskmanager_core::Reading::{Unavailable as Gap, Value as V};

    #[test]
    fn groups_pair_by_instance_across_unequal_nodes_and_preserve_gaps() {
        let nodes = [vec![2; 64], vec![9; 16]].concat();
        let mut layout = Layout::new(nodes.len(), nodes);
        let mut rows = (0..80)
            .map(|i| {
                let id = if i < 64 {
                    format!("2,{i}")
                } else {
                    format!("9,{}", i - 64)
                };
                (id, i as f64)
            })
            .collect::<Vec<_>>();
        rows.push(("9,_Total".into(), 90.));
        rows.push(("_Total".into(), 39.5));
        let mut privileged = rows
            .iter()
            .rev()
            .map(|(k, v)| (k.clone(), v / 2.))
            .collect::<Vec<_>>();
        let s = layout.sample(rows.clone(), privileged.clone());
        assert_eq!(s.total_pct, V(39.5));
        assert_eq!(s.kernel_pct, V(19.75));
        for (i, core) in s.per_cpu.iter().enumerate() {
            assert_eq!(core.util_pct, V(i as f32));
            assert_eq!(core.kernel_pct, V(i as f32 / 2.));
        }
        rows.remove(12);
        rows.reverse();
        privileged.push(("9,0".into(), 88.));
        let s = layout.sample(rows, privileged);
        assert_eq!(s.per_cpu.len(), 80);
        assert_eq!(s.per_cpu[12].util_pct, Gap);
        assert_eq!(s.per_cpu[12].kernel_pct, Gap);
        assert_eq!(s.per_cpu[13].util_pct, V(13.));
        assert_eq!(s.per_cpu[64].kernel_pct, Gap);
        assert_eq!(s.per_cpu[65].kernel_pct, V(32.5));
    }

    #[test]
    fn incomplete_inventory_and_invalid_totals_are_never_guessed() {
        let mut layout = Layout::new(2, vec![0, 1]);
        let rows = |key: &str| {
            vec![
                ("0,3".into(), 40.),
                (key.into(), 10.),
                ("_Total".into(), 25.),
            ]
        };
        let s = layout.sample(rows("0,4"), rows("0,4"));
        assert_eq!(s.total_pct, V(25.));
        assert!(s.per_cpu.iter().all(|c| c.util_pct == Gap));
        let mut values = rows("1,7");
        values.push(("_Total".into(), 30.));
        let mut kernel = rows("1,7");
        kernel[0].1 = f64::NAN;
        kernel[1].1 = 50.;
        let s = layout.sample(values, kernel);
        assert_eq!(s.total_pct, Gap);
        assert_eq!(s.kernel_pct, Gap);
        assert_eq!(s.per_cpu[0].kernel_pct, Gap);
        assert_eq!(s.per_cpu[1].kernel_pct, V(10.));
        let clocks = vec![
            ("1,7".into(), 3200),
            ("0,3".into(), 2800),
            ("0,_Total".into(), 1000),
        ];
        assert_eq!(layout.frequency(clocks.clone()), Some(3000.));
        assert_eq!(layout.frequency(clocks[..1].to_vec()), None);
        assert_eq!(layout.frequency([clocks.clone(), clocks].concat()), None);
        let changed = layout.sample(rows("1,4"), rows("1,4"));
        assert_eq!(changed.per_cpu[1].util_pct, Gap);
    }
}
