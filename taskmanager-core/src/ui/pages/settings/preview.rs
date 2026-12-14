//! Live graph choices local to a Settings page or window. The controls and
//! scroll view stay mounted when the sample or selected graph changes.
use super::*;
use performance::{memory::Comparison, paging};
mod cpu;
mod disk;
mod gpu;
mod picker;
mod sensors;
use crate::ui::instruments::transition::Transition;
use crate::ui::pages::navigation as nav;
use crate::TelemetryState;
use std::{cell::RefCell, rc::Rc};

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Plot {
    #[default]
    Cpu,
    Gpu,
    Npu,
    Memory,
    Disk,
    Network,
    Energy,
    Thermals,
}
const CHOICES: [(Plot, &str, &str, char); 8] = [
    (Plot::Cpu, "CPU", "preview-cpu", fa::MICROCHIP),
    (Plot::Gpu, "GPU", "preview-gpu", fa::TELEVISION),
    (Plot::Npu, "NPU", "preview-npu", fa::CUBE),
    (Plot::Memory, "Memory", "preview-memory", fa::CUBES),
    (Plot::Disk, "Disk", "preview-disk", fa::HDD_O),
    (Plot::Network, "Network", "preview-network", fa::GLOBE),
    (Plot::Energy, "Energy", "preview-energy", fa::BOLT),
    (
        Plot::Thermals,
        "Thermals",
        "preview-thermals",
        fa::THERMOMETER_HALF,
    ),
];
fn available(state: &AppState, inventory: &picker::Inventory) -> [bool; CHOICES.len()] {
    let Some(data) = state.telemetry() else {
        return CHOICES.map(|(plot, ..)| plot == Plot::Cpu);
    };
    let m = data.machine();
    let memory = data.latest().is_some_and(|s| s.memory.used.is_value())
        || m.memory.total.is_value()
        || data
            .history()
            .get(&SeriesId::MemoryUsed)
            .is_some_and(|h| h.values().next().is_some());
    CHOICES.map(|(plot, ..)| match plot {
        Plot::Cpu => true,
        Plot::Energy | Plot::Thermals => !inventory.entries(plot).is_empty(),
        Plot::Memory => memory,
        Plot::Disk => !m.disks.is_empty(),
        Plot::Network => !m.networks.is_empty(),
        Plot::Gpu => !m.gpus.is_empty(),
        Plot::Npu => !m.npus.is_empty(),
    })
}

#[derive(Clone, Default)]
pub(super) struct Preview(Rc<RefCell<Mix>>);
struct Mix {
    tabs: Rc<RefCell<nav::Slide>>,
    selected: Plot,
    shown: Plot,
    compact: bool,
    selected_ids: [Option<String>; CHOICES.len()],
    shown_id: Option<String>,
    revision: u64,
    inventory: picker::Inventory,
    phase: f64,
    fade: Option<Transition>,
}
impl Default for Mix {
    fn default() -> Self {
        Self {
            tabs: Default::default(),
            selected: Plot::Cpu,
            shown: Plot::Cpu,
            compact: false,
            selected_ids: Default::default(),
            shown_id: None,
            revision: 0,
            inventory: Default::default(),
            phase: 1.,
            fade: None,
        }
    }
}
impl Mix {
    fn selected_id(&self) -> Option<&str> {
        self.selected_ids[self.selected as usize].as_deref()
    }
    fn choose(&mut self, plot: Plot, mode: Motion) {
        if self.selected == plot {
            return;
        }
        self.selected = plot;
        self.pin_device();
        self.transition(mode);
    }
    fn opacity(&self) -> f64 {
        let t = self.phase;
        t * t * (3. - 2. * t)
    }
    fn transition(&mut self, mode: Motion) {
        // Change units only at the zero crossing. A reversal before that
        // point simply brightens the graph that is still on screen.
        let start = if self.selected == self.shown && self.selected_id() == self.shown_id.as_deref()
        {
            self.phase
        } else {
            -self.phase
        };
        self.fade = Some(Transition::fade_phase(start, mode));
    }
    fn advance(&mut self, choices: [bool; CHOICES.len()], mode: Motion) {
        if !choices[self.selected as usize] {
            self.choose(Plot::Cpu, Motion::Off);
        }
        let Some(fade) = &mut self.fade else { return };
        let t = if mode == Motion::Off || !choices[self.shown as usize] {
            1.
        } else {
            fade.tick()
        };
        self.phase = t.abs();
        if t >= 0.
            && (self.shown != self.selected || self.shown_id.as_deref() != self.selected_id())
        {
            self.shown = self.selected;
            self.shown_id = self.selected_id().map(str::to_owned);
            self.revision = self.revision.wrapping_add(1);
        }
        if t == 1. {
            self.fade = None;
        }
    }
}
impl Preview {
    pub(super) fn advance(&self, s: &AppState, width: f64) {
        let mut mix = self.0.borrow_mut();
        if mix.compact != (width < 680.) {
            mix.compact = width < 680.;
            mix.revision = mix.revision.wrapping_add(1);
        }
        if let Some(data) = s.telemetry() {
            mix.refresh(&data);
        }
        let choices = available(s, &mix.inventory);
        mix.advance(choices, s.settings().motion);
    }
    pub(super) fn controls(&self, s: &AppState, f: &Fonts) -> View {
        let version = self.clone();
        let (key, state, f, preview) = (s.clone(), s.clone(), f.clone(), self.clone());
        Box::new(
            Rebuilder::new(
                move || {
                    let mix = version.0.borrow();
                    mix.controls_key(available(&key, &mix.inventory), key.settings().motion)
                },
                move || {
                    let mut buttons = row().with_gap(5.);
                    let choices = available(&state, &preview.0.borrow().inventory);
                    if choices[1..].contains(&true)
                        || preview.0.borrow().inventory.entries(Plot::Cpu).len() > 1
                    {
                        if let Some(menu) = picker::build(&state, &f, &preview) {
                            buttons = buttons.add_flex(menu, 1.);
                        } else {
                            let mix = preview.0.borrow();
                            let caption = mix.source_caption(&f);
                            buttons = buttons.add_flex(
                                Box::new(
                                    label(&f, caption, 13.)
                                        .with_name("preview-source")
                                        .with_h_anchor(HAnchor::STRETCH)
                                        .with_align(agg_gui::LabelAlign::Right)
                                        .with_ellipsis_if_clipped(true)
                                        .with_tooltip(caption)
                                        .with_color(caption_color(&current_visuals())),
                                ),
                                1.,
                            );
                        }
                        let mut tabs = FlexRow::new().with_gap(2.);
                        let mut index = 0;
                        let compact = preview.0.borrow().compact;
                        for (plot, title, id, icon) in CHOICES {
                            if !choices[plot as usize] {
                                continue;
                            }
                            let (active, click, s) =
                                (preview.clone(), preview.clone(), state.clone());
                            if preview.0.borrow().selected == plot {
                                index = tabs.children().len();
                            }
                            let button = if compact {
                                Button::new(icon.to_string(), f.ui.clone())
                                    .with_tooltip(f.tr(title))
                                    .with_compact()
                                    .with_min_size(agg_gui::Size::new(27., 24.))
                                    .with_font_size(15.)
                            } else {
                                Button::new(f.tr(title), f.ui.clone()).with_font_size(12.)
                            };
                            tabs = tabs.add(Box::new(
                                button
                                    .with_subtle()
                                    .with_outlined()
                                    .with_active_fn(move || active.0.borrow().selected == plot)
                                    .with_name(id)
                                    .on_click(move || {
                                        click.0.borrow_mut().choose(plot, s.settings().motion);
                                        agg_gui::animation::request_draw();
                                    }),
                            ));
                        }
                        buttons = buttons.add(nav::tabs(
                            tabs,
                            index,
                            preview.0.borrow().tabs.clone(),
                            state.settings().motion,
                            "preview-marker",
                        ));
                    }
                    Box::new(buttons)
                },
            )
            .with_h_anchor(HAnchor::STRETCH)
            .with_v_anchor(VAnchor::CENTER),
        )
    }
    pub(super) fn chart(&self, s: &AppState, f: &Fonts) -> View {
        let (key, state, f, version, preview) =
            (s.clone(), s.clone(), f.clone(), self.clone(), self.clone());
        let cursor = crate::ui::instruments::LinkedCursor::default();
        let graph = Rebuilder::new(
            revision_of(move || {
                (
                    key.settings_version(),
                    key.telemetry().map(|d| d.generation()),
                    version.0.borrow().revision,
                )
            }),
            move || {
                let Some(data) = state.telemetry() else {
                    return Box::new(label(&f, f.tr("Waiting for CPU readings…"), 14.));
                };
                let prefs = state.settings();
                let plot = preview.0.borrow().shown;
                let needs_device =
                    matches!(plot, Plot::Disk | Plot::Network | Plot::Gpu | Plot::Npu);
                let all = if needs_device {
                    data.latest()
                        .map(|s| devices::devices(&data, s, prefs))
                        .unwrap_or_default()
                } else {
                    Vec::new()
                };
                let (network, disk) = summary::transfer_devices(&data, &all);
                let mix = preview.0.borrow();
                let chosen = mix.shown_id.as_deref().and_then(|id| {
                    all.iter().find(|d| match (&d.id, plot) {
                        (SeriesId::GpuUtil(key), Plot::Gpu)
                        | (SeriesId::DiskRead(key), Plot::Disk) => id
                            .split_once(':')
                            .is_some_and(|(_, adapter)| adapter == key),
                        (SeriesId::NpuActive(key), Plot::Npu)
                        | (SeriesId::NetRx(key), Plot::Network) => id == key,
                        _ => false,
                    })
                });
                let device = chosen.or(match plot {
                    Plot::Cpu | Plot::Memory | Plot::Energy | Plot::Thermals => None,
                    Plot::Npu => all.iter().find(|d| matches!(d.id, SeriesId::NpuActive(_))),
                    Plot::Gpu => all.iter().find(|d| matches!(d.id, SeriesId::GpuUtil(_))),
                    Plot::Disk => disk,
                    Plot::Network => network,
                });
                if needs_device && device.is_none() {
                    return Box::new(label(&f, f.tr("Waiting for data…"), 14.));
                }
                panel(&data, &f, prefs, device, preview.clone(), &cursor)
            },
        )
        .with_h_anchor(HAnchor::STRETCH)
        .with_v_anchor(VAnchor::STRETCH);
        fixed(navigation::PREVIEW, Box::new(graph))
    }
}

fn panel(
    data: &TelemetryState,
    f: &Fonts,
    prefs: Settings,
    device: Option<&devices::Device>,
    preview: Preview,
    cursor: &crate::ui::instruments::LinkedCursor,
) -> View {
    let v = crate::theme::visuals(true);
    let color = |channel| {
        if prefs.colored {
            ChannelPalette::for_look(true).color(channel)
        } else {
            v.text_color
        }
    };
    // Choose from settings and available space alone. Changing digits
    // must never move the chart or the controls beneath the preview.
    let compact = preview.0.borrow().compact;
    let extended = prefs.compress || prefs.spacing.pixels().is_some();
    let gpu = device.is_some_and(|d| matches!(d.id, SeriesId::GpuUtil(_)));
    let timing = matches!(device.map(|d| &d.id), Some(SeriesId::DiskRead(_)))
        && preview
            .0
            .borrow()
            .shown_id
            .as_deref()
            .is_some_and(|id| id.starts_with("timing:"));
    let demand = {
        let mix = preview.0.borrow();
        (mix.shown == Plot::Cpu && mix.inventory.cpu.is_demand(mix.shown_id.as_deref()))
            .then(|| performance::demand::plot(data, f, prefs))
            .flatten()
    };
    let load = {
        let mix = preview.0.borrow();
        (mix.shown == Plot::Cpu && mix.shown_id.as_deref() == Some("load"))
            .then(|| performance::load::plot(data, f, prefs))
            .flatten()
    };
    let comparison = {
        let mix = preview.0.borrow();
        Comparison::ALL
            .into_iter()
            .find(|kind| mix.shown == Plot::Memory && mix.shown_id.as_deref() == Some(kind.key()))
    };

    let activity = {
        let mix = preview.0.borrow();
        (mix.shown == Plot::Memory)
            .then(|| {
                paging::activities(data)
                    .into_iter()
                    .find(|kind| mix.shown_id.as_deref() == Some(kind.key))
            })
            .flatten()
    };
    let separate = if timing
        || gpu
        || demand.is_some()
        || load.is_some()
        || comparison.is_some()
        || activity.is_some()
    {
        compact || extended
    } else {
        compact && extended
    };
    let reading_size = if separate { 13. } else { 14. };
    let history = || {
        let range = prefs.history_label();
        Box::new(
            label(f, &range, if separate { 11.5 } else { 13. })
                .with_color(v.text_dim.lerp(v.text_color, 0.36))
                .with_h_anchor(HAnchor::STRETCH)
                .with_align(agg_gui::LabelAlign::Right)
                .with_ellipsis_if_clipped(true)
                .with_tooltip(range)
                .with_name("settings-preview-range"),
        ) as View
    };
    if let Some(kind) = activity {
        let Some(plot) = kind.plot(data, f, prefs) else {
            return Box::new(label(f, f.tr("Waiting for data…"), 14.));
        };
        let mut title = row().with_gap(7.);
        for (i, id) in ["settings-page-first", "settings-page-second"]
            .into_iter()
            .enumerate()
        {
            let ink = color(kind.channels[i]);
            let value = format!("{}  {}", f.tr(kind.labels[i]), f.tr(&plot.values[i]));
            let hint = format!("{value} · {}", f.tr(plot.hints[i]));
            title = title
                .add(trace_key(ink, if prefs.dashed_overlay() { i } else { 0 }))
                .add_flex(
                    Box::new(
                        readout(f, prefs, &value, reading_size)
                            .with_h_anchor(HAnchor::STRETCH)
                            .with_ellipsis_if_clipped(true)
                            .with_tooltip(hint)
                            .with_name(id)
                            .with_color(ink),
                    ),
                    1.,
                );
        }
        let units = Box::new(
            label(f, f.tr(plot.units), 12.)
                .with_name("settings-page-units")
                .with_color(v.text_color)
                .with_tooltip(f.tr(plot.description)),
        );
        let graph = plot.graph.on_dark_panel();
        let graph = if prefs.motion == Motion::Off {
            graph.still()
        } else {
            graph
        };
        let graph = Box::new(graph.with_name(format!("settings-{}", kind.key)));
        let chart = Box::new(
            column()
                .with_name("settings-preview-graph")
                .add_flex(graph, 1.),
        );
        let content = if separate {
            column()
                .with_gap(2.)
                .add(Box::new(title))
                .add_flex(chart, 1.)
                .add(Box::new(row().add(units).add_flex(history(), 1.)))
        } else {
            column()
                .with_gap(6.)
                .add(Box::new(title.add(units).add_flex(history(), 1.)))
                .add_flex(chart, 1.)
        };
        return faded(
            preview,
            Box::new(content),
            color(kind.channels[0]),
            separate,
        );
    }
    if let Some(d) = device {
        if gpu || timing {
            let mut plots = row().with_gap(10.).with_v_anchor(VAnchor::STRETCH);
            let charts = match &d.id {
                SeriesId::DiskRead(id) => {
                    performance::transfer::disk_timing(data, f, prefs, id, cursor)
                }
                SeriesId::GpuUtil(id) => gpu::charts(
                    data,
                    f,
                    prefs,
                    d,
                    id,
                    cursor,
                    preview.0.borrow().shown_id.as_deref(),
                ),
                _ => Vec::new(),
            };
            if timing {
                plots = plots.with_name("settings-preview-graph");
            }
            // Keep both units visible in a narrow three-chart GPU preview.
            let stack = charts
                .iter()
                .any(|p| matches!(p.name, "gpu-dedicated-plot" | "gpu-shared-plot"));
            for (index, plot) in charts.into_iter().enumerate() {
                let primary = gpu && index == 0;
                let key = if primary {
                    "settings-gpu".into()
                } else {
                    format!("settings-{}", plot.name.trim_end_matches("-plot"))
                };
                let title = if primary { &d.name } else { f.tr(plot.title) };
                let caption = format!("{title}  {}", f.tr(&plot.reading));
                let value = if stack { f.tr(&plot.reading) } else { &caption };
                let heading = readout(f, prefs, value, reading_size)
                    .with_color(color(plot.channel))
                    .with_name(key)
                    .with_h_anchor(HAnchor::STRETCH)
                    .with_ellipsis_if_clipped(true)
                    .with_tooltip(format!(
                        "{} · {caption}",
                        if timing { &d.name } else { &d.subtitle }
                    ));
                let range = (index == 0 && !separate).then(history);
                let header = gpu::heading(
                    f,
                    color(plot.channel),
                    heading,
                    stack.then_some(title),
                    range,
                );
                let name = if primary {
                    "settings-preview-graph".into()
                } else {
                    format!("settings-{}", plot.name)
                };
                let graph = plot.graph.on_dark_panel().with_name(name);
                let graph = if prefs.motion == Motion::Off {
                    graph.still()
                } else {
                    graph
                };
                plots = plots.add_flex(
                    Box::new(
                        column()
                            .with_gap(if separate { 2. } else { 6. })
                            .add(header)
                            .add_flex(Box::new(graph), 1.),
                    ),
                    1.,
                );
            }
            // The time range applies to every adapter graph. Give it the
            // full width even with separate dedicated and shared memory.
            let content: View = if separate {
                Box::new(
                    column()
                        .with_gap(2.)
                        .add_flex(Box::new(plots), 1.)
                        .add(history()),
                )
            } else {
                Box::new(plots)
            };
            return faded(preview, content, color(d.channel), separate);
        }
    }
    let events = device.and_then(|d| performance::transfer::event_rates(data, f, prefs, d, cursor));
    let cpu_name;
    let (accent, graph, series) = if let Some(d) = device {
        if matches!(d.id, SeriesId::NpuActive(_)) {
            (
                d.channel,
                d.npu_graph(data, prefs, f, cursor).on_dark_panel(),
                vec![(d.channel, d.traces[0].2, "settings-npu", d.value.clone())],
            )
        } else {
            let ids = if matches!(d.id, SeriesId::DiskRead(_)) {
                ["settings-read", "settings-write"]
            } else {
                ["settings-receive", "settings-send"]
            };
            let pair = ids
                .into_iter()
                .enumerate()
                .map(|(i, id)| (d.traces[i].1, d.stats[i].0, id, d.stats[i].1.clone()))
                .collect::<Vec<_>>();
            (
                d.channel,
                d.transfer_graph(data, prefs, f).on_dark_panel(),
                pair,
            )
        }
    } else if matches!(preview.0.borrow().shown, Plot::Energy | Plot::Thermals) {
        let mix = preview.0.borrow();
        let Some(sensor) = sensors::plot(data, f, prefs, &mix) else {
            return Box::new(label(f, f.tr("Waiting for data…"), 14.));
        };
        (
            sensor.channel,
            sensor.graph,
            vec![(sensor.channel, sensor.title, sensor.key, sensor.value)],
        )
    } else if let Some(plot) = demand {
        let series = plot.readings();
        (Channel::Network, plot.graph.on_dark_panel(), series)
    } else if let Some(load) = load {
        let series = load
            .readings
            .into_iter()
            .zip(["settings-load-1", "settings-load-5", "settings-load-15"])
            .map(|((ch, label, value), id)| (ch, label, id, value))
            .collect();
        (Channel::Network, load.graph.on_dark_panel(), series)
    } else if let Some(kind) = comparison {
        let Some(plot) = kind.plot(data, f, prefs) else {
            return Box::new(label(f, f.tr("Waiting for data…"), 14.));
        };
        let series = plot
            .values
            .into_iter()
            .zip(match kind {
                Comparison::Compressor => ["settings-original", "settings-compressed"],
                Comparison::Free => ["settings-free", "settings-speculative"],
                Comparison::Cache => ["settings-cached", "settings-purgeable"],
                Comparison::Lists => ["settings-active", "settings-inactive"],
                Comparison::Backing => ["settings-anonymous", "settings-file-backed"],
                Comparison::Commit => ["settings-committed", "settings-commit-limit"],
            })
            .map(|((channel, name, value), id)| (channel, name, id, value))
            .collect();
        (Channel::Memory, plot.graph.on_dark_panel(), series)
    } else if preview.0.borrow().shown == Plot::Memory {
        let Some(s) = data.latest() else {
            return Box::new(label(f, f.tr("Waiting for data…"), 14.));
        };
        let (graph, usage) = summary::memory_graph(data, f, prefs, s);
        (
            Channel::Memory,
            graph.on_dark_panel(),
            vec![(Channel::Memory, "Memory", "settings-memory", usage)],
        )
    } else {
        let mix = preview.0.borrow();
        let source = mix
            .inventory
            .cpu
            .plot(data, f, prefs, mix.shown_id.as_deref());
        cpu_name = source.title;
        let mut readings = vec![
            (
                Channel::Cpu,
                cpu_name.as_str(),
                "settings-cpu",
                source.usage,
            ),
            (Channel::Kernel, "Kernel", "settings-kernel", source.kernel),
        ];
        let (graph, temperature) = (source.graph, source.temperature);
        if let Some(value) = temperature {
            readings.push((
                Channel::Thermals,
                "Temperature",
                "settings-temperature",
                value,
            ));
        }
        (Channel::Cpu, graph.on_dark_panel(), readings)
    };
    let graph = if prefs.motion == Motion::Off {
        graph.still()
    } else {
        graph
    };
    let mut title = row().with_gap(7.);
    for (i, (channel, name, id, reading)) in series.into_iter().enumerate() {
        let label = format!("{}  {}", f.tr(name), f.tr(&reading));
        let tip = match device {
            Some(d) if id == "settings-npu" => format!("{} · {} · {label}", d.name, d.subtitle),
            Some(d) => format!("{} · {label}", d.name),
            None => preview
                .0
                .borrow()
                .sensor_name()
                .map_or_else(|| label.clone(), |name| format!("{name} · {label}")),
        };
        let text = if id == "settings-temperature" {
            f.tr(&reading)
        } else {
            &label
        };
        let size = if compact && events.is_some() {
            11.5
        } else {
            reading_size
        };
        title = title
            .add(trace_key(
                color(channel),
                if prefs.dashed_overlay() { i } else { 0 },
            ))
            .add(Box::new(
                readout(f, prefs, text, size)
                    .with_name(id)
                    .with_color(color(channel))
                    .with_tooltip(tip),
            ));
    }
    let graph: View = if let (Some(d), Some(events)) = (device, events) {
        let unit = if matches!(d.id, SeriesId::DiskRead(_)) {
            "IOPS"
        } else {
            "Packets/s"
        };
        let tip = events
            .labels
            .iter()
            .zip(&events.values)
            .map(|(name, value)| format!("{}  {}", f.tr(name), f.tr(value)))
            .collect::<Vec<_>>()
            .join(" · ");
        title = title.add(Box::new(
            label(f, format!("  {}", f.tr(unit)), 12.)
                .with_name("settings-event-unit")
                .with_color(v.text_color)
                .with_tooltip(tip),
        ));
        if !compact {
            for (i, value) in events.values.iter().enumerate() {
                let ink = color(d.traces[i].1);
                let reading = if value == "Unavailable" { "—" } else { value };
                title = title
                    .add(trace_key(ink, if prefs.dashed_overlay() { i } else { 0 }))
                    .add(Box::new(
                        readout(f, prefs, reading, 13.)
                            .with_color(ink)
                            .with_tooltip(format!("{}  {}", f.tr(events.labels[i]), f.tr(value))),
                    ));
            }
        }
        let bytes = graph
            .link_cursor(cursor, 0, None, None)
            .with_name("settings-byte-plot");
        let rates = events
            .graph
            .on_dark_panel()
            .with_name(format!("settings-{}", events.plot_id));
        let rates = if prefs.motion == Motion::Off {
            rates.still()
        } else {
            rates
        };
        let charts = row()
            .with_gap(10.)
            .with_v_anchor(VAnchor::STRETCH)
            .add_flex(Box::new(bytes), 1.)
            .add_flex(Box::new(rates), 1.);
        Box::new(charts.with_name("settings-preview-graph"))
    } else {
        Box::new(graph.with_name("settings-preview-graph"))
    };
    let content = Box::new(if separate {
        column()
            .with_gap(2.)
            .add(Box::new(title))
            .add_flex(graph, 1.)
            .add(history())
    } else {
        column()
            .with_gap(6.)
            .add(Box::new(title.add_flex(history(), 1.)))
            .add_flex(graph, 1.)
    });
    faded(preview, content, color(accent), separate)
}

fn faded(preview: Preview, content: View, accent: agg_gui::Color, separate: bool) -> View {
    // Fade the border with its graph so the accent never pops at the
    // handoff. Keep a dark surface underneath, even in the light theme.
    let base = Container::new()
        .with_h_anchor(HAnchor::STRETCH)
        .with_v_anchor(VAnchor::STRETCH)
        .with_corner_radius(10.)
        .with_background(crate::theme::visuals(true).window_fill);
    let card = Box::new(
        instrument_frame(accent, crate::theme::visuals(true).window_fill)
            .with_inner_padding(agg_gui::Insets::symmetric(
                12.,
                if separate { 5. } else { 12. },
            ))
            .with_v_anchor(VAnchor::STRETCH)
            .add(content),
    );
    let fade = agg_gui::widgets::Opacity::from_fn(move || preview.0.borrow().opacity(), card)
        .with_h_anchor(HAnchor::STRETCH)
        .with_v_anchor(VAnchor::STRETCH);
    Box::new(
        agg_gui::Stack::new()
            .with_h_anchor(HAnchor::STRETCH)
            .with_v_anchor(VAnchor::STRETCH)
            .add(Box::new(base))
            .add(Box::new(fade)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use agg_gui::clock;
    use std::time::Duration;

    #[test]
    fn resource_fade_gives_both_graphs_equal_time_and_reverses_without_a_jump() {
        let _clock = clock::scoped_virtual(None);
        let mut mix = Mix::default();
        let mode = Motion::Fps60;
        let tick = |m: &mut Mix, millis| {
            clock::advance(Duration::from_millis(millis));
            m.advance([true; CHOICES.len()], mode);
        };
        mix.choose(Plot::Memory, mode);
        tick(&mut mix, 50);
        assert!(mix.shown == Plot::Cpu && (0.45..0.6).contains(&mix.opacity()));
        let before = mix.opacity();
        mix.choose(Plot::Cpu, mode);
        tick(&mut mix, 0);
        assert!((mix.opacity() - before).abs() < 1e-6);
        tick(&mut mix, 60);
        assert_eq!(mix.opacity(), 1.);
        mix.choose(Plot::Memory, mode);
        tick(&mut mix, 100);
        assert!(mix.shown == Plot::Cpu && mix.opacity() < 0.02);
        tick(&mut mix, 50);
        assert!(mix.shown == Plot::Memory && (0.3..0.5).contains(&mix.opacity()));
        tick(&mut mix, 60);
        assert_eq!(mix.opacity(), 1.);
    }
}
