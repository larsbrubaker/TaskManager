//! The hottest reading can come from a different device each tick.
//! Sensor cards keep their inventory order so click targets never swap.
use super::*;
use crate::fonts::fa;

pub(super) fn detail(
    mut body: FlexColumn,
    state: &AppState,
    data: &TelemetryState,
    fonts: &Fonts,
    device: &Device,
    devices: &[Device],
) -> View {
    let style = state.settings();
    let overview = device.id == Id::Hotspot;
    let mut legend = row();
    if !overview && devices.iter().any(|d| d.id == Id::Hotspot) {
        let back = state.clone();
        legend = legend.add(Box::new(
            agg_gui::Button::new(fonts.tr("Thermals"), fonts.ui.clone())
                .with_subtle()
                .with_outlined()
                .with_name("thermal-overview")
                .on_click(move || back.show_performance(Id::Hotspot)),
        ));
    }
    let fan = device.is_fan();
    let title = fonts.tr(if fan {
        "Fan speed"
    } else if overview {
        "Hotspot"
    } else {
        "Temperature"
    });
    let unit = if fan {
        "RPM"
    } else {
        style.temperature.symbol()
    };
    let toggle = state.clone();
    let fit = state.thermal_fit();
    legend = legend
        .add_flex(
            line(
                fonts,
                &format!("{title}   ·   {unit}"),
                13.,
                ink(device.channel),
            ),
            1.,
        )
        .add(Box::new(
            label(fonts, style.history_label(), 12.).with_dim(true),
        ));
    if !fan {
        legend = legend.add(Box::new(
            agg_gui::Button::new(
                fonts.tr(if fit { "Full range" } else { "Fit range" }),
                fonts.ui.clone(),
            )
            .with_subtle()
            .with_outlined()
            .with_name("thermal-range")
            .on_click(move || toggle.toggle_thermal_fit()),
        ));
    }
    let graph = if fan {
        device.fan_graph(data, style, fonts)
    } else {
        TraceGraph::new(Channel::Thermals)
            .styled(style)
            .sampled(data.sampled_at)
            .temperature(data.history().get(&device.id), Some(fonts), fit)
    };
    let graph = graph
        .inspect(fonts, &data.timeline, data.history().get(&device.id))
        .with_readout(move |reading| {
            display(reading, |n: f32| {
                if fan {
                    format!("{n:.0} RPM")
                } else {
                    crate::format::format_temperature(n.into(), style.temperature)
                }
            })
        })
        .with_name("thermal-plot");
    let accent = if style.colored {
        ink(device.channel)
    } else {
        current_visuals().text_color
    };
    let plot = instrument_card_on(
        column().add_flex(Box::new(graph), 1.),
        accent,
        current_visuals().window_fill,
    );
    // On the overview share extra height with the sensor grid. A single
    // sensor only needs the header, controls and one statistics row.
    let height = agg_gui::widget::current_viewport().height.round();
    let spare = (height - 700.).max(0.);
    let plot_height = if overview {
        176. + (spare * 0.5).floor()
    } else {
        (height - 330.).max(262.)
    };
    body = body.add(Box::new(legend)).add(fixed(plot_height, plot));
    let chip = |id: &str, title: &str, text: &str, color: Color| {
        let title = row()
            .with_gap(6.)
            .add(Box::new(
                label(
                    fonts,
                    (if fan { fa::COG } else { fa::THERMOMETER_HALF }).to_string(),
                    13.,
                )
                .with_color(color),
            ))
            .add_flex(
                line(
                    fonts,
                    fonts.tr(title),
                    12.,
                    crate::theme::caption_color(&current_visuals()),
                ),
                1.,
            );
        card(
            column().with_gap(3.).add(Box::new(title)).add(Box::new(
                readout(fonts, style, text, 15.)
                    .with_name(id)
                    .with_h_anchor(HAnchor::STRETCH)
                    .with_ellipsis_if_clipped(true)
                    .with_tooltip(text),
            )),
        )
    };
    let mut chips = row().with_v_anchor(VAnchor::STRETCH);
    if !overview {
        for (name, value) in &device.stats {
            chips = chips.add_flex(
                chip(
                    &format!("thermal-{name}"),
                    name,
                    fonts.tr(value),
                    ink(device.channel),
                ),
                1.,
            );
        }
        return Box::new(body.add(fixed(62., Box::new(chips))));
    }
    let sample = data.latest();
    let pressure = sample.and_then(|s| s.power.thermal_state.into_value());
    let hot = sample.and_then(|s| s.hotspot()).map(|(id, _)| id);
    let name = hot
        .map(|id| data.machine().sensor(id).map_or(id, |s| s.name.as_str()))
        .unwrap_or_else(|| fonts.tr("Unavailable"));
    let pressure_text = display(pressure.into(), |v| format!("{v:?}"));
    let accent = match pressure {
        Some(crate::telemetry::ThermalState::Nominal) => ink(Channel::Cpu),
        Some(crate::telemetry::ThermalState::Critical) => ink(Channel::Kernel),
        None => current_visuals().text_dim,
        _ => ink(device.channel),
    };
    chips = chips
        .add_flex(
            chip(
                "thermal-pressure",
                "Thermal pressure",
                fonts.tr(&pressure_text),
                accent,
            ),
            1.,
        )
        .add_flex(
            chip(
                "thermal-hottest",
                "Hottest sensor",
                fonts.tr(name),
                ink(device.channel),
            ),
            1.,
        );
    let fans: Vec<_> = devices.iter().filter(|d| d.is_fan()).collect();
    let cooling = |fan: &Device| cooling_panel(state, data, fonts, fan);
    if let [fan] = fans.as_slice() {
        chips = chips.add_flex(cooling(fan), 1.);
    }
    body = body.add(fixed(62., Box::new(chips)));
    if fans.len() > 1 {
        for group in fans.chunks(3) {
            let mut strip = row().with_v_anchor(VAnchor::STRETCH);
            for fan in group {
                strip = strip.add_flex(cooling(fan), 1.);
            }
            body = body.add(fixed(62., Box::new(strip)));
        }
    }
    body = body.add(Box::new(
        label(fonts, fonts.tr("Temperature sensors"), 17.).with_bold(true),
    ));
    let sensors: Vec<_> = devices
        .iter()
        .filter(|d| matches!(d.id, Id::Sensor(_)) && !d.is_fan())
        .collect();
    let card_height = 99. + (spare * 0.5 / sensors.len().div_ceil(2).max(1) as f64).floor();
    for pair in sensors.chunks(2) {
        let mut cards = row().with_v_anchor(VAnchor::STRETCH);
        for sensor in pair {
            let Id::Sensor(id) = &sensor.id else { continue };
            let color = ink(device.channel);
            let title = row()
                .add_flex(
                    line(
                        fonts,
                        fonts.tr(&sensor.name),
                        13.,
                        current_visuals().text_color,
                    ),
                    1.,
                )
                .add(Box::new(
                    readout(fonts, style, fonts.tr(&sensor.value), 13.)
                        .with_name(format!("thermal-value-{id}"))
                        .with_color(color),
                ));
            let v = current_visuals();
            let border = if Some(id.as_str()) == hot {
                color.with_alpha(0.75)
            } else {
                v.separator
            };
            let panel = Container::new()
                .with_h_anchor(HAnchor::STRETCH)
                .with_v_anchor(VAnchor::STRETCH)
                .with_border(border, 1.)
                .with_corner_radius(9.)
                .with_background(v.window_fill)
                .with_padding(8.)
                .add(Box::new(
                    column().with_gap(4.).add(Box::new(title)).add_flex(
                        Box::new(
                            TraceGraph::new(Channel::Thermals)
                                .styled(style)
                                .sampled(data.sampled_at)
                                .temperature(data.history().get(&sensor.id), None, fit),
                        ),
                        1.,
                    ),
                ));
            cards = cards.add_flex(
                link(
                    state,
                    sensor.id.clone(),
                    Box::new(panel),
                    &format!("thermal-card-{id}"),
                ),
                1.,
            );
        }
        if pair.len() == 1 {
            cards = cards.add_flex(Box::new(agg_gui::Spacer::new()), 1.);
        }
        body = body.add(fixed(card_height, Box::new(cards)));
    }
    Box::new(body)
}

fn cooling_panel(state: &AppState, data: &TelemetryState, fonts: &Fonts, fan: &Device) -> View {
    let style = state.settings();
    let Id::Sensor(id) = &fan.id else {
        return Box::new(agg_gui::Spacer::new());
    };
    let color = if style.colored {
        ink(Channel::Network)
    } else {
        current_visuals().text_color
    };
    let title = row()
        .with_gap(5.)
        .add(Box::new(
            label(fonts, fa::COG.to_string(), 13.).with_color(color),
        ))
        .add_flex(
            line(
                fonts,
                fonts.tr(&fan.name),
                12.,
                crate::theme::caption_color(&current_visuals()),
            ),
            1.,
        )
        .add(Box::new(
            readout(fonts, style, fonts.tr(&fan.value), 13.)
                .with_color(color)
                .with_name(format!("cooling-{id}")),
        ));
    let graph = fan.graph(data, style);
    let panel = card(
        column()
            .with_gap(2.)
            .add(Box::new(title))
            .add_flex(Box::new(graph), 1.),
    );
    link(state, fan.id.clone(), panel, &format!("open-cooling-{id}"))
}
