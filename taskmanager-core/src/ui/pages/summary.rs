//! Live Summary cards. Only the card contents follow the sampler; page
//! navigation, sidebar and title keep their widget identities between ticks.

use super::processes::icons;
use super::{
    devices::{self, memory_pct, ratio, Device},
    *,
};
use crate::format::format_bytes;
use crate::ui::instruments::{Display, TraceGraph};
use crate::{Snapshot, TelemetryState};
use agg_gui::{LabelAlign, SizedBox};
mod responsive;
mod tiles;
pub(super) use tiles::transfer_devices;

pub fn build(state: &AppState, fonts: &Fonts) -> View {
    Box::new(responsive::Dashboard::new(state.clone(), fonts.clone()))
}

fn header(
    fonts: &Fonts,
    style: crate::settings::Settings,
    title: &str,
    value: String,
    color: Color,
    id: &str,
) -> View {
    Box::new(
        row()
            .add_flex(
                Box::new(label(fonts, fonts.tr(title), 19.0).with_strong(true)),
                1.0,
            )
            .add(Box::new(
                readout(fonts, style, value, 19.0)
                    .with_strong(true)
                    .with_color(color)
                    .with_name(id),
            )),
    )
}

pub(super) fn memory_graph(
    data: &TelemetryState,
    fonts: &Fonts,
    style: crate::settings::Settings,
    s: &Snapshot,
) -> (TraceGraph, String) {
    let m = &s.memory;
    let mut graph = TraceGraph::new(Channel::Memory)
        .memory_axes(fonts)
        .styled(style)
        .sampled(data.sampled_at);
    if let Some(series) = data.history().get(&SeriesId::MemoryUsed) {
        graph.fit_nonnegative(series, (1u64 << 28) as f64);
        graph = graph.inspect(fonts, &data.timeline, Some(series));
    }
    let usage = format!(
        "{} / {}",
        display(m.used, format_bytes),
        display(m.total, format_bytes)
    );
    (graph, usage)
}

/// Both panels use the same clock, scale and sensor availability. Keep the
/// temperature axis through a gap while earlier readings are still visible.
pub(super) fn cpu_graph(
    data: &TelemetryState,
    fonts: &Fonts,
    style: crate::settings::Settings,
) -> (TraceGraph, Option<String>) {
    let history = data.history();
    let sensor = history
        .get(&SeriesId::CpuTemperature)
        .filter(|h| style.visible(h).iter().any(|r| r.is_value()));
    let cpu_graph = TraceGraph::new(Channel::Cpu)
        .styled(style)
        .sampled(data.sampled_at)
        .with_trace(Channel::Cpu, history.get(&SeriesId::CpuTotal), 100.0)
        .with_trace(Channel::Kernel, history.get(&SeriesId::CpuKernel), 100.0)
        .with_trace(Channel::Thermals, sensor, 110.0)
        .percent_axes(fonts, sensor.is_some())
        .inspect(fonts, &data.timeline, history.get(&SeriesId::CpuTotal));
    let temperature = sensor.and_then(|_| data.latest()).map(|s| {
        display(s.cpu.temperature_c, |c| {
            crate::format::format_temperature(c.into(), style.temperature)
        })
    });
    (cpu_graph, temperature)
}

fn dashboard(
    state: &AppState,
    data: &TelemetryState,
    fonts: &Fonts,
    limit: usize,
    compact: bool,
    owner: agg_gui::widget::WidgetId,
    icons: &icons::Shared,
) -> View {
    let Some(s) = data.latest() else {
        return Box::new(Container::new());
    };
    let style = state.settings();
    let all = devices::devices(data, s, style);
    let (cpu_graph, temperature) = cpu_graph(data, fonts, style);
    let mut legend = row()
        .with_gap(6.)
        .add(Box::new(
            label(fonts, "CPU", 12.).with_color(ink(Channel::Cpu)),
        ))
        .add(Box::new(
            readout(fonts, style, percent(s.cpu.total_pct), 12.)
                .with_color(ink(Channel::Cpu))
                .with_name("summary-cpu"),
        ));
    if !s.cpu.kernel_pct.is_unsupported() {
        legend = legend.add(Box::new(
            readout(
                fonts,
                style,
                format!("{}  {}", fonts.tr("Kernel"), percent(s.cpu.kernel_pct)),
                12.,
            )
            .with_color(ink(Channel::Kernel)),
        ));
    }
    let mut footer = Vec::new();
    if let Some(temperature) = temperature {
        legend = legend.add(Box::new(
            readout(fonts, style, fonts.tr(&temperature), 12.)
                .with_name("summary-temperature")
                .with_tooltip(fonts.tr("Temperature"))
                .with_color(ink(Channel::Thermals)),
        ));
    }
    let cores = data.machine().cpu.logical_cores;
    if cores > 0 {
        footer.push(format!("{cores} CPUs"));
    }
    if let Reading::Value(mhz) = s.cpu.frequency_mhz {
        footer.push(format!("{:.2} GHz", mhz / 1000.));
    }
    if let Reading::Value(watts) = s.cpu.power_w {
        footer.push(format!("{}  {watts:.1} W", fonts.tr("CPU power")));
    }
    let footer = if footer.is_empty() {
        style.history_label()
    } else {
        footer.join("   ·   ")
    };
    let demand = performance::demand::summary(data, fonts, style);
    let footer_text = if demand.is_some() && compact && cores > 0 {
        format!("{cores} CPUs")
    } else {
        footer.clone()
    };
    let mut details = row().with_gap(6.).add_flex(
        Box::new(
            label(fonts, footer_text, 11.)
                .with_h_anchor(HAnchor::STRETCH)
                .with_ellipsis_if_clipped(true)
                .with_tooltip(&footer)
                .with_dim(true),
        ),
        1.,
    );
    if let Some(count) = demand {
        details = details.add(count);
    }
    let cpu = card(
        column()
            .with_gap(6.)
            .add(Box::new(Display::headline(
                fonts.tr("CPU overview"),
                &s.cpu
                    .total_pct
                    .value()
                    .map_or_else(String::new, |v| format_percent(f64::from(*v))),
            )))
            .add(Box::new(legend))
            .add_flex(Box::new(cpu_graph.inside_dashboard(owner)), 1.)
            .add(Box::new(details)),
    );
    let top = row()
        .with_v_anchor(VAnchor::STRETCH)
        .add(Box::new(
            SizedBox::new()
                .with_width(182.)
                .with_v_anchor(VAnchor::STRETCH)
                .with_child(meters(state, fonts, s, &all, data)),
        ))
        .add_flex(
            link(state, SeriesId::CpuTotal, cpu, "summary-cpu-card"),
            1.12,
        )
        .add_flex(processes(state, s, fonts, compact, limit, icons), 1.);
    let m = &s.memory;
    let (graph, usage) = memory_graph(data, fonts, style, s);
    let mut stats = row().with_gap(18.0);
    for (name, reading) in [
        ("Available", m.available),
        ("Cached", m.cached),
        ("Swap used", m.swap_used),
    ] {
        if !reading.is_unsupported() {
            stats = stats.add(Box::new(label(
                fonts,
                format!("{}  {}", fonts.tr(name), display(reading, format_bytes)),
                12.0,
            )));
        }
    }
    let span = style.history_label();
    stats = stats.add_flex(
        Box::new(
            label(fonts, &span, 12.)
                .with_dim(true)
                .with_tooltip(span)
                .with_ellipsis_if_clipped(true)
                .with_h_anchor(HAnchor::STRETCH)
                .with_align(LabelAlign::Right),
        ),
        1.,
    );
    let memory = card(
        column()
            .add(header(
                fonts,
                style,
                "Memory utilization",
                usage,
                ink(Channel::Memory),
                "summary-memory",
            ))
            .add_flex(
                Box::new(
                    row()
                        .with_v_anchor(VAnchor::STRETCH)
                        .add(Box::new(
                            SizedBox::new()
                                .with_width(52.)
                                .with_v_anchor(VAnchor::STRETCH)
                                .with_child(meter(
                                    style,
                                    data,
                                    fonts,
                                    "",
                                    Channel::Memory,
                                    memory_pct(m),
                                    percent(memory_pct(m)),
                                )),
                        ))
                        .add_flex(Box::new(graph.inside_dashboard(owner)), 1.),
                ),
                1.0,
            )
            .add(Box::new(stats)),
    );
    Box::new(
        column()
            .with_padding(12.0)
            .add_flex(Box::new(top), 1.92)
            .add_flex(
                link(state, SeriesId::MemoryUsed, memory, "summary-memory-card"),
                1.0,
            )
            .add(tiles::build(state, fonts, data, s, &all, compact)),
    )
}

fn processes(
    state: &AppState,
    s: &std::sync::Arc<Snapshot>,
    fonts: &Fonts,
    compact: bool,
    limit: usize,
    icons: &icons::Shared,
) -> View {
    let v = current_visuals();
    let cpu = ink(Channel::Cpu);
    let rows = s
        .processes
        .value()
        .map(|table| {
            table
                .top_by_cpu(limit + 1)
                .into_iter()
                .filter(|r| Some(r.key.pid) != state.hidden_pid())
                .take(limit)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let count = if rows.is_empty() {
        String::new()
    } else {
        rows.len().to_string()
    };
    let mut body = column().with_gap(2.0).add(Box::new(Display::headline(
        fonts.tr("Top CPU processes"),
        &count,
    )));
    let line = |cells: [String; 4], item: Option<(crate::ProcessKey, usize, &str)>| -> View {
        let key = item.map(|(key, _, _)| key);
        let heading = key.is_none();
        let mut line = row()
            .with_padding(1.0)
            .with_gap(6.0)
            .with_clip_children_to_slots(true);
        if item.is_some_and(|(_, index, _)| index % 2 == 0) {
            line = line.with_background(v.text_color.with_alpha(0.04));
        }
        for (i, (text, weight)) in cells.into_iter().zip([0.95, 2.6, 1.05, 1.45]).enumerate() {
            let ink = if heading {
                crate::theme::caption_color(&v)
            } else if i == 2 {
                cpu
            } else {
                v.text_color
            };
            let align = if i < 2 {
                LabelAlign::Left
            } else {
                LabelAlign::Right
            };
            let cell = label(fonts, &text, 11.5)
                .with_tooltip(text)
                .with_ellipsis_if_clipped(true)
                .with_color(ink)
                .with_align(align)
                .with_h_anchor(HAnchor::STRETCH);
            let cell = if let (3, Some((_, index, hint))) = (i, item) {
                cell.with_name(format!("top-memory-{index}"))
                    .with_tooltip(hint)
            } else {
                cell
            };
            if let (1, Some(key)) = (i, key) {
                let name = row()
                    .with_gap(4.)
                    .with_v_anchor(VAnchor::STRETCH)
                    .add(icons::view(icons, state, fonts, Some(s), key, 18.))
                    .add_flex(Box::new(cell), 1.);
                line = line.add_flex(Box::new(name), weight);
            } else {
                line = line.add_flex(Box::new(cell), weight);
            }
        }
        Box::new(line)
    };
    if !compact {
        body = body.add(line(
            ["PID", "Name", "CPU", fonts.tr("Memory")].map(|t| fonts.tr(t).to_owned()),
            None,
        ));
    }
    if rows.is_empty() {
        body = body.add(Box::new(
            label(fonts, fonts.tr("Process CPU readings unavailable"), 12.0).with_dim(true),
        ));
    }
    let unused = limit.saturating_sub(rows.len());
    for (i, p) in rows.into_iter().enumerate() {
        let key = p.key;
        let state = state.clone();
        // Keep the numeric column aligned. A missing measurement gets a
        // localized explanation on hover, while measured zero stays "0 B".
        let (memory, hint) = match p.memory {
            Reading::Value(n) => {
                let bytes = format_bytes(n);
                (bytes.clone(), bytes)
            }
            Reading::Unavailable => ("—".into(), fonts.tr("Unavailable").to_owned()),
            Reading::Unsupported => ("—".into(), fonts.tr("Unsupported").to_owned()),
        };
        let cells = [
            key.pid.to_string(),
            p.name.clone(),
            percent(p.cpu_pct.map(|v| v * state.process_scale())),
            memory,
        ];
        let content = if compact {
            responsive::compact_process(&state, fonts, s, icons, key, cells, i)
        } else {
            line(cells, Some((key, i, &hint)))
        };
        body = body.add_flex(
            Box::new(
                Clickable::new(content)
                    .with_h_anchor(HAnchor::STRETCH)
                    .with_v_anchor(VAnchor::STRETCH)
                    .with_tooltip(format!(
                        "{} {} ({}) · {} {hint}",
                        fonts.tr("Inspect"),
                        p.name,
                        p.key.pid,
                        fonts.tr("Memory")
                    ))
                    .on_click(move || state.show_process(key))
                    .with_name(format!("top-process-{i}")),
            ),
            1.0,
        );
    }
    // Keep a short list aligned under its header even with just one reading.
    if unused > 0 {
        body = body.add_flex(Box::new(Container::new()), unused as f64);
    }
    card(body)
}

fn meter(
    style: crate::settings::Settings,
    data: &TelemetryState,
    fonts: &Fonts,
    name: &str,
    channel: Channel,
    level: Reading<f32>,
    value: String,
) -> View {
    let previous = |id: SeriesId| {
        data.history()
            .get(&id)
            .and_then(|h| h.iter().rev().nth(1))
            .unwrap_or(Reading::Unavailable)
    };
    let prior = match channel {
        Channel::Cpu => previous(SeriesId::CpuTotal),
        Channel::Thermals => previous(SeriesId::CpuTemperature).map(|v| v / 1.1),
        Channel::Memory => previous(SeriesId::MemoryUsed)
            .and_then(|v| data.machine().memory.total.map(|t| 100. * v / t as f32)),
        Channel::Energy => devices::previous_power(data, style),
        Channel::Gpu => data
            .latest()
            .and_then(|s| s.gpus.first())
            .map_or(Reading::Unavailable, |g| {
                previous(SeriesId::GpuUtil(g.id.clone()))
            }),
        _ => Reading::Unavailable,
    };
    let centered = |item: agg_gui::Label, text: &str| {
        item.with_h_anchor(HAnchor::STRETCH)
            .with_align(LabelAlign::Center)
            .with_color(ink(channel))
            .with_tooltip(text)
    };
    let mut stack = column().with_gap(6.);
    if !name.is_empty() {
        stack = stack.add(Box::new(centered(
            label(fonts, fonts.tr(name), 10.5),
            fonts.tr(name),
        )));
    }
    let shown = if value == "Unavailable" {
        "N/A"
    } else {
        &value
    };
    Box::new(
        stack
            .add_flex(
                Box::new(
                    Display::meter(channel, level, true)
                        .with_resource_colors(style.colored)
                        .with_sample_transition(prior, style.motion, data.sampled_at),
                ),
                1.,
            )
            .add(Box::new(centered(
                readout(fonts, style, shown, 10.5),
                &value,
            ))),
    )
}

fn meters(
    state: &AppState,
    fonts: &Fonts,
    s: &Snapshot,
    all: &[Device],
    data: &TelemetryState,
) -> View {
    let style = state.settings();
    let bar = |key: &str, id, name: &str, channel, level, value| {
        link(
            state,
            id,
            meter(style, data, fonts, name, channel, level, value),
            &format!("summary-{key}-meter"),
        )
    };
    let mut bars = row().with_gap(1.).with_v_anchor(VAnchor::STRETCH).add_flex(
        bar(
            "cpu",
            SeriesId::CpuTotal,
            "CPU",
            Channel::Cpu,
            s.cpu.total_pct,
            percent(s.cpu.total_pct),
        ),
        1.,
    );
    let power = all
        .iter()
        .find(|d| d.id == SeriesId::SystemPower && !d.traces.is_empty());
    if let Some(d) = power {
        bars = bars.add_flex(
            bar(
                "power",
                d.id.clone(),
                "Power",
                Channel::Energy,
                d.level,
                d.value.clone(),
            ),
            1.,
        );
    } else {
        let ram = memory_pct(&s.memory);
        bars = bars.add_flex(
            bar(
                "ram",
                SeriesId::MemoryUsed,
                "RAM",
                Channel::Memory,
                ram,
                percent(ram),
            ),
            1.,
        );
    }
    if let Reading::Value(c) = s.cpu.temperature_c {
        bars = bars.add_flex(
            bar(
                "temperature",
                SeriesId::CpuTotal,
                "Temp",
                Channel::Thermals,
                Reading::Value(c / 1.1),
                format!("{:.1}°", style.degrees(c)),
            ),
            1.,
        );
    } else if s.memory.swap_total.value().is_some_and(|n| *n > 0) {
        let swap = ratio(s.memory.swap_used, s.memory.swap_total);
        bars = bars.add_flex(
            bar(
                "swap",
                SeriesId::MemoryUsed,
                "Swap",
                Channel::Disk,
                swap,
                percent(swap),
            ),
            1.,
        );
    }
    if let Some(gpu) = s.gpus.first() {
        bars = bars.add_flex(
            bar(
                "gpu",
                SeriesId::GpuUtil(gpu.id.clone()),
                "GPU",
                Channel::Gpu,
                gpu.util_pct,
                percent(gpu.util_pct),
            ),
            1.,
        );
    }
    let title = power.map_or_else(
        || fonts.tr("System").into(),
        |p| format!("SYS   {}", p.value),
    );
    let mut strip = Display::title(&title);
    if let Some(d) = power {
        strip = strip.with_tooltip(format!("{}   {}", fonts.tr("Power scale"), d.scale));
    }
    card(
        column()
            .with_gap(7.)
            .add(Box::new(strip))
            .add_flex(Box::new(bars), 1.),
    )
}
