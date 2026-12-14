//! A queue depth is an instantaneous thread count, independent of CPU
//! utilization. Linux runnable counts also include executing threads.
use super::*;
use crate::{settings::Settings, telemetry::CpuDemand};

struct Demand {
    id: Id,
    name: &'static str,
    description: &'static str,
    value: Reading<u64>,
}

impl Demand {
    fn read(data: &TelemetryState) -> Option<Self> {
        let reading = data.latest()?.cpu_demand.or_else(|| {
            // Retain the axis during gaps and when seeking through recordings.
            let history = data.history();
            if history.get(&Id::CpuQueue).is_some() {
                Some(CpuDemand::Queued(Reading::Unavailable))
            } else {
                history
                    .get(&Id::CpuRunnable)
                    .map(|_| CpuDemand::Runnable(Reading::Unavailable))
            }
        })?;
        let (id, name, description, value) = match reading {
            CpuDemand::Queued(n) => (Id::CpuQueue, "CPU queue", "Threads waiting for CPU time", n),
            CpuDemand::Runnable(n) => (Id::CpuRunnable, "Runnable", "Running and ready threads", n),
        };
        Some(Self {
            id,
            name,
            description,
            value: value.map(u64::from),
        })
    }

    fn caption(&self, f: &Fonts, style: Settings, summary: bool) -> Label {
        let number = display(self.value, crate::format::format_count);
        let text = format!("{}  {}", f.tr(self.name), f.tr(&number));
        readout(f, style, &text, if summary { 11. } else { 13. })
            .with_color(if style.colored {
                ink(Channel::Network)
            } else {
                current_visuals().text_color
            })
            .with_name(if summary {
                "summary-demand"
            } else {
                "cpu-demand"
            })
            .with_tooltip(format!("{text} · {}", f.tr(self.description)))
    }
}

pub(in crate::ui::pages) fn summary(
    data: &TelemetryState,
    f: &Fonts,
    style: Settings,
) -> Option<View> {
    Some(Box::new(Demand::read(data)?.caption(f, style, true)))
}

fn series(data: &TelemetryState) -> Option<(Demand, &crate::History)> {
    let demand = Demand::read(data)?;
    let history = data.history().get(&demand.id)?;
    history.values().next()?;
    Some((demand, history))
}

pub(super) fn available(data: &TelemetryState) -> bool {
    series(data).is_some()
}

const BLOCKED: &str = "I/O blocked";

pub(in crate::ui::pages) fn source(data: &TelemetryState) -> Option<&'static str> {
    series(data).map(|(d, _)| d.name)
}

pub(in crate::ui::pages) struct Plot {
    pub graph: TraceGraph,
    demand: Demand,
    blocked: Option<Reading<u64>>,
}

impl Plot {
    pub(in crate::ui::pages) fn readings(
        &self,
    ) -> Vec<(Channel, &'static str, &'static str, String)> {
        let number = |n: Reading<u64>| {
            n.into_value()
                .map_or_else(|| "—".into(), crate::format::format_count)
        };
        let mut items = vec![(
            Channel::Network,
            self.demand.name,
            "settings-demand",
            number(self.demand.value),
        )];
        if let Some(n) = self.blocked {
            items.push((Channel::Thermals, BLOCKED, "settings-blocked", number(n)));
        }
        items
    }
}

pub(in crate::ui::pages) fn plot(
    data: &TelemetryState,
    f: &Fonts,
    style: Settings,
) -> Option<Plot> {
    let (demand, history) = series(data)?;
    let io = data.history().get(&Id::IoBlocked);
    // Both traces move together as a peak enters or leaves the visible window.
    let bound = |previous: bool| {
        let peak = [Some(history), io]
            .into_iter()
            .flatten()
            .map(|h| {
                transfer::ceiling(if previous {
                    h.previous_window(style.columns(), style.regions()).0
                } else {
                    style.visible(h)
                })
            })
            .fold(2., f64::max);
        (peak / 2.).ceil() * 2.
    };
    let (old, new) = (bound(true), bound(false));
    let mut graph = TraceGraph::new(Channel::Network)
        .styled(style)
        .sampled(data.sampled_at)
        .count_axes(f, old, new)
        .with_scale(Channel::Network, Some(history), old, new);
    let blocked = io.map(|_| {
        data.latest()
            .and_then(|s| s.io_blocked)
            .unwrap_or_default()
            .map(u64::from)
    });
    if io.is_some() {
        graph = graph.with_scale(Channel::Thermals, io, old, new);
    }
    graph = graph.inspect(f, &data.timeline, Some(history));
    graph = if let Some(n) = blocked {
        graph
            .count_labels([demand.name, BLOCKED])
            .latest_counts([demand.value, n])
    } else {
        graph
            .count_labels([demand.name])
            .latest_counts([demand.value])
    };
    Some(Plot {
        graph,
        demand,
        blocked,
    })
}

pub(super) fn chart(
    data: &TelemetryState,
    f: &Fonts,
    style: Settings,
    cursor: &LinkedCursor,
    height: f64,
) -> Option<View> {
    let Plot {
        graph,
        demand,
        blocked,
    } = plot(data, f, style)?;
    let graph = graph
        .link_cursor(cursor, 1, None, None)
        .with_name("demand-plot");
    let fit = |label: Label| {
        Box::new(
            label
                .with_h_anchor(HAnchor::STRETCH)
                .with_ellipsis_if_clipped(true),
        ) as View
    };
    let primary = demand.caption(f, style, false);
    let title = if let Some(n) = blocked {
        let value = n
            .into_value()
            .map_or_else(|| "—".into(), crate::format::format_count);
        let text = format!("{}  {}", f.tr(BLOCKED), value);
        let color = |ch| {
            if style.colored {
                ink(ch)
            } else {
                current_visuals().text_color
            }
        };
        let secondary = readout(f, style, &text, 13.)
            .with_name("cpu-blocked")
            .with_color(color(Channel::Thermals))
            .with_tooltip(format!("{text} · {}", f.tr("Tasks waiting for I/O")));
        row()
            .with_gap(5.)
            .add(trace_key(color(Channel::Network), 0))
            .add(Box::new(primary))
            .add(trace_key(
                color(Channel::Thermals),
                usize::from(style.dashed_overlay()),
            ))
            .add_flex(fit(secondary), 1.)
    } else {
        let detail = label(f, f.tr(demand.description), 11.)
            .with_dim(true)
            .with_align(LabelAlign::Right)
            .with_tooltip(f.tr(demand.description));
        row()
            .with_gap(8.)
            .add(Box::new(primary))
            .add_flex(fit(detail), 1.)
    };
    Some(fixed(
        height,
        Box::new(
            column()
                .with_gap(4.)
                .add(Box::new(title))
                .add_flex(Box::new(graph), 1.),
        ),
    ))
}
