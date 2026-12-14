//! Compare short and sustained system load on a common axis. Keep all
//! periods synchronized with CPU utilization and the scheduler plot.
use super::*;
use crate::settings::Settings;

const NAMES: [&str; 3] = ["1 min", "5 min", "15 min"];
const CHANNELS: [Channel; 3] = [Channel::Network, Channel::Npu, Channel::Memory];
const HINT: &str = "System load over 1, 5 and 15 minutes";

pub(in crate::ui::pages) fn available(data: &TelemetryState) -> bool {
    data.history().get(&Id::LoadAverage(1)).is_some()
}

pub(in crate::ui::pages) struct Load {
    pub graph: TraceGraph,
    pub readings: [(Channel, &'static str, String); 3],
}

pub(in crate::ui::pages) fn plot(
    data: &TelemetryState,
    f: &Fonts,
    style: Settings,
) -> Option<Load> {
    let get = |minutes| data.history().get(&Id::LoadAverage(minutes));
    let histories = [get(1)?, get(5)?, get(15)?];
    let bound = |previous: bool| {
        let max = histories
            .iter()
            .map(|h| {
                let values = if previous {
                    h.previous_window(style.columns(), style.regions()).0
                } else {
                    style.visible(h)
                };
                transfer::ceiling(values)
            })
            .fold(2., f64::max);
        (max / 2.).ceil() * 2.
    };
    let (old, new) = (bound(true), bound(false));
    let mut graph = TraceGraph::new(CHANNELS[0])
        .styled(style)
        .sampled(data.sampled_at)
        .count_axes(f, old, new);
    for (ch, history) in CHANNELS.into_iter().zip(histories) {
        graph = graph.with_scale(ch, Some(history), old, new);
    }
    let readings = std::array::from_fn(|i| {
        let value = histories[i]
            .latest()
            .and_then(Reading::into_value)
            .map_or_else(|| "—".into(), |n| format!("{n:.2}"));
        (CHANNELS[i], NAMES[i], value)
    });
    Some(Load {
        graph: graph
            .inspect(f, &data.timeline, Some(histories[0]))
            .load_labels(NAMES),
        readings,
    })
}

pub(super) fn chart(
    data: &TelemetryState,
    f: &Fonts,
    style: Settings,
    cursor: &LinkedCursor,
    height: f64,
) -> Option<View> {
    let load = plot(data, f, style)?;
    let mut heading = row().with_gap(4.).add_flex(
        Box::new(
            label(f, f.tr("Load average"), 12.)
                .with_tooltip(f.tr(HINT))
                .with_h_anchor(HAnchor::STRETCH)
                .with_ellipsis_if_clipped(true),
        ),
        1.,
    );
    for (i, ((ch, name, value), id)) in load
        .readings
        .into_iter()
        .zip(["load-1", "load-5", "load-15"])
        .enumerate()
    {
        let color = if style.colored {
            ink(ch)
        } else {
            current_visuals().text_color
        };
        heading = heading
            .add(trace_key(color, if style.dashed_overlay() { i } else { 0 }))
            .add(Box::new(
                readout(f, style, format!("{name}  {value}"), 11.)
                    .with_name(id)
                    .with_color(color)
                    .with_tooltip(f.tr(HINT)),
            ));
    }
    let graph = load
        .graph
        .link_cursor(cursor, 2, None, None)
        .with_name("load-average-plot");
    Some(fixed(
        height,
        Box::new(
            column()
                .with_gap(4.)
                .add(Box::new(heading))
                .add_flex(Box::new(graph), 1.),
        ),
    ))
}
