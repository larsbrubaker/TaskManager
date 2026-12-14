//! Per-processor previews reuse Performance's group averaging and sample timeline.
//! Package temperature belongs to Overall only.
use super::*;
use crate::ui::instruments::TraceGraph;
use std::collections::BTreeMap;

#[derive(Default, PartialEq)]
pub(super) struct Sources {
    pub(super) entries: picker::Entries,
    groups: BTreeMap<String, Vec<usize>>,
    cores: Vec<usize>,
    load: bool,
    demand: Option<&'static str>,
}

fn cores(data: &TelemetryState) -> impl Iterator<Item = usize> + '_ {
    // The histories retain processors through temporary sampling gaps.
    let limit = data.machine().cpu.logical_cores;
    data.history().ids().filter_map(move |id| match id {
        SeriesId::CpuCore(i) if limit == 0 || *i < limit => Some(*i),
        _ => None,
    })
}

pub(super) fn caption(f: &Fonts, key: &str, name: &str) -> String {
    if let Some(node) = key.strip_prefix("node:") {
        format!("{} {node}", f.tr("Node"))
    } else {
        f.tr(name).to_owned()
    }
}

pub(super) struct Chart {
    pub title: String,
    pub graph: TraceGraph,
    pub usage: String,
    pub kernel: String,
    pub temperature: Option<String>,
}

impl Sources {
    pub(super) fn is_demand(&self, key: Option<&str>) -> bool {
        self.demand.is_some() && key == self.demand
    }

    pub(super) fn matches(&self, data: &TelemetryState) -> bool {
        self.load == performance::load::available(data)
            && self.demand == performance::demand::source(data)
            && self.cores.iter().copied().eq(cores(data))
    }

    pub(super) fn new(data: &TelemetryState) -> Self {
        let cores = cores(data).collect::<Vec<_>>();
        let load = performance::load::available(data);
        let demand = performance::demand::source(data);
        if cores.is_empty() && !load && demand.is_none() {
            return Self::default();
        }
        let cpu = &data.machine().cpu;
        let mut entries = vec![("overall".into(), "Overall".into())];
        let mut groups = BTreeMap::new();
        let mut group = |key: String, name: String, indices: &[usize]| {
            if !indices.is_empty() && indices.iter().all(|i| cores.binary_search(i).is_ok()) {
                entries.push((key.clone(), name));
                groups.insert(key, indices.to_vec());
            }
        };
        if cpu.core_classes.len() > 1 {
            for class in &cpu.core_classes {
                // Hardware refreshes may enumerate the same members in a different order.
                let mut members = class.logical_indices.clone();
                members.sort_unstable();
                group(
                    format!("class:{}:{members:?}", class.name),
                    class.name.clone(),
                    &members,
                );
            }
        }
        if cpu.numa_count() > 1 {
            for (node, indices) in cpu.numa_groups() {
                group(format!("node:{node}"), "Node".into(), &indices);
            }
        }
        entries.extend(
            cores
                .iter()
                .map(|i| (format!("core:{i}"), format!("CPU {i}"))),
        );
        if load {
            entries.push(("load".into(), "Load average".into()));
        }
        if let Some(name) = demand {
            entries.push((name.into(), name.into()));
        }
        Self {
            demand,
            load,
            entries,
            groups,
            cores,
        }
    }

    pub(super) fn plot(
        &self,
        data: &TelemetryState,
        f: &Fonts,
        prefs: Settings,
        key: Option<&str>,
    ) -> Chart {
        let history = data.history();
        let selected = key.and_then(|key| {
            self.entries
                .iter()
                .find(|(id, _)| id == key && id != "overall")
        });
        let Some((id, name)) = selected else {
            let (graph, temperature) = summary::cpu_graph(data, f, prefs);
            let latest = |id| {
                percent(
                    history
                        .get(&id)
                        .and_then(|h| h.latest())
                        .unwrap_or_default(),
                )
            };
            return Chart {
                title: "CPU".into(),
                graph,
                usage: latest(SeriesId::CpuTotal),
                kernel: latest(SeriesId::CpuKernel),
                temperature,
            };
        };
        let averages;
        let (usage, kernel) = if let Some(members) = self.groups.get(id) {
            averages = [SeriesId::CpuCore, SeriesId::CpuCoreKernel]
                .map(|series| performance::cpu::mean(data, members, prefs, series));
            (Some(&averages[0]), Some(&averages[1]))
        } else {
            let core = id.strip_prefix("core:").and_then(|n| n.parse().ok());
            (
                core.and_then(|i| history.get(&SeriesId::CpuCore(i))),
                core.and_then(|i| history.get(&SeriesId::CpuCoreKernel(i))),
            )
        };
        let graph = TraceGraph::new(Channel::Cpu)
            .styled(prefs)
            .sampled(data.sampled_at)
            .percent_axes(f, false)
            .with_trace(Channel::Cpu, usage, 100.)
            .with_trace(Channel::Kernel, kernel, 100.)
            .inspect(f, &data.timeline, usage);
        Chart {
            title: caption(f, id, name),
            graph,
            temperature: None,
            usage: percent(usage.and_then(|h| h.latest()).unwrap_or_default()),
            kernel: percent(kernel.and_then(|h| h.latest()).unwrap_or_default()),
        }
    }
}
