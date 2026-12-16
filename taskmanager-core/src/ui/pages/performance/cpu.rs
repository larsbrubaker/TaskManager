//! CPU view selection and topology plots shared with Processor.
use super::*;
use crate::{settings::Settings, History};

pub(in crate::ui::pages) fn cache_detail(
    cpu: &CpuInfo,
    name: &str,
    fonts: &Fonts,
) -> Option<String> {
    let (groups, total) = match name {
        "L1 cache" => (&cpu.l1_groups, cpu.l1),
        "L2 cache" => (&cpu.l2_groups, cpu.l2),
        _ => return None,
    };
    if !total.is_value() || crate::telemetry::CacheGroup::total(groups) != total {
        return None;
    }
    Some(
        groups
            .iter()
            .map(|g| {
                format!(
                    "{}  {} × {}",
                    fonts.tr(&g.class),
                    g.count,
                    crate::format::format_bytes(g.bytes)
                )
            })
            .collect::<Vec<_>>()
            .join(" · "),
    )
}

pub(in crate::ui::pages) fn policy(cpu: &CpuInfo) -> Vec<(&'static str, String)> {
    [
        ("Frequency driver", &cpu.frequency_driver),
        ("Governor", &cpu.governor),
        ("Power preference", &cpu.power_preference),
    ]
    .into_iter()
    .filter_map(|(name, value)| Some((name, value.value()?.clone())))
    .collect()
}

pub(super) fn mode(state: &AppState, data: &TelemetryState) -> Mode {
    match state.cpu_mode() {
        Mode::Logical if data.latest().is_none_or(|s| s.cpu.per_cpu.is_empty()) => Mode::Overall,
        Mode::Classes if data.machine().cpu.core_classes.len() < 2 => Mode::Overall,
        Mode::Numa if data.machine().cpu.numa_count() < 2 => Mode::Overall,
        mode => mode,
    }
}

pub(super) fn controls(
    fonts: &Fonts,
    state: &AppState,
    selection: Mode,
    classes: bool,
    numa: bool,
    tabs: Rc<std::cell::RefCell<navigation::TabSlide>>,
    motion: crate::settings::Motion,
) -> View {
    let mut group = agg_gui::FlexRow::new().with_gap(3.);
    let mut active = 0;
    for (mode, name, id) in [
        (Mode::Overall, "Overall", "cpu-overall"),
        (Mode::Classes, "Core classes", "cpu-classes"),
        (Mode::Logical, "Logical CPUs", "cpu-mode"),
        (Mode::Numa, "NUMA", "cpu-numa"),
    ] {
        if (mode == Mode::Classes && !classes) || (mode == Mode::Numa && !numa) {
            continue;
        }
        let click = state.clone();
        let slide = tabs.clone();
        if selection == mode {
            active = group.children().len();
        }
        group = group.add(Box::new(
            agg_gui::Button::new(fonts.tr(name), fonts.ui.clone())
                .with_font_size(12.)
                .with_ghost()
                .with_active_fn(|| false)
                .with_name(id)
                .on_click(move || {
                    let next = if click.cpu_mode() == mode {
                        Mode::Overall
                    } else {
                        mode
                    };
                    if click.cpu_mode() != next {
                        click.set_cpu_mode(next);
                        slide.borrow_mut().changed();
                    }
                    agg_gui::animation::request_draw();
                }),
        ));
    }
    navigation::tabs(group, active, tabs, motion, "cpu-view-marker")
}

/// A group average needs all its members, even when a core reports zero.
/// Preserve absolute sample numbers so compressed buckets stay aligned with
/// the per-core plots after the visible window fills.
pub(in crate::ui::pages) fn mean(
    data: &TelemetryState,
    indices: &[usize],
    style: Settings,
    series: fn(usize) -> Id,
) -> History {
    let width = if style.compress {
        style.columns() * 4
    } else {
        style.columns() + 1
    };
    let source: Vec<_> = indices
        .iter()
        .map(|&i| data.history().get(&series(i)))
        .collect();
    let mut history = History::new(width);
    let total = data.history().samples_recorded();
    let n = total.min(width as u64) as usize;
    history.pad_unavailable(total - n as u64);
    for age in (0..n).rev() {
        let sum: Option<f64> = source
            .iter()
            .map(|h| {
                h.and_then(|h| h.iter().rev().nth(age))
                    .and_then(Reading::into_value)
                    .filter(|v| v.is_finite())
                    .map(f64::from)
            })
            .sum();
        history.push(
            sum.filter(|_| !indices.is_empty())
                .map(|v| (v / indices.len() as f64) as f32)
                .into(),
        );
    }
    history
}

const LOAD_HEIGHT: f64 = 193.;
const SECONDARY_HEIGHT: f64 = 117.;
// Keep the shared plot area divisible into two, three or five rows
// including gaps, so snapping to pixels never shifts the stats below.
const STACK_HEIGHT: f64 = 350.;
const QUEUE_HEIGHT: f64 = 94.;
const AVERAGE_HEIGHT: f64 = 104.;
const SOLO_HEIGHT: f64 = 262.;
const PLOT_GAP: f64 = 10.;

// Keep the tab position and chart transition with the mounted CPU pane.
// Samples can replace the plots without remounting the scroll view.
#[derive(Default)]
pub(super) struct Views {
    pub tabs: Rc<std::cell::RefCell<navigation::TabSlide>>,
    shown: Cell<Option<Mode>>,
    fade: navigation::Reveal,
}

impl Views {
    pub(super) fn panel(
        &self,
        state: &AppState,
        data: &TelemetryState,
        fonts: &Fonts,
        d: &Device,
        cursor: &LinkedCursor,
    ) -> View {
        let selection = mode(state, data);
        let limit = column_limit(state);
        let compact = limit < 5;
        let style = state.settings();
        let classes = &data.machine().cpu.core_classes;
        let mut body = FlexColumn::new()
            .with_h_anchor(HAnchor::STRETCH)
            .with_gap(PLOT_GAP);
        if matches!(selection, Mode::Classes | Mode::Numa) {
            let nodes;
            let groups = if selection == Mode::Numa {
                nodes = data.machine().cpu.numa_groups();
                nodes
                    .iter()
                    .map(|(node, cpus)| {
                        (
                            format!("{} {node}", fonts.tr("Node")),
                            format!("numa-rate-{node}"),
                            cpus.as_slice(),
                        )
                    })
                    .collect()
            } else {
                classes
                    .iter()
                    .enumerate()
                    .map(|(i, class)| {
                        (
                            fonts.tr(&class.name).to_string(),
                            format!("class-rate-{i}"),
                            class.logical_indices.as_slice(),
                        )
                    })
                    .collect()
            };
            body = charts(body, data, fonts, style, groups, cursor, compact);
        } else if selection == Mode::Logical {
            let count = data.latest().map_or(0, |s| s.cpu.per_cpu.len());
            body = logical(body, data, fonts, style, count, limit, cursor);
            if count == 0 {
                body = body.add(line(
                    fonts,
                    fonts.tr("Logical processor data unavailable"),
                    14.,
                    crate::theme::caption_color(&current_visuals()),
                ));
            }
        } else {
            let graph = d.graph(data, style).percent_axes(fonts, false).inspect(
                fonts,
                &data.timeline,
                data.history().get(&d.id),
            );
            body = body.add(Grid::new(cursor, fonts, style, data).legend(compact));
            let both = demand::available(data) && load::available(data);
            let queue = demand::chart(
                data,
                fonts,
                style,
                cursor,
                if both { QUEUE_HEIGHT } else { SECONDARY_HEIGHT },
            );
            let averages = load::chart(
                data,
                fonts,
                style,
                cursor,
                if both {
                    AVERAGE_HEIGHT
                } else {
                    SECONDARY_HEIGHT
                },
            );
            if queue.is_some() || averages.is_some() {
                let height = if both {
                    STACK_HEIGHT - QUEUE_HEIGHT - AVERAGE_HEIGHT - 2. * PLOT_GAP
                } else {
                    LOAD_HEIGHT
                };
                let graph = graph
                    .percent_above_counts(fonts)
                    .link_cursor(cursor, 0, None, None)
                    .with_name("cpu-load-plot");
                body = body.add(fixed(expand(height), Box::new(graph)));
                for plot in queue.into_iter().chain(averages) {
                    body = body.add(plot);
                }
            } else {
                body = body.add(fixed(expand(SOLO_HEIGHT), Box::new(graph)));
            }
        }
        let mode = selection;
        let changed = self
            .shown
            .replace(Some(mode))
            .is_some_and(|prev| prev != mode);
        self.fade.wrap_at(
            changed,
            style.motion,
            Box::new(body),
            self.tabs.borrow_mut().plot_start(),
        )
    }
}

fn expand(height: f64) -> f64 {
    height + (agg_gui::widget::current_viewport().height - 800.).max(0.)
}

fn row_height(data: &TelemetryState, rows: usize, minimum: f64) -> f64 {
    // Match Overall's plot area, including the 10 pt gap before CPU queue.
    // Larger topologies can still scroll instead of shrinking indefinitely.
    let height = match (demand::available(data), load::available(data)) {
        (true, true) => STACK_HEIGHT,
        (false, false) => SOLO_HEIGHT,
        _ => LOAD_HEIGHT + PLOT_GAP + SECONDARY_HEIGHT,
    };
    // Reserve the header, legend, statistics and window chrome. Taller
    // windows give all spare space to the plots, shared equally by row.
    let height = expand(height);
    ((height + PLOT_GAP) / rows.max(1) as f64 - PLOT_GAP).max(minimum)
}

// Keep large contiguous processor sets readable in the membership tooltip.
fn members(indices: &[usize]) -> String {
    let mut runs = Vec::new();
    let mut remaining = indices;
    while let Some((&first, rest)) = remaining.split_first() {
        let mut last = first;
        remaining = rest;
        while let Some((&next, rest)) = remaining.split_first() {
            if last.checked_add(1) != Some(next) {
                break;
            }
            last = next;
            remaining = rest;
        }
        runs.push(match last - first {
            0 => first.to_string(),
            1 => format!("{first}, {last}"),
            _ => format!("{first}–{last}"),
        });
    }
    runs.join(", ")
}

fn charts(
    mut body: FlexColumn,
    data: &TelemetryState,
    fonts: &Fonts,
    style: Settings,
    groups: Vec<(String, String, &[usize])>,
    cursor: &LinkedCursor,
    compact: bool,
) -> FlexColumn {
    let mut grid = Grid::new(cursor, fonts, style, data);
    let mut rows = Vec::new();
    let columns = if compact { 1 } else { 2 };
    let height = row_height(
        data,
        groups.len().div_ceil(columns),
        if compact { 122. } else { 155. },
    );
    for pair in groups.chunks(columns) {
        let mut charts = row().with_v_anchor(VAnchor::STRETCH);
        for (name, id, indices) in pair {
            let usage = mean(data, indices, style, Id::CpuCore);
            let kernel = mean(data, indices, style, Id::CpuCoreKernel);
            let graph = TraceGraph::new(Channel::Cpu)
                .styled(style)
                .sampled(data.sampled_at)
                .percent_axes(fonts, false)
                .with_trace(Channel::Cpu, Some(&usage), 100.)
                .with_trace(Channel::Kernel, Some(&kernel), 100.);
            let (graph, reading) = grid.add(graph, Some(&usage), name, id, false);
            let unit = if indices.len() == 1 { "CPU" } else { "CPUs" };
            let caption = format!("{name}   ·   {} {unit}", indices.len());
            let members = members(indices);
            let title = row()
                .add_flex(
                    Box::new(
                        label(fonts, &caption, 14.)
                            .with_h_anchor(HAnchor::STRETCH)
                            .with_ellipsis_if_clipped(true)
                            .with_name(format!("{id}-caption"))
                            .with_tooltip(format!("{} · {members}", fonts.tr("Logical CPUs"))),
                    ),
                    1.,
                )
                .add(reading);
            charts = charts.add_flex(
                Box::new(
                    column()
                        .with_gap(5.)
                        .add(Box::new(title))
                        .add_flex(Box::new(graph), 1.),
                ),
                1.,
            );
        }
        rows.push(fixed(height, Box::new(charts)));
    }
    body = body.add(grid.legend(compact));
    for charts in rows {
        body = body.add(charts);
    }
    body
}

/// Match the device pane, outer gutters, detail padding and scrollbar.
/// Change the grid only at a column breakpoint, not on every resize pixel.
pub(super) fn column_limit(state: &AppState) -> usize {
    let sidebar = if state.sidebar_visible() {
        crate::ui::chrome::SIDEBAR_WIDTH
    } else {
        0.
    };
    let width = agg_gui::widget::current_viewport().width - sidebar - 288.;
    if width < 326. {
        ((width + 6.) / 83.).floor().max(1.) as usize
    } else {
        ((width + 6.) / 106.).floor().max(4.) as usize
    }
}

fn logical(
    mut body: FlexColumn,
    data: &TelemetryState,
    fonts: &Fonts,
    style: Settings,
    count: usize,
    limit: usize,
    cursor: &LinkedCursor,
) -> FlexColumn {
    let mut grid = Grid::new(cursor, fonts, style, data);
    let mut rows = Vec::new();
    // Use the fewest rows that fit, then balance their widths. A ten-core
    // CPU on a wide display gets two rows of five, with equal time scales.
    let lines = count.div_ceil(limit).max(1);
    let columns = count.div_ceil(lines).max(1);
    let height = row_height(data, lines, 72.);
    for start in (0..count).step_by(columns) {
        let mut group = row().with_gap(6.).with_v_anchor(VAnchor::STRETCH);
        for i in start..start + columns {
            if i >= count {
                group = group.add_flex(Box::new(Container::new()), 1.);
                continue;
            }
            let history = data.history().get(&Id::CpuCore(i));
            let graph = TraceGraph::new(Channel::Cpu)
                .styled(style)
                .sampled(data.sampled_at)
                .with_trace(Channel::Cpu, history, 100.)
                .with_trace(
                    Channel::Kernel,
                    data.history().get(&Id::CpuCoreKernel(i)),
                    100.,
                )
                .logical_grid(count, i, data.generation());
            let (graph, title) = grid.add(
                graph,
                history,
                &format!("CPU {i}"),
                &format!("core-{i}"),
                true,
            );
            let core = column()
                .with_gap(2.)
                .add(when_visible(title))
                .add_flex(Box::new(graph), 1.);
            group = group.add_flex(Box::new(core), 1.);
        }
        rows.push(fixed(height, Box::new(group)));
    }
    body = body.add(grid.legend(limit < 5));
    for row in rows {
        body = body.add(row);
    }
    body
}

struct Panel {
    name: String,
    usage: Rc<Vec<Reading<f32>>>,
    kernel: Rc<Vec<Reading<f32>>>,
}

struct Grid<'a> {
    cursor: &'a LinkedCursor,
    fonts: &'a Fonts,
    style: Settings,
    panels: Vec<Panel>,
    ages: Vec<(u64, u64)>,
    timeline: crate::telemetry::state::Timeline,
}

fn at(values: &[Reading<f32>], slot: usize) -> String {
    percent(values.iter().rev().nth(slot).copied().unwrap_or_default())
}

impl<'a> Grid<'a> {
    fn new(
        cursor: &'a LinkedCursor,
        fonts: &'a Fonts,
        style: Settings,
        data: &TelemetryState,
    ) -> Self {
        Self {
            cursor,
            fonts,
            style,
            panels: Vec::new(),
            ages: Vec::new(),
            timeline: data.timeline.clone(),
        }
    }

    fn add(
        &mut self,
        graph: TraceGraph,
        history: Option<&History>,
        name: &str,
        id: &str,
        logical: bool,
    ) -> (TraceGraph, View) {
        let panel = self.panels.len();
        let style = self.style;
        let usage = graph.readings(Channel::Cpu);
        let kernel = graph.readings(Channel::Kernel);
        if self.ages.is_empty() {
            if let Some(h) = history {
                self.ages = h.column_ages(style.columns(), style.regions());
            }
        }
        self.panels.push(Panel {
            name: name.into(),
            usage: usage.clone(),
            kernel,
        });
        let graph = graph
            .inspect(self.fonts, &self.timeline, history)
            .grid_cursor(self.cursor, panel)
            .with_name(format!("{id}-plot"));
        let (key, cursor, f, id, name) = (
            self.cursor.clone(),
            self.cursor.clone(),
            self.fonts.clone(),
            id.to_owned(),
            name.to_owned(),
        );
        let title = Rebuilder::new(
            move || {
                key.selection().map_or(0, |(active, slot)| {
                    1 + 2 * slot as u64 + u64::from(active == panel)
                })
            },
            move || {
                let hit = cursor.selection();
                let selected = hit.is_some_and(|(i, _)| i == panel);
                let value = at(&usage, hit.map_or(0, |(_, slot)| slot));
                let value = f.tr(&value);
                let text = if logical {
                    format!("{name}  {value}")
                } else {
                    value.to_owned()
                };
                let mut label = readout(&f, style, &text, if logical { 12. } else { 15. })
                    .with_name(id.clone())
                    .with_tooltip(&text);
                if logical {
                    label = label
                        .with_h_anchor(HAnchor::STRETCH)
                        .with_ellipsis_if_clipped(true);
                }
                if selected {
                    label = label.with_strong(true).with_color(current_visuals().accent);
                } else if style.colored && (!logical || hit.is_some()) {
                    label = label.with_color(ink(Channel::Cpu));
                }
                Box::new(label)
            },
        )
        .with_h_anchor(if logical {
            HAnchor::STRETCH
        } else {
            HAnchor::FIT
        })
        .with_v_anchor(VAnchor::CENTER);
        (graph, Box::new(title))
    }

    fn legend(self, compact: bool) -> View {
        let Self {
            cursor,
            fonts,
            panels,
            style,
            ages,
            timeline,
        } = self;
        // Reserve the age line even at rest so missing readings and pointer
        // movement cannot change the graph geometry during a transition.
        let stacked = compact || style.compress || style.spacing.pixels().is_some();
        let size = if compact { 11. } else { 13. };
        let (key, cursor, f) = (cursor.clone(), cursor.clone(), fonts.clone());
        let view = Rebuilder::new(
            move || {
                key.selection().map_or(0, |(i, slot)| {
                    1 + (i as u64) * style.columns() as u64 + slot as u64
                })
            },
            move || {
                let v = current_visuals();
                let color = |channel| {
                    if style.colored {
                        ink(channel)
                    } else {
                        v.text_color
                    }
                };
                let mut group = row().with_gap(if compact { 5. } else { 7. });
                let hit = cursor
                    .selection()
                    .and_then(|(i, slot)| Some((panels.get(i)?, slot, *ages.get(slot)?)));
                let age = if let Some((panel, slot, range)) = hit {
                    let usage = at(&panel.usage, slot);
                    let kernel = at(&panel.kernel, slot);
                    let kernel = format!("{}  {}", f.tr("Kernel"), f.tr(&kernel));
                    let name = label(&f, &panel.name, size)
                        .with_strong(true)
                        .with_name("cpu-probe-name")
                        .with_tooltip(&panel.name);
                    group = if compact {
                        group.add_flex(
                            Box::new(
                                name.with_h_anchor(HAnchor::STRETCH)
                                    .with_ellipsis_if_clipped(true),
                            ),
                            1.,
                        )
                    } else {
                        group.add(Box::new(name))
                    };
                    group = group
                        .add(Box::new(
                            readout(&f, style, f.tr(&usage), size)
                                .with_color(color(Channel::Cpu))
                                .with_name("cpu-probe-usage"),
                        ))
                        .add(Box::new(
                            readout(&f, style, &kernel, size)
                                .with_color(color(Channel::Kernel))
                                .with_name("cpu-probe-kernel"),
                        ));
                    TraceGraph::age_label(&timeline, range, f.language)
                } else {
                    group = group
                        .add(Box::new(
                            label(&f, f.tr("Utilization"), 13.).with_color(color(Channel::Cpu)),
                        ))
                        .add(Box::new(
                            label(&f, f.tr("Kernel"), 13.).with_color(color(Channel::Kernel)),
                        ));
                    format!("0–100% · {}", style.history_label())
                };
                let age = label(&f, &age, if stacked { 11.5 } else { 12. })
                    .with_h_anchor(HAnchor::STRETCH)
                    .with_ellipsis_if_clipped(true)
                    .with_tooltip(&age)
                    .with_color(crate::theme::caption_color(&v))
                    .with_name(if panels.is_empty() {
                        "performance-window"
                    } else {
                        "cpu-probe-age"
                    });
                // Historical buckets can span multiple three-digit sample
                // ages. Reserve a line even at rest to avoid moving the plot.
                if stacked {
                    Box::new(
                        column()
                            .with_gap(1.)
                            .add(Box::new(group))
                            .add(Box::new(age)),
                    )
                } else {
                    Box::new(group.add_flex(Box::new(age.with_align(LabelAlign::Right)), 1.))
                }
            },
        )
        .with_h_anchor(HAnchor::STRETCH);
        fixed(if stacked { 35. } else { 18. }, Box::new(view))
    }
}
