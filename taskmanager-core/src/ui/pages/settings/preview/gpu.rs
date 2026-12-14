//! GPU picker entries pair a hardware ID with either the overview or a
//! measured engine. A driver may expose new queues after the first sample.
use super::*;
use crate::ui::instruments::{LinkedCursor, TraceGraph};
use performance::DevicePlot as Chart;

#[derive(Default, PartialEq)]
pub(super) struct Sources {
    pub entries: picker::Entries,
    observed: Vec<SeriesId>,
}

fn observed(data: &TelemetryState) -> impl Iterator<Item = &SeriesId> {
    data.history().ids().filter(|key| {
        matches!(
            key,
            SeriesId::GpuRenderer(_) | SeriesId::GpuTiler(_) | SeriesId::GpuQueue(..)
        ) && data
            .history()
            .get(key)
            .is_some_and(|h| h.values().next_back().is_some())
    })
}

impl Sources {
    pub fn matches(&self, data: &TelemetryState) -> bool {
        self.observed.iter().eq(observed(data))
    }

    pub fn new(data: &TelemetryState) -> Self {
        let adapters = &data.machine().gpus;
        let mut entries = adapters
            .iter()
            .map(|gpu| (format!("overview:{}", gpu.id), gpu.name.clone()))
            .collect::<picker::Entries>();
        for gpu in adapters {
            for engine in performance::engine_series(data, &gpu.id) {
                if engine.history.values().next_back().is_some() {
                    entries.push((format!("{}:{}", engine.widget, gpu.id), engine.title.into()));
                }
            }
        }
        Self {
            entries,
            observed: observed(data).cloned().collect(),
        }
    }

    pub fn caption(&self, f: &Fonts, key: &str, name: &str) -> String {
        let Some((kind, id)) = key.split_once(':') else {
            return name.into();
        };
        let label = if kind == "overview" {
            if name.is_empty() {
                id
            } else {
                name
            }
        } else {
            f.tr(name)
        };
        let mut adapters = self
            .entries
            .iter()
            .map_while(|(k, _)| k.strip_prefix("overview:"));
        if adapters.clone().nth(1).is_some() {
            if let Some(index) = adapters.position(|adapter| adapter == id) {
                return format!("GPU {index} · {label}");
            }
        }
        label.to_owned()
    }
}

pub(super) fn heading(
    f: &Fonts,
    color: agg_gui::Color,
    reading: Label,
    title: Option<&str>,
    range: Option<View>,
) -> View {
    let mut header = row().with_gap(7.).add(trace_key(color, 0));
    if let Some(title) = title {
        header = header.add(Box::new(label(f, title, 12.).with_color(color)));
        if let Some(range) = range {
            header = header.add_flex(range, 1.);
        }
        return Box::new(
            column()
                .with_gap(1.)
                .add(Box::new(header))
                .add(Box::new(reading)),
        );
    }
    if let Some(range) = range {
        Box::new(header.add(Box::new(reading)).add_flex(range, 1.))
    } else {
        Box::new(header.add_flex(Box::new(reading), 1.))
    }
}

pub(super) fn charts(
    data: &TelemetryState,
    f: &Fonts,
    prefs: Settings,
    d: &devices::Device,
    id: &str,
    cursor: &LinkedCursor,
    selection: Option<&str>,
) -> Vec<Chart> {
    let engine = selection
        .and_then(|key| key.split_once(':'))
        .filter(|(kind, adapter)| *kind != "overview" && *adapter == id)
        .and_then(|(kind, _)| {
            performance::engine_series(data, id)
                .into_iter()
                .find(|e| e.widget == kind)
        });
    let Some(engine) = engine else {
        return performance::gpu::preview(data, f, prefs, d, id, cursor);
    };
    let history = Some(engine.history);
    let graph = TraceGraph::new(engine.channel)
        .styled(prefs)
        .sampled(data.sampled_at)
        .percent_axes(f, false)
        .with_trace(engine.channel, history, 100.)
        .inspect(f, &data.timeline, history)
        .link_cursor(cursor, 1, Some(Box::new(percent)), None);
    vec![
        performance::gpu::utilization(data, f, prefs, d, cursor),
        Chart {
            title: engine.title,
            channel: engine.channel,
            name: "gpu-engine-plot",
            graph,
            reading: percent(engine.history.latest().unwrap_or_default()),
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn engine_picker_uses_the_gpu_number_only_when_needed() {
        agg_gui::ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
        let f = crate::install_theme_and_fonts(1.).unwrap();
        let mut sources = Sources::default();
        sources
            .entries
            .push(("overview:pci:01".into(), "Long adapter model".into()));
        let key = "gpu-tiler:pci:01";
        assert_eq!(sources.caption(&f, key, "Tiler"), "Tiler");
        sources
            .entries
            .insert(0, ("overview:pci:00".into(), "Long adapter model".into()));
        assert_eq!(sources.caption(&f, key, "Tiler"), "GPU 1 · Tiler");
    }
}
