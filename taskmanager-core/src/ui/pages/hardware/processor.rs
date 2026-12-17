//! Compare CPU classes and observed GPU engines on one instrument panel.
//! The scrolling viewport outlives each sample and the plots share one clock.
use super::*;
use crate::{
    settings::Settings,
    state::CpuMode,
    telemetry::CoreClass,
    theme::visuals,
    ui::{
        instruments::{Display, TraceGraph},
        pages::performance,
    },
    History, TelemetryState,
};

// Two class cards with three CPU plots each need room for full labels.
fn compact(state: &AppState) -> bool {
    let sidebar = if state.sidebar_visible() {
        crate::ui::chrome::SIDEBAR_WIDTH
    } else {
        0.
    };
    agg_gui::widget::current_viewport().width - sidebar < 800.
}

pub fn processor(state: &AppState, fonts: &Fonts) -> View {
    let (key, state, fonts) = (state.clone(), state.clone(), fonts.clone());
    let live = Rebuilder::new(
        revision_of(move || {
            (
                compact(&key),
                key.telemetry().map(|d| d.generation()),
                agg_gui::widget::current_viewport().height.round() as u64,
            )
        }),
        move || {
            let Some(data) = state.telemetry() else {
                return Box::new(
                    label(&fonts, fonts.tr("Reading processor information…"), 14.)
                        .with_color(visuals(true).text_color),
                ) as View;
            };
            Panel {
                data: &data,
                state: &state,
                f: &fonts,
                style: state.settings(),
                compact: compact(&state),
            }
            .build()
        },
    )
    .with_h_anchor(HAnchor::STRETCH);
    Box::new(
        Container::new()
            .with_background(visuals(true).bg_color)
            .with_h_anchor(HAnchor::STRETCH)
            .with_v_anchor(VAnchor::STRETCH)
            .add(Box::new(
                performance::vertical_scroll(Box::new(live))
                    .with_fade_color(visuals(true).bg_color),
            )),
    )
}

struct Panel<'a> {
    data: &'a TelemetryState,
    state: &'a AppState,
    f: &'a Fonts,
    style: Settings,
    compact: bool,
}

impl Panel<'_> {
    fn color(&self, channel: Channel) -> Color {
        if self.style.colored {
            ChannelPalette::for_look(true).color(channel)
        } else {
            visuals(true).text_color
        }
    }

    fn build(&self) -> View {
        let machine = self.data.machine();
        let cpu = &machine.cpu;
        let v = visuals(true);
        let brand = display(cpu.brand.as_ref(), Clone::clone);
        let mut header = row().add_flex(
            Box::new(
                label(self.f, self.f.tr(&brand), 27.)
                    .with_color(v.text_color)
                    .with_ellipsis_if_clipped(true)
                    .with_tooltip(&brand)
                    .with_name("chip-name"),
            ),
            1.,
        );
        header = header.add(line_key(self.color(Channel::Cpu), false));
        if self.style.colored && cpu.core_classes.len() > 1 {
            header = header.add(line_key(self.color(Channel::Network), false));
        }
        header = header
            .add(Box::new(
                label(self.f, self.f.tr("Utilization"), 13.).with_color(v.text_color),
            ))
            .add(line_key(
                self.color(Channel::Kernel),
                self.style.dashed_overlay(),
            ))
            .add(Box::new(
                label(self.f, self.f.tr("Kernel"), 13.).with_color(v.text_color),
            ));
        let mut facts = Vec::new();
        if cpu.logical_cores > 0 {
            facts.push(format!(
                "{} {}",
                cpu.logical_cores,
                self.f.tr("logical processors")
            ));
        }
        if let [gpu] = machine.gpus.as_slice() {
            if let Reading::Value(n) = gpu.cores {
                facts.push(format!("{n} {}", self.f.tr("GPU cores")));
            }
        }
        facts.push(self.style.history_label());
        const GAP: f64 = 12.;
        let mut body = FlexColumn::new()
            .with_h_anchor(HAnchor::STRETCH)
            .with_padding(14.)
            .with_gap(GAP)
            .add(Box::new(
                FlexColumn::new()
                    .with_h_anchor(HAnchor::STRETCH)
                    .with_gap(4.)
                    .add(Box::new(header))
                    .add(Box::new(
                        label(self.f, facts.join("    ·    "), 13.)
                            .with_color(v.text_dim.lerp(v.text_color, 0.36)),
                    )),
            ));
        let fallback = CoreClass {
            name: "All processors".into(),
            logical_indices: (0..cpu.logical_cores).collect(),
        };
        let classes = if cpu.core_classes.is_empty() && cpu.logical_cores > 0 {
            std::slice::from_ref(&fallback)
        } else {
            &cpu.core_classes
        };
        let mut bands = Vec::new();
        for (pair, groups) in classes.chunks(2).enumerate() {
            let mut cards = row().with_v_anchor(VAnchor::STRETCH);
            let mut rows = 0;
            for (side, class) in groups.iter().enumerate() {
                let count = class.logical_indices.len();
                let columns = if groups.len() == 1 {
                    6
                } else if count <= 4 {
                    2
                } else {
                    3
                };
                rows = rows.max(count.div_ceil(columns));
                cards = cards.add_flex(self.class(pair * 2 + side, class, columns), 1.);
            }
            bands.push((168. + rows as f64 * 83., Box::new(cards) as View));
        }
        self.engines(&mut bands);
        // The scroll view offers unbounded height. Fit the charts to the
        // window when possible, keeping each row readable on dense systems.
        let viewport = agg_gui::widget::current_viewport();
        let header = body
            .layout(agg_gui::Size::new(viewport.width, f64::MAX))
            .height;
        let available = viewport.height.round()
            - crate::ui::chrome::TITLE_ROW_HEIGHT
            - crate::ui::chrome::BAR_HEIGHT
            - 2. * crate::ui::chrome::LINE
            - header
            - GAP * bands.len() as f64;
        let preferred = bands.iter().map(|(height, _)| height).sum::<f64>();
        // A short window can recover up to 100 points from the plots. Cap
        // the reduction at one quarter so labels still leave room for traces.
        let fitted = available.max(preferred - 100.).max(preferred * 0.75);
        for (height, card) in bands {
            let share = height * fitted / preferred;
            body = body.add(fixed(share.floor(), card));
        }
        Box::new(body)
    }

    fn engines(&self, bands: &mut Vec<(f64, View)>) {
        let v = visuals(true);
        let mut cards = Vec::new();
        for (index, gpu) in self.data.machine().gpus.iter().enumerate() {
            let plots = performance::engine_series(self.data, &gpu.id);
            for media in [false, true] {
                let cells: Vec<_> = plots
                    .iter()
                    .filter(|p| p.media == media)
                    .map(|p| {
                        let id = format!("processor-{index}-{}", p.widget);
                        self.engine_cell(p.title, &id, p.history, p.channel)
                    })
                    .collect();
                if cells.is_empty() {
                    continue;
                }
                let (key, title, ch) = if media {
                    ("video", "Media engines", Channel::Disk)
                } else {
                    ("gpu", "GPU engines", Channel::Gpu)
                };
                let title = label(self.f, self.f.tr(title), 16.)
                    .with_color(v.text_color)
                    .with_name(format!("processor-{key}-title-{index}"));
                let detail = if media && self.data.machine().gpus.len() == 1 {
                    self.f.tr("Utilization")
                } else {
                    gpu.name.as_str()
                };
                let (rows, card) = self.engine_card(title, detail, detail, cells, ch);
                cards.push((
                    rows,
                    link(
                        self.state,
                        SeriesId::GpuUtil(gpu.id.clone()),
                        card,
                        &format!("processor-{key}-{index}"),
                    ),
                ));
            }
        }
        let floors = media_floors(self.data, self.f);
        if !floors.is_empty() {
            let cells = floors
                .into_iter()
                .map(|(id, title, history)| {
                    let ch = if id.starts_with("media-AVD") {
                        Channel::Network
                    } else if id.starts_with("media-AVE") {
                        Channel::Disk
                    } else {
                        Channel::Memory
                    };
                    self.engine_cell(&title, &id, history, ch)
                })
                .collect();
            let title = label(self.f, self.f.tr("Media engines"), 16.).with_color(v.text_color);
            let hint = self.f.tr(
                "Time above the minimum voltage floor. It can stay elevated after video work ends.",
            );
            cards.push(self.engine_card(
                title,
                self.f.tr("Time above VMIN"),
                hint,
                cells,
                Channel::Disk,
            ));
        }
        // Match the core-class columns when both sets fit on one line.
        let height = |rows: usize| 54. + 103. * rows as f64;
        if cards.len() == 2 && cards.iter().all(|(rows, _)| *rows == 1) {
            let mut pair = row().with_v_anchor(VAnchor::STRETCH);
            for (_, card) in cards {
                pair = pair.add_flex(card, 1.);
            }
            bands.push((height(1), Box::new(pair)));
        } else {
            for (rows, card) in cards {
                bands.push((height(rows), card));
            }
        }
    }

    fn engine_cell(&self, title: &str, id: &str, history: &History, ch: Channel) -> View {
        Box::new(
            column()
                .with_gap(4.)
                .add(self.title(
                    title,
                    Some(history),
                    ch,
                    id,
                    if self.compact { 12. } else { 13. },
                ))
                .add_flex(
                    Box::new(
                        self.plot(ch, Some(history))
                            .percent_axes(self.f, false)
                            .with_name(format!("{id}-plot")),
                    ),
                    1.,
                ),
        )
    }

    fn engine_card(
        &self,
        title: agg_gui::Label,
        detail: &str,
        hint: &str,
        cells: Vec<View>,
        channel: Channel,
    ) -> (usize, View) {
        let v = visuals(true);
        let heading = row().add(Box::new(title)).add_flex(
            Box::new(
                label(self.f, detail, 13.)
                    .with_h_anchor(HAnchor::STRETCH)
                    .with_color(v.text_dim.lerp(v.text_color, 0.45))
                    .with_ellipsis_if_clipped(true)
                    .with_tooltip(hint),
            ),
            1.,
        );
        let mut group = column().with_gap(7.).add(Box::new(heading));
        let count = cells.len().div_ceil(2);
        let mut cells = cells.into_iter();
        for _ in 0..count {
            let mut charts = row().with_v_anchor(VAnchor::STRETCH);
            for cell in cells.by_ref().take(2) {
                charts = charts.add_flex(cell, 1.);
            }
            group = group.add_flex(Box::new(charts), 1.);
        }
        (count, instrument_card(group, self.color(channel)))
    }

    fn title(
        &self,
        name: &str,
        history: Option<&History>,
        channel: Channel,
        id: &str,
        size: f64,
    ) -> View {
        let value = percent(history.and_then(History::latest).unwrap_or_default());
        let caption = if self.compact {
            match name {
                "Video decode" => "Decode",
                "Video encode" => "Encode",
                "Video processing" => "Video",
                "Renderer" => "Render",
                "Tiler" => "Tiles",
                _ => name,
            }
        } else {
            name
        };
        Box::new(
            row()
                .with_gap(if self.compact { 4. } else { 10. })
                .add_flex(
                    Box::new(
                        label(self.f, self.f.tr(caption), size)
                            .with_h_anchor(HAnchor::STRETCH)
                            .with_color(visuals(true).text_color)
                            .with_ellipsis_if_clipped(true)
                            .with_tooltip(self.f.tr(name))
                            .with_name(format!("{id}-name")),
                    ),
                    1.,
                )
                .add(Box::new(
                    readout(self.f, self.style, self.f.tr(&value), size)
                        .with_color(self.color(channel))
                        .with_name(id),
                )),
        )
    }

    fn plot(&self, channel: Channel, history: Option<&History>) -> TraceGraph {
        TraceGraph::new(channel)
            .on_dark_panel()
            .styled(self.style)
            .sampled(self.data.sampled_at)
            .with_trace(channel, history, 100.)
    }

    fn residency(&self, index: usize, class: &CoreClass, channel: Channel) -> Option<View> {
        let sensor = format!("cpu/residency/{}", class.name);
        let history = self.data.history().get(&SeriesId::Sensor(sensor.clone()))?;
        if self.data.machine().sensor(&sensor)?.kind != crate::telemetry::SensorKind::Utilization {
            return None;
        }
        let current = history.latest().unwrap_or_default();
        let previous = history.iter().rev().nth(1).unwrap_or_default();
        let v = visuals(true);
        let bar = Display::meter(channel, current, false)
            .with_meter_color(self.color(channel))
            .on_dark_panel()
            .with_sample_transition(previous, self.style.motion, self.data.sampled_at)
            .with_tooltip(self.f.tr(
                "Time outside idle across the cluster, independent of average core utilization.",
            ))
            .with_name(format!("cluster-meter-{index}"));
        let caption = label(self.f, self.f.tr("Cluster active"), 12.)
            .with_color(v.text_dim.lerp(v.text_color, 0.55))
            .with_name(format!("cluster-label-{index}"));
        let value = readout(self.f, self.style, self.f.tr(&percent(current)), 13.)
            .with_h_anchor(HAnchor::STRETCH)
            .with_align(agg_gui::LabelAlign::Right)
            .with_name(format!("cluster-active-{index}"))
            .with_color(self.color(channel));
        // Reserve room for "No disponible" in either display font so
        // percentages and gaps never change the number of segments.
        let value = SizedBox::new()
            .with_width(104.)
            .with_height(19.)
            .with_child(Box::new(value));
        Some(fixed(
            19.,
            Box::new(
                row()
                    .with_gap(8.)
                    .add(Box::new(caption))
                    .add_flex(Box::new(bar), 1.)
                    .add(Box::new(value)),
            ),
        ))
    }

    fn class(&self, index: usize, class: &CoreClass, columns: usize) -> View {
        let channel = if index.is_multiple_of(2) {
            Channel::Cpu
        } else {
            Channel::Network
        };
        let indices = &class.logical_indices;
        let average = |series| performance::cpu::mean(self.data, indices, self.style, series);
        let usage = average(SeriesId::CpuCore);
        let kernel = average(SeriesId::CpuCoreKernel);
        let graph =
            self.plot(channel, Some(&usage))
                .with_trace(Channel::Kernel, Some(&kernel), 100.);
        let unit = if indices.len() == 1 { "CPU" } else { "CPUs" };
        let caption = format!("{}   ·   {} {unit}", self.f.tr(&class.name), indices.len());
        let mut group = column().with_gap(7.).add(self.title(
            &caption,
            Some(&usage),
            channel,
            &format!("processor-{index}"),
            17.,
        ));
        if let Some(activity) = self.residency(index, class, channel) {
            group = group.add_flex(Box::new(graph), 1.).add(activity);
        } else {
            group = group.add_flex(Box::new(graph), 102. / 76.);
        }
        for chunk in indices.chunks(columns) {
            let mut cells = row().with_v_anchor(VAnchor::STRETCH).with_gap(6.);
            for &i in chunk {
                let history = self.data.history().get(&SeriesId::CpuCore(i));
                let kernel = self.data.history().get(&SeriesId::CpuCoreKernel(i));
                let value = percent(history.and_then(History::latest).unwrap_or_default());
                let value = self.f.tr(&value);
                let text = format!("CPU {i}   {value}");
                let caption = if self.compact {
                    format!("#{i}  {value}")
                } else {
                    text.clone()
                };
                let graph = self
                    .plot(channel, history)
                    .with_trace(Channel::Kernel, kernel, 100.)
                    .logical_grid(
                        self.data.machine().cpu.logical_cores,
                        i,
                        self.data.generation(),
                    );
                let cell = column()
                    .with_gap(2.)
                    .add(when_visible(Box::new(
                        readout(self.f, self.style, caption, 12.)
                            .with_color(visuals(true).text_color)
                            .with_name(format!("core-{i}"))
                            .with_h_anchor(HAnchor::STRETCH)
                            .with_tooltip(text)
                            .with_ellipsis_if_clipped(true),
                    )))
                    .add_flex(Box::new(graph), 1.);
                cells = cells.add_flex(Box::new(cell), 1.);
            }
            group = group.add_flex(Box::new(cells), 1.);
        }
        let state = self.state.clone();
        Box::new(
            Clickable::new(instrument_card(group, self.color(channel)))
                .with_h_anchor(HAnchor::STRETCH)
                .with_v_anchor(VAnchor::STRETCH)
                .with_focus_on_click(false)
                .with_corner_radius(10.)
                .with_name(format!("processor-class-{index}"))
                .on_click(move || {
                    let classes = state
                        .telemetry()
                        .is_some_and(|t| t.machine().cpu.core_classes.len() > 1);
                    state.set_cpu_mode(if classes {
                        CpuMode::Classes
                    } else {
                        CpuMode::Logical
                    });
                    state.show_performance(SeriesId::CpuTotal);
                }),
        )
    }
}
