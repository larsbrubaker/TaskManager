//! Summary and Performance use measured waiting time, distinct from device
//! activity. A full stall can raise the severity independently of the bar.
use super::*;
use crate::ui::instruments::{Display, LinkedCursor, TraceGraph};
use crate::{telemetry::PressureLevel, Snapshot, TelemetryState};

const RESOURCES: [(SeriesId, &str, &str, Channel); 3] = [
    (SeriesId::CpuStall, "CPU", "CPU wait", Channel::Cpu),
    (
        SeriesId::MemoryPressure,
        "RAM",
        "RAM pressure",
        Channel::Memory,
    ),
    (SeriesId::IoStall, "I/O", "I/O wait", Channel::Disk),
];

pub(super) fn status(level: PressureLevel) -> (&'static str, Channel) {
    match level {
        PressureLevel::Normal => ("Normal", Channel::Cpu),
        PressureLevel::Elevated => ("Elevated", Channel::Energy),
        PressureLevel::Critical => ("Critical", Channel::Kernel),
    }
}

pub(super) fn tile(
    state: &AppState,
    f: &Fonts,
    data: &TelemetryState,
    s: &Snapshot,
) -> Option<View> {
    if s.cpu_stall.is_none() && s.io_stall.is_none() {
        return None;
    }
    let ram = s.memory.pressure_pct.into_value();
    let levels = [
        s.cpu_stall.map(|p| p.level),
        s.memory.pressure_level.into_value(),
        s.io_stall.map(|p| p.level),
    ];
    let (text, channel) = status(levels.into_iter().flatten().max()?);
    let color = ink(channel);
    let title = row()
        .with_gap(3.)
        .add_flex(
            Box::new(
                label(f, f.tr("Pressure"), 14.)
                    .with_strong(true)
                    .with_ellipsis_if_clipped(true)
                    .with_tooltip(f.tr("Highest pressure across measured resources")),
            ),
            1.,
        )
        .add(Box::new(
            readout(f, state.settings(), f.tr(text), 13.)
                .with_color(color)
                .with_name("summary-pressure-value"),
        ));
    let mut meters = row().with_gap(5.).with_v_anchor(VAnchor::STRETCH);
    let values = [s.cpu_stall.map(|p| p.pct), ram, s.io_stall.map(|p| p.pct)];
    for (i, (id, name, description, _)) in RESOURCES.into_iter().enumerate() {
        let Some(pct) = values[i] else { continue };
        let level = levels[i].map(status);
        let channel = level.map_or(Channel::Memory, |(_, ch)| ch);
        let number = if pct > 0. && pct < 1. {
            "<1%".into()
        } else {
            format!("{pct:.0}%")
        };
        let detail = format!(
            "{}  {pct:.2}%  ·  {}",
            f.tr(description),
            f.tr(level.map_or("Unavailable", |(name, _)| name))
        );
        let prior = data
            .history()
            .get(&id)
            .and_then(|h| h.iter().rev().nth(1))
            .unwrap_or_default();
        let bar = Display::meter(channel, Reading::Value(pct), false)
            .with_meter_color(ink(channel))
            .with_sample_transition(prior, state.settings().motion, data.sampled_at)
            .with_tooltip(detail.clone());
        let id = ["pressure-cpu", "pressure-ram", "pressure-io"][i];
        let caption = |text: &str, size| {
            label(f, text, size)
                .with_h_anchor(HAnchor::STRETCH)
                .with_align(agg_gui::LabelAlign::Center)
                .with_tooltip(detail.clone())
        };
        meters = meters.add_flex(
            Box::new(
                column()
                    .with_gap(0.)
                    .add(Box::new(
                        caption(f.tr(name), 10.5).with_name(format!("{id}-title")),
                    ))
                    .add(Box::new(
                        caption(&number, 11.).with_color(ink(channel)).with_name(id),
                    ))
                    .add(Box::new(bar)),
            ),
            1.,
        );
    }
    let tile = Container::new()
        .with_h_anchor(HAnchor::STRETCH)
        .with_v_anchor(VAnchor::STRETCH)
        .with_background(current_visuals().window_fill.lerp(color, 0.045))
        .with_border(color.with_alpha(0.42), 1.)
        .with_corner_radius(9.)
        .with_padding(8.)
        .add(Box::new(
            column()
                .with_gap(2.)
                .add(Box::new(title))
                .add_flex(Box::new(meters), 1.),
        ));
    Some(link(
        state,
        SeriesId::MemoryUsed,
        Box::new(tile),
        "summary-pressure",
    ))
}

pub(super) fn chart(
    data: &TelemetryState,
    f: &Fonts,
    style: crate::settings::Settings,
    cursor: &LinkedCursor,
) -> Option<View> {
    let h = data.history();
    let reference = h
        .get(&SeriesId::CpuStall)
        .or_else(|| h.get(&SeriesId::IoStall))?;
    let mut graph = TraceGraph::new(Channel::Cpu)
        .styled(style)
        .sampled(data.sampled_at)
        .percent_axes(f, false);
    let mut names = Vec::new();
    let mut legend = agg_gui::widgets::WeightedWrapRow::new(172., 18., 5.);
    for (id, _, name, ch) in RESOURCES {
        let Some(history) = h.get(&id) else { continue };
        if !history.iter().any(|v| v.is_value()) {
            continue;
        }
        let color = if style.colored {
            ink(ch)
        } else {
            current_visuals().text_color
        };
        let value = percent(history.latest().unwrap_or_default());
        let caption = format!("{}  {}", f.tr(name), f.tr(&value));
        let item = row()
            .with_gap(5.)
            .with_v_anchor(VAnchor::STRETCH)
            .add(trace_key(
                color,
                if style.dashed_overlay() {
                    names.len()
                } else {
                    0
                },
            ))
            .add_flex(
                Box::new(
                    readout(f, style, &caption, 12.)
                        .with_color(color)
                        .with_h_anchor(HAnchor::STRETCH)
                        .with_ellipsis_if_clipped(true)
                        .with_tooltip(caption)
                        .with_name(format!("stat-{name}")),
                ),
                1.,
            );
        legend.push(Box::new(item), 1.);
        graph = graph.with_trace(ch, Some(history), 100.);
        names.push(name);
    }
    let graph = graph
        .inspect(f, &data.timeline, Some(reference))
        .percent_labels(names)
        .link_cursor(cursor, super::performance::paging::COUNT + 1, None, None)
        .with_name("pressure-plot");
    Some(Box::new(
        FlexColumn::new()
            .with_h_anchor(HAnchor::STRETCH)
            .with_gap(4.)
            .add(Box::new(
                label(f, f.tr("System pressure"), 13.).with_bold(true),
            ))
            .add(Box::new(legend))
            .add(performance::fixed(100., Box::new(graph))),
    ))
}
