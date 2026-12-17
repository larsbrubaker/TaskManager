//! A persistent device list with live thumbnails and a detail pane. The two
//! scroll views outlive the sampling rebuilds, keeping the user's position.

mod accelerator;
mod cards;
pub(super) mod cpu;
pub(super) mod demand;
mod energy;
pub(crate) use energy::Rankings as EnergyRankings;
pub(super) mod gpu;
mod header;
pub(super) mod load;
pub(super) mod memory;
pub(super) mod neural;
pub(super) mod paging;
mod stats;
mod thermals;
pub(super) mod transfer;
use super::{
    devices::{devices, Device},
    *,
};
use crate::state::CpuMode as Mode;
use crate::telemetry::CpuInfo;
use crate::ui::instruments::{Display, LinkedCursor, TraceGraph};
use crate::{SeriesId as Id, TelemetryState};
use agg_gui::{LabelAlign, Rebuilder, ScrollView, SizedBox};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

pub(in crate::ui::pages) struct DevicePlot {
    pub title: &'static str,
    pub name: &'static str,
    pub channel: Channel,
    pub graph: TraceGraph,
    pub reading: String,
}

// Keep animation clocks and offsets for this visit, never widgets, samples
// or AppState callbacks. Selecting another device starts a fresh detail pane.
#[derive(Default)]
pub(crate) struct Presentation {
    slide: Rc<RefCell<navigation::Slide>>,
    detail: RefCell<Option<Rc<Pane>>>,
    fade: navigation::Reveal,
}

struct Pane {
    version: u64,
    views: cpu::Views,
    transfer: transfer::Views,
    offset: Rc<Cell<f64>>,
}

impl Presentation {
    pub(crate) fn device_changed(&self) {
        self.slide.borrow_mut().changed();
    }
    fn pane(&self, state: &AppState) -> (Rc<Pane>, bool) {
        let mut slot = self.detail.borrow_mut();
        let version = state.device_version();
        if let Some(current) = slot.as_ref().filter(|p| p.version == version) {
            return (current.clone(), false);
        }
        let changed = slot.is_some();
        let pane = Rc::new(Pane {
            version,
            views: cpu::Views::default(),
            transfer: transfer::Views::default(),
            offset: Rc::default(),
        });
        *slot = Some(pane.clone());
        (pane, changed)
    }
}

pub fn build(state: &AppState, fonts: &Fonts) -> View {
    use cards::STEP;
    let slide = state.browse().performance.slide.clone();
    let viewport = slide.clone();
    let list = cards::list(state, fonts, slide);
    let (key, state, fonts) = (state.clone(), state.clone(), fonts.clone());
    let right = Rebuilder::new(
        move || key.device_version(),
        move || {
            let visit = state.browse();
            let presentation = &visit.performance;
            let (pane, changed) = presentation.pane(&state);
            let input = presentation.slide.borrow_mut().detail_start();
            let mut detail_view = live_detail(&state, &fonts, pane.clone());
            if state.device() == Id::SystemPower {
                let ranking = visit
                    .energy_motion
                    .get_or_init(|| energy::Rankings::new(&state));
                detail_view = energy::with_rankings(detail_view, &state, &fonts, ranking);
            }
            // Keep the newest sample and its hover target clear of the thumb.
            let content = Box::new(
                vertical_scroll(detail_view)
                    .with_offset_cell(pane.offset.clone())
                    .with_bar_visibility(agg_gui::ScrollBarVisibility::AlwaysVisible),
            ) as View;
            let prefs = state.clone();
            presentation
                .fade
                .wrap_live(changed, move || prefs.settings().motion, content, input)
        },
    )
    .with_h_anchor(HAnchor::STRETCH)
    .with_v_anchor(VAnchor::STRETCH);
    Box::new(
        row()
            .with_padding(12.)
            .with_gap(16.)
            .with_v_anchor(VAnchor::STRETCH)
            .add(Box::new(
                SizedBox::new()
                    .with_width(218.)
                    .with_v_anchor(VAnchor::STRETCH)
                    .with_child(navigation::scrolling(list, viewport, STEP)),
            ))
            .add_flex(Box::new(right), 1.),
    )
}

fn selected<'a>(state: &AppState, all: &'a [Device]) -> &'a Device {
    let id = state.device();
    all.iter().find(|d| d.id == id).unwrap_or(&all[0])
}

pub(super) fn scroll(child: View) -> View {
    Box::new(vertical_scroll(child))
}

pub(super) fn vertical_scroll(child: View) -> ScrollView {
    ScrollView::new(child)
        .horizontal(false)
        .vertical(true)
        .with_h_anchor(HAnchor::STRETCH)
        .with_v_anchor(VAnchor::STRETCH)
}

fn live_detail(state: &AppState, fonts: &Fonts, pane: Rc<Pane>) -> View {
    let cursor = LinkedCursor::default();
    let plots = pane.clone();
    let current = Rc::new(RefCell::new(Vec::<Device>::new()));
    let cache = current.clone();
    let last = Cell::new(None);
    let controls_version = Cell::new(0u64);
    let shape = RefCell::new(None);
    let (key, state, fonts) = (state.clone(), state.clone(), fonts.clone());
    Box::new(
        Rebuilder::new(
            revision_of(move || {
                let data = key.telemetry();
                let sample = (
                    key.settings_version(),
                    data.as_ref().map(|t| t.generation()),
                );
                if last.replace(Some(sample)) != Some(sample) {
                    let all = data
                        .as_ref()
                        .and_then(|t| t.latest().map(|s| devices(t, s, key.settings())))
                        .unwrap_or_default();
                    let controls = data.as_ref().filter(|_| !all.is_empty()).and_then(|t| {
                        let d = selected(&key, &all);
                        stable_controls(d).then(|| {
                            (
                                d.id.clone(),
                                d.subtitle.clone(),
                                t.machine().cpu.core_classes.len() > 1,
                                t.machine().cpu.numa_count() > 1,
                                transfer::Views::choices(t, d)
                                    .into_iter()
                                    .map(|c| c.0)
                                    .collect::<Vec<_>>(),
                            )
                        })
                    });
                    if controls.is_none() || *shape.borrow() != controls {
                        controls_version.set(controls_version.get().wrapping_add(1));
                        shape.replace(controls);
                    }
                    cache.replace(all);
                }
                let device = key.device();
                let height = if matches!(
                    device,
                    Id::SystemPower
                        | Id::Hotspot
                        | Id::Sensor(_)
                        | Id::DiskRead(_)
                        | Id::NetRx(_)
                        | Id::MemoryUsed
                        | Id::CpuTotal
                        | Id::GpuUtil(_)
                        | Id::NpuActive(_)
                ) {
                    agg_gui::widget::current_viewport().height.round() as u64
                } else {
                    0
                };
                (
                    key.device_version(),
                    height > 0 && transfer::narrow(),
                    matches!(device, Id::GpuUtil(_) | Id::NpuActive(_) | Id::SystemPower)
                        .then(|| accelerator::width(&key)),
                    pane.transfer.metric.get(),
                    key.settings_version(),
                    (device == Id::CpuTotal).then(|| {
                        let mode = data.as_ref().map_or(key.cpu_mode(), |t| cpu::mode(&key, t));
                        (
                            mode,
                            (mode == Mode::Logical).then(|| cpu::column_limit(&key)),
                            cpu::column_limit(&key) < 5,
                        )
                    }),
                    controls_version.get(),
                    height,
                )
            }),
            move || {
                if let Some(data) = state.telemetry() {
                    if !current.borrow().is_empty() {
                        return detail(&state, &data, &fonts, &current, &plots, &cursor);
                    }
                }
                Box::new(label(&fonts, fonts.tr("Waiting for data…"), 14.))
            },
        )
        .with_h_anchor(HAnchor::STRETCH),
    )
}

fn line(fonts: &Fonts, text: &str, size: f64, color: Color) -> View {
    Box::new(
        label(fonts, text, size)
            .with_color(color)
            .with_h_anchor(HAnchor::STRETCH)
            .with_ellipsis_if_clipped(true)
            .with_tooltip(text),
    )
}
pub(super) fn fixed(height: f64, child: View) -> View {
    Box::new(
        SizedBox::new()
            .with_height(height)
            .with_h_anchor(HAnchor::STRETCH)
            .with_child(child),
    )
}

fn device_name<'a>(fonts: &Fonts, d: &'a Device) -> &'a str {
    match d.id {
        Id::MemoryUsed | Id::SystemPower | Id::Hotspot | Id::Sensor(_) => fonts.tr(&d.name),
        _ => &d.name,
    }
}
fn device_subtitle<'a>(fonts: &Fonts, d: &'a Device) -> &'a str {
    match d.id {
        Id::CpuTotal | Id::MemoryUsed | Id::SystemPower | Id::Hotspot | Id::Sensor(_) => {
            fonts.tr(&d.subtitle)
        }
        Id::DiskRead(_) if d.subtitle == "Virtual disk" => fonts.tr(&d.subtitle),
        _ => &d.subtitle,
    }
}

// A peak across two directions requires both samples. When only one
// arrives, identify it explicitly and leave the other direction empty.
fn device_value(fonts: &Fonts, d: &Device, compact: bool) -> String {
    if let Some(n) = d.inventory_cores {
        return format!("{n} {}", fonts.tr(if n == 1 { "core" } else { "cores" }));
    }
    if let Some([rx, tx]) = d.link {
        if rx.level.is_value() != tx.level.is_value() {
            let (name, rate) = &d.stats[usize::from(tx.level.is_value())];
            return if compact {
                rate.clone()
            } else {
                format!("{} · {rate}", fonts.tr(name))
            };
        }
    }
    fonts.tr(&d.value).to_owned()
}

fn stable_controls(d: &Device) -> bool {
    matches!(d.id, Id::CpuTotal | Id::DiskRead(_) | Id::NetRx(_))
}

fn stack(d: &Device) -> FlexColumn {
    FlexColumn::new().with_h_anchor(HAnchor::STRETCH).with_gap(
        if matches!(d.id, Id::DiskRead(_) | Id::NetRx(_)) && transfer::compact() {
            4.
        } else if d.id == Id::MemoryUsed {
            8.
        } else {
            10.
        },
    )
}

fn heading(
    mut body: FlexColumn,
    state: &AppState,
    data: &TelemetryState,
    fonts: &Fonts,
    d: &Device,
) -> FlexColumn {
    let heading = header::title(fonts, state.settings(), d);
    body = body.add(heading);
    // The two directional meters already show utilization. A third bar
    // would measure the same traffic against the adaptive chart scale.
    if d.link.is_none() && d.inventory_cores.is_none() {
        body = body.add(Box::new(
            Display::meter(d.channel, d.level, false)
                .with_resource_colors(state.settings().colored)
                .with_sample_transition(
                    d.previous_level(data),
                    state.settings().motion,
                    data.sampled_at,
                )
                .with_name("performance-meter")
                .with_tooltip(d.meter_scale(fonts)),
        ));
    }
    body
}

// The title and charts change each tick. Keep the intervening controls
// mounted until the device, available metrics or selected tab changes.
fn live_part(
    state: &AppState,
    fonts: &Fonts,
    current: &Rc<RefCell<Vec<Device>>>,
    render: impl Fn(&AppState, &TelemetryState, &Fonts, &Device) -> View + 'static,
) -> View {
    let (key, state, fonts, current) =
        (state.clone(), state.clone(), fonts.clone(), current.clone());
    Box::new(
        Rebuilder::new(
            move || key.telemetry().map_or(0, |t| t.generation()),
            move || {
                let Some(data) = state.telemetry() else {
                    return Box::new(agg_gui::Spacer::new()) as View;
                };
                render(&state, &data, &fonts, selected(&state, &current.borrow()))
            },
        )
        .with_h_anchor(HAnchor::STRETCH),
    )
}

fn detail(
    state: &AppState,
    data: &TelemetryState,
    fonts: &Fonts,
    current: &Rc<RefCell<Vec<Device>>>,
    pane: &Rc<Pane>,
    cursor: &LinkedCursor,
) -> View {
    let views = &pane.views;
    let all = current.borrow();
    let d = selected(state, &all);
    let mut body = stack(d).with_padding(6.);
    if d.id == Id::SystemPower {
        return energy::detail(
            body.add(header::title(fonts, state.settings(), d)),
            state,
            data,
            fonts,
            d,
            cursor,
        );
    }
    if stable_controls(d) {
        body = body.add(live_part(state, fonts, current, |s, t, f, d| {
            Box::new(heading(stack(d), s, t, f, d))
        }));
    } else {
        body = heading(body, state, data, fonts, d);
    }
    if matches!(&d.id, Id::Hotspot | Id::Sensor(_)) {
        return thermals::detail(body, state, data, fonts, d, &all);
    }
    let cpu = d.id == Id::CpuTotal;
    let selection = cpu::mode(state, data);
    let classes = &data.machine().cpu.core_classes;

    let mut subtitle = header::flow();
    if d.id != Id::MemoryUsed {
        let text = device_subtitle(fonts, d);
        // GPU name and time range both stretch. Each must fit half of
        // the row before they can share it.
        let narrow_disk = matches!(d.id, Id::DiskRead(_)) && transfer::narrow();
        let minimum = if matches!(d.id, Id::GpuUtil(_)) {
            header::WINDOW_WIDTH
        } else if narrow_disk {
            124.
        } else if matches!(d.id, Id::NetRx(_)) && transfer::narrow() {
            140.
        } else if cpu {
            74.
        } else {
            178.
        };
        subtitle.add_child(Box::new(
            label(fonts, text, if narrow_disk { 13. } else { 15. })
                .with_min_size(agg_gui::Size::new(minimum, 0.))
                .with_h_anchor(HAnchor::STRETCH)
                .with_name("performance-subtitle")
                .with_tooltip(text)
                .with_ellipsis_if_clipped(true),
        ));
    }
    if cpu {
        let nodes = data.machine().cpu.numa_count();
        subtitle.add_child(cpu::controls(
            fonts,
            state,
            selection,
            classes.len() > 1,
            nodes > 1,
            views.tabs.clone(),
            state.settings().motion,
        ));
    }
    if matches!(d.id, Id::NetRx(_)) {
        let open = state.clone();
        subtitle.add_child(Box::new(
            agg_gui::Button::new(fonts.tr("Connections"), fonts.ui.clone())
                .with_subtle()
                .with_outlined()
                .with_margin(agg_gui::Insets::from_sides(8., 0., 0., 0.))
                .with_name("connection-details")
                .on_click(move || open.set_page(crate::Page::Connections)),
        ));
    }
    if let Some(tabs) = pane.transfer.controls(data, fonts, state.settings(), d) {
        subtitle.add_child(tabs);
    }
    if matches!(d.id, Id::GpuUtil(_)) {
        subtitle.add_child(header::window(fonts, d, state.settings(), "gpu-window"));
    }
    let subtitle: View = if d.id == Id::MemoryUsed {
        memory::header(d, fonts, &data.machine().memory, state.settings())
    } else {
        Box::new(subtitle)
    };
    body = body.add(subtitle);
    if stable_controls(d) {
        let (pane, cursor) = (pane.clone(), cursor.clone());
        return Box::new(
            body.add(live_part(state, fonts, current, move |s, t, f, d| {
                charts(stack(d), s, t, f, d, &pane, &cursor)
            })),
        );
    }
    charts(body, state, data, fonts, d, pane, cursor)
}

fn charts(
    mut body: FlexColumn,
    state: &AppState,
    data: &TelemetryState,
    fonts: &Fonts,
    d: &Device,
    pane: &Pane,
    cursor: &LinkedCursor,
) -> View {
    let views = &pane.views;
    let cpu = d.id == Id::CpuTotal;
    if let Some(cores) = d.inventory_cores {
        let power = neural::power_plot(data, fonts, state.settings(), cursor);
        let (pitch, height) = accelerator::inventory(state, d, cores, power.is_some());
        if let Some(grid) = neural::core_grid(fonts, state.settings(), cores, pitch) {
            body = body.add(grid);
        }
        if let Some(plot) = power {
            body = body.add(neural::power_chart(fonts, state.settings(), plot, height));
        }
        body = body.add(Box::new(
            label(fonts, fonts.tr("Activity data unavailable"), 14.)
                .with_dim(true)
                .with_name("npu-inventory-note"),
        ));
        if d.stats.is_empty() {
            return Box::new(body);
        }
        return stats::grid(body, state, data, fonts, d, &d.stats);
    }
    if matches!(d.id, Id::DiskRead(_) | Id::NetRx(_)) {
        body = body.add(transfer::charts(
            data,
            fonts,
            state.settings(),
            d,
            cursor,
            &pane.transfer,
        ));
    } else if let Id::GpuUtil(id) = &d.id {
        let overview = gpu::plots(data, fonts, state.settings(), d, id, cursor);
        let engines = engine_series(data, id);
        let (height, engine_height) = accelerator::gpu(state, d, overview.len(), engines.len());
        body = body.add(gpu::overview(fonts, state.settings(), overview, height));
        for row in gpu_engines(state, fonts, data, &engines, cursor, engine_height) {
            body = body.add(row);
        }
    } else if cpu {
        body = body.add(views.panel(state, data, fonts, d, cursor));
    } else if d.id == Id::MemoryUsed {
        let style = state.settings();
        let activity = paging::charts(data, fonts, style, cursor);
        let height = memory::plot_height(data, activity.as_ref().map_or(0, |(_, rows)| *rows));
        let graph = d
            .graph(data, style)
            .inspect(fonts, &data.timeline, data.history().get(&d.id))
            .link_cursor(cursor, 0, None, None)
            .with_name("memory-plot");
        body = body.add(fixed(height, Box::new(graph)));
        if let Some(summary) = memory::summary(d, fonts, style) {
            body = body.add(summary);
        }
        if let Some((activity, _)) = activity {
            body = body.add(activity);
        }
        if let Some(plot) = pressure::chart(data, fonts, style, cursor) {
            body = body.add(plot);
        }
        for comparison in memory::Comparison::ALL {
            if let Some(plot) = comparison.chart(data, fonts, style, cursor) {
                body = body.add(plot);
            }
        }
    } else {
        let mut legend = header::flow();
        for (_, c, name) in &d.traces {
            legend.add_child(Box::new(
                label(fonts, fonts.tr(name), 13.)
                    .with_margin(agg_gui::Insets::symmetric(4., 0.))
                    .with_color(ink(*c)),
            ));
        }
        legend.add_child(header::window(
            fonts,
            d,
            state.settings(),
            "performance-window",
        ));
        body = body.add(Box::new(legend));
        let graph = if matches!(d.id, Id::NpuActive(_)) {
            d.npu_graph(data, state.settings(), fonts, cursor)
                .with_name("npu-active-plot")
        } else {
            d.graph(data, state.settings())
        };
        let neural = matches!(d.id, Id::NpuActive(_));
        let power = neural
            .then(|| neural::power_plot(data, fonts, state.settings(), cursor))
            .flatten();
        let height = if neural {
            accelerator::neural(state, d)
        } else {
            262.
        };
        if let Some(plot) = power {
            let extra = ((height - 318.) / 2.).floor().max(0.);
            body = body
                .add(fixed(
                    160. + extra,
                    Box::new(graph.percent_above_counts(fonts)),
                ))
                .add(neural::power_chart(
                    fonts,
                    state.settings(),
                    plot,
                    148. + extra,
                ));
        } else {
            body = body.add(fixed(height.max(262.), Box::new(graph)));
        }
    }
    let stats = if matches!(d.id, Id::DiskRead(_) | Id::NetRx(_)) {
        &d.stats[2..]
    } else {
        d.stats.as_slice()
    };
    if let Some([rx, tx]) = d.link {
        use crate::fonts::fa;
        let mut meters = agg_gui::widgets::WeightedWrapRow::new(254., 63., 7.);
        // The two transfer rates move into the capacity meters.
        let rates = &d.stats[..2];
        for ((name, rate), (arrow, id, direction, channel)) in rates.iter().zip([
            (fa::ARROW_DOWN, "link-receive", rx, Channel::Network),
            (fa::ARROW_UP, "link-send", tx, Channel::Thermals),
        ]) {
            let speed = crate::format::format_link_speed(direction.speed);
            let usage = super::devices::link_percent(direction.level);
            let value = format!("{speed}  ·  {}", fonts.tr(&usage));
            let caption = if direction.level.is_value() {
                fonts.tr(rate)
            } else {
                // The right side already describes the missing reading.
                fonts.tr(name)
            };
            let title = row()
                .with_gap(6.)
                .add(Box::new(
                    label(fonts, arrow.to_string(), 12.)
                        .with_color(ink(channel))
                        .with_tooltip(fonts.tr(name)),
                ))
                .add_flex(
                    Box::new(
                        label(fonts, caption, 13.)
                            .with_name(format!("{id}-rate"))
                            .with_h_anchor(HAnchor::STRETCH)
                            .with_ellipsis_if_clipped(true)
                            .with_tooltip(caption),
                    ),
                    1.,
                )
                .add(Box::new(
                    readout(fonts, state.settings(), value, 13.)
                        .with_color(ink(channel))
                        .with_name(id),
                ));
            let bar = Display::meter(channel, direction.level, false)
                .with_resource_colors(state.settings().colored)
                .with_sample_transition(
                    direction.previous,
                    state.settings().motion,
                    data.sampled_at,
                );
            meters.push(
                card(
                    column()
                        .with_gap(5.)
                        .add(Box::new(title))
                        .add(Box::new(bar)),
                ),
                1.,
            );
        }
        body = body.add(Box::new(meters));
    }
    stats::grid(body, state, data, fonts, d, stats)
}

pub(super) struct EnginePlot<'a> {
    pub history: &'a crate::History,
    pub title: &'static str,
    pub widget: String,
    pub channel: Channel,
    pub media: bool,
}

// Keep each observed engine in place through gaps in the driver readings.
pub(super) fn engine_series<'a>(data: &'a TelemetryState, id: &str) -> Vec<EnginePlot<'a>> {
    use crate::telemetry::EngineClass;
    let mut plots = Vec::new();
    for key in data.history().ids() {
        let (title, widget, ch) = match key {
            Id::GpuRenderer(g) if g == id => ("Renderer", "gpu-renderer".into(), Channel::Gpu),
            Id::GpuTiler(g) if g == id => ("Tiler", "gpu-tiler".into(), Channel::Npu),
            Id::GpuQueue(g, kind) if g == id => (
                kind.label(),
                format!("gpu-{kind:?}"),
                match kind {
                    EngineClass::Graphics => Channel::Gpu,
                    EngineClass::Compute => Channel::Npu,
                    EngineClass::Copy => Channel::Disk,
                    EngineClass::Decode => Channel::Network,
                    EngineClass::Encode => Channel::Cpu,
                    EngineClass::Video => Channel::Memory,
                    EngineClass::Other => Channel::Energy,
                },
            ),
            _ => continue,
        };
        if let Some(history) = data.history().get(key) {
            plots.push(EnginePlot {
                history,
                title,
                widget,
                channel: ch,
                media: matches!(key,Id::GpuQueue(_,kind) if kind.is_media()),
            });
        }
    }
    plots
}

fn gpu_engines(
    state: &AppState,
    fonts: &Fonts,
    data: &TelemetryState,
    plots: &[EnginePlot<'_>],
    cursor: &LinkedCursor,
    height: f64,
) -> Vec<View> {
    let mut panel = 3;
    plots
        .chunks(2)
        .map(|pair| {
            let mut charts =
                agg_gui::widgets::WeightedWrapRow::new(accelerator::ENGINE_WIDTH, height, 10.);
            for &EnginePlot {
                history,
                title,
                ref widget,
                channel: ch,
                ..
            } in pair
            {
                let value = percent(history.latest().unwrap_or_default());
                let heading = row()
                    .add_flex(
                        Box::new(
                            label(fonts, fonts.tr(title), 14.)
                                .with_name(format!("{widget}-caption"))
                                .with_h_anchor(HAnchor::STRETCH)
                                .with_ellipsis_if_clipped(true)
                                .with_tooltip(fonts.tr(title)),
                        ),
                        1.,
                    )
                    .add(Box::new(
                        readout(fonts, state.settings(), fonts.tr(&value), 14.)
                            .with_color(ink(ch))
                            .with_name(widget.as_str()),
                    ));
                let graph = TraceGraph::new(ch)
                    .styled(state.settings())
                    .sampled(data.sampled_at)
                    .with_trace(ch, Some(history), 100.)
                    .inspect(fonts, &data.timeline, Some(history))
                    .link_cursor(cursor, panel, Some(Box::new(percent)), None)
                    .with_name(format!("{widget}-plot"));
                panel += 1;
                charts.push(
                    Box::new(
                        column()
                            .with_gap(5.)
                            .add(Box::new(heading))
                            .add_flex(Box::new(graph), 1.),
                    ),
                    1.,
                );
            }
            Box::new(charts) as View
        })
        .collect()
}

/// Stable IDs and screenshot names for every device the user can select.
pub fn device_choices(state: &AppState) -> Vec<(crate::SeriesId, String)> {
    let Some(data) = state.telemetry() else {
        return vec![];
    };
    let Some(snapshot) = data.latest() else {
        return vec![];
    };
    devices(&data, snapshot, state.settings())
        .into_iter()
        .map(|d| {
            let key = d.key();
            (d.id, key)
        })
        .collect()
}
