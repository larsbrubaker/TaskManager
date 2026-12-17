//! System power is a measured series. Process demand is a separate,
//! unitless ranking with a fresh maximum for each snapshot.
use super::*;
use crate::process::ProcessRow;

pub(crate) struct Rankings {
    wakeups: ranking::Switch,
    idle: ranking::Switch,
}

impl Rankings {
    pub(super) fn new(state: &AppState) -> Rc<Self> {
        Rc::new(Self {
            wakeups: ranking::Switch::new(state.rank_wakeups()),
            idle: ranking::Switch::new(state.rank_idle()),
        })
    }
}

#[derive(Clone, Copy)]
enum Metric {
    Demand,
    Interrupt,
    Idle,
}

fn value(p: &ProcessRow, metric: Metric) -> Option<f64> {
    match metric {
        Metric::Demand => {
            return p
                .energy_score
                .into_value()
                .filter(|n| (0.0..=100.).contains(n))
                .map(f64::from)
        }
        Metric::Interrupt => p.wakeups_per_sec,
        Metric::Idle => p.idle_wakeups_per_sec,
    }
    .into_value()
    .filter(|n| n.is_finite() && *n >= 0.)
}

fn ranked(
    data: &TelemetryState,
    hidden: Option<crate::Pid>,
    metric: Metric,
) -> Vec<(&ProcessRow, f64)> {
    let Some(table) = data.latest().and_then(|s| s.processes.value()) else {
        return Vec::new();
    };
    let mut rows: Vec<_> = table
        .iter()
        .filter(|p| !p.is_exited() && Some(p.key.pid) != hidden)
        .filter_map(|p| Some((p, value(p, metric)?)))
        .collect();
    let order = |a: &(&ProcessRow, f64), b: &(&ProcessRow, f64)| {
        b.1.total_cmp(&a.1).then_with(|| a.0.key.cmp(&b.0.key))
    };
    if rows.len() > 5 {
        rows.select_nth_unstable_by(5, order);
        rows.truncate(5);
    }
    rows.sort_unstable_by(order);
    rows
}

pub(super) fn detail(
    mut body: FlexColumn,
    state: &AppState,
    data: &TelemetryState,
    fonts: &Fonts,
    d: &Device,
    cursor: &LinkedCursor,
) -> View {
    let style = state.settings();

    let mut summary = super::super::power::summary(state, fonts, true);
    if !d.traces.is_empty() {
        let v = current_visuals();
        let accent = if style.colored {
            ink(Channel::Energy)
        } else {
            v.text_color
        };
        let mut legend = row()
            .with_gap(8.)
            .add(line_key(accent, false))
            .add(Box::new(
                label(fonts, fonts.tr("Power draw"), 13.)
                    .with_color(accent)
                    .with_name("energy-watts"),
            ));
        if let Some([_, average, peak]) = data
            .history()
            .get(&SeriesId::SystemPower)
            .and_then(|h| h.window_stats(style.columns(), style.regions()))
        {
            for (name, title, value) in [
                ("energy-average", "Average", average),
                ("energy-peak", "Peak", peak),
            ] {
                legend = legend.add(Box::new(
                    readout(
                        fonts,
                        style,
                        format!("{}  {value:.1} W", fonts.tr(title)),
                        13.,
                    )
                    .with_color(v.text_color)
                    .with_name(name),
                ));
            }
        }
        let span = style.history_label();
        legend = legend.add_flex(
            Box::new(
                label(fonts, &span, 12.)
                    .with_color(crate::theme::caption_color(&v))
                    .with_h_anchor(HAnchor::STRETCH)
                    .with_align(LabelAlign::Right)
                    .with_ellipsis_if_clipped(true)
                    .with_tooltip(span),
            ),
            1.,
        );
        let chart = column().with_gap(6.).add(Box::new(legend)).add_flex(
            Box::new(
                d.power_graph(data, style, fonts)
                    .inspect(
                        fonts,
                        &data.timeline,
                        data.history().get(&SeriesId::SystemPower),
                    )
                    .link_cursor(
                        cursor,
                        0,
                        Some(Box::new(|r| display(r, |n| format!("{n:.1} W")))),
                        None,
                    )
                    .with_name("energy-plot"),
            ),
            1.,
        );
        // Keep the five ranking rows, caption, title and window chrome in
        // view. The power cards may wrap or be absent on a desktop.
        let width = accelerator::width(state) as f64;
        let cards = summary.layout(agg_gui::Size::new(width, f64::MAX)).height;
        let height = agg_gui::widget::current_viewport().height.round() - 430. - cards;
        body = body.add(fixed(
            height.max(178.),
            instrument_card_on(chart, accent, v.window_fill),
        ));
    } else {
        body = body.add(Box::new(
            label(fonts, fonts.tr("System power unavailable"), 13.).with_dim(true),
        ));
    }
    Box::new(body.add(summary))
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
struct Counters {
    interrupt: bool,
    idle: bool,
}

fn counters(data: &TelemetryState, hidden: Option<crate::Pid>) -> Counters {
    let mut found = Counters::default();
    if let Some(table) = data.latest().and_then(|sample| sample.processes.value()) {
        for p in table
            .iter()
            .filter(|p| !p.is_exited() && Some(p.key.pid) != hidden)
        {
            found.interrupt |= p.interrupt_wakeups.is_value() || p.wakeups_per_sec.is_value();
            found.idle |= p.idle_wakeups.is_value() || p.idle_wakeups_per_sec.is_value();
            if found.interrupt && found.idle {
                break;
            }
        }
    }
    found
}

// A sample must not replace a button between pointer down and up. Keep
// the controls outside the live overview and refresh just the rows.
pub(super) fn with_rankings(
    overview: View,
    state: &AppState,
    fonts: &Fonts,
    switch: &Rc<Rankings>,
) -> View {
    let (watch, render, fade) = (switch.clone(), switch.clone(), switch.clone());
    let (key, state, fonts) = (state.clone(), state.clone(), fonts.clone());
    let cached = Rc::new(std::cell::Cell::new(None));
    let available_counters = cached.clone();
    let list = Rebuilder::new(
        revision_of(move || {
            let motion = key.settings().motion;
            let wakeups = watch.wakeups.advance(motion);
            let idle = watch.idle.advance(motion);
            let available = key.telemetry().and_then(|data| {
                data.latest()?;
                let sample = (data.generation(), key.hidden_pid());
                if let Some((last, flags)) = cached.get() {
                    if last == sample {
                        return Some(flags);
                    }
                }
                let flags = counters(&data, key.hidden_pid());
                cached.set(Some((sample, flags)));
                Some(flags)
            });
            if available.is_none() {
                cached.set(None);
            }
            (key.settings_version(), wakeups, idle, available)
        }),
        move || {
            let Some((_, flags)) = available_counters.get() else {
                return Box::new(agg_gui::Spacer::new()) as View;
            };
            ranking_card(&state, flags, &fonts, &render)
        },
    )
    .with_h_anchor(HAnchor::STRETCH);
    Box::new(
        Container::new()
            .with_fit_height(true)
            .with_h_anchor(HAnchor::STRETCH)
            .add(overview)
            .add(Box::new(
                agg_gui::widgets::Opacity::from_fn(
                    move || {
                        let alpha = fade.wakeups.level().abs();
                        if fade.wakeups.shown.get() {
                            alpha * fade.idle.level().abs()
                        } else {
                            alpha
                        }
                    },
                    Box::new(list),
                )
                .with_margin(agg_gui::Insets::from_sides(6., 6., 4., 6.))
                .with_h_anchor(HAnchor::STRETCH),
            )),
    )
}

fn ranking_card(state: &AppState, flags: Counters, fonts: &Fonts, switch: &Rc<Rankings>) -> View {
    use crate::ui::SecondaryButton as _;
    let style = state.settings();
    let wakeups = switch.wakeups.shown.get();
    let idle_available = wakeups && flags.idle;
    let idle = idle_available && switch.idle.shown.get();
    let (metric, channel, title) = if idle {
        (Metric::Idle, Channel::Thermals, "Package idle wakeups/sec")
    } else if wakeups {
        (Metric::Interrupt, Channel::Network, "Interrupt wakeups/sec")
    } else {
        (Metric::Demand, Channel::Energy, "Estimated energy demand")
    };
    let short = match metric {
        Metric::Demand => "Energy",
        Metric::Interrupt => "Wakeups/sec",
        Metric::Idle => "Idle/s",
    };
    let caption = |text: &str| -> View {
        Box::new(
            label(fonts, fonts.tr(text), 16.)
                .with_bold(true)
                .with_name("energy-heading")
                .with_ellipsis_if_clipped(true)
                .with_tooltip(fonts.tr(title)),
        )
    };
    let mut header = row()
        .with_gap(6.)
        .add_flex(ranking::caption(caption(title), caption(short)), 1.);
    if idle_available {
        let toggle = switch.clone();
        header = header.add(Box::new(
            agg_gui::Button::new(
                fonts.tr(if idle { "Interrupts" } else { "Idle/s" }),
                fonts.ui.clone(),
            )
            .secondary()
            .with_compact()
            .with_font_size(12.)
            .with_name("energy-idle")
            .with_tooltip(fonts.tr(if idle {
                "Interrupt wakeups/sec"
            } else {
                "Package idle wakeups/sec"
            }))
            .on_click(move || {
                toggle.idle.toggle(style.motion);
                agg_gui::animation::request_draw();
            }),
        ));
    }
    if wakeups || flags.interrupt {
        let toggle = switch.clone();
        let next = if wakeups { "Energy" } else { "Wakeups/sec" };
        header = header.add(Box::new(
            agg_gui::Button::new(fonts.tr(next), fonts.ui.clone())
                .secondary()
                .with_font_size(12.)
                .with_name("energy-switch")
                .on_click(move || {
                    toggle.wakeups.toggle(style.motion);
                    agg_gui::animation::request_draw();
                }),
        ));
    }
    let (key, state, fonts) = (state.clone(), state.clone(), fonts.clone());
    let rows = Rebuilder::new(
        move || key.telemetry().map_or(0, |data| data.generation()),
        move || {
            let Some(data) = state.telemetry() else {
                return Box::new(agg_gui::Spacer::new()) as View;
            };
            ranking_rows(&state, &data, &fonts, metric, channel)
        },
    )
    .with_h_anchor(HAnchor::STRETCH);
    let v = current_visuals();
    Box::new(
        Container::new()
            .with_fit_height(true)
            .with_background(v.window_fill)
            .with_border(v.separator, 1.0)
            .with_corner_radius(10.0)
            .with_padding(10.)
            .with_h_anchor(HAnchor::STRETCH)
            .add(Box::new(
                FlexColumn::new()
                    .with_h_anchor(HAnchor::STRETCH)
                    .with_gap(3.)
                    .add(Box::new(header))
                    .add(Box::new(rows)),
            )),
    )
}

fn ranking_rows(
    state: &AppState,
    data: &TelemetryState,
    fonts: &Fonts,
    metric: Metric,
    channel: Channel,
) -> View {
    let style = state.settings();
    let wakeups = !matches!(metric, Metric::Demand);
    let idle = matches!(metric, Metric::Idle);
    let color = ink(channel);
    let rows = ranked(data, state.hidden_pid(), metric);
    let peak = if wakeups {
        rows.first().map_or(0., |p| p.1)
    } else {
        100.
    };
    let level = |n: f64, peak: f64| {
        if peak > 0. {
            (100. * (n / peak)) as f32
        } else {
            0.
        }
    };
    let mut list = FlexColumn::new()
        .with_h_anchor(HAnchor::STRETCH)
        .with_gap(3.);
    if rows.is_empty() {
        list = list.add(Box::new(
            label(
                fonts,
                fonts.tr(if wakeups {
                    "No wakeup rates available"
                } else {
                    "No process estimates available"
                }),
                13.,
            )
            .with_dim(true),
        ));
    }
    let previous = data.previous.as_ref().and_then(|s| s.processes.value());
    let old_peak = if wakeups {
        previous
            .into_iter()
            .flat_map(|t| t.iter())
            .filter(|p| !p.is_exited() && Some(p.key.pid) != state.hidden_pid())
            .filter_map(|p| value(p, metric))
            .fold(0., f64::max)
    } else {
        100.
    };
    for (i, (p, score)) in rows.iter().enumerate() {
        let key = p.key;
        let from = previous
            .and_then(|table| table.get(&key))
            .filter(|old| !old.is_exited())
            .and_then(|old| value(old, metric))
            .map(|n| Reading::Value(level(n, old_peak)))
            .unwrap_or_default();
        let bar = Display::meter(channel, Reading::Value(level(*score, peak)), false)
            .with_resource_colors(style.colored)
            .with_sample_transition(from, style.motion, data.sampled_at);
        let line = row()
            .with_padding(4.)
            .add_flex(
                Box::new(
                    label(fonts, &p.name, 13.)
                        .with_name(format!("energy-name-{i}"))
                        .with_h_anchor(HAnchor::STRETCH)
                        .with_ellipsis_if_clipped(true),
                ),
                2.,
            )
            .add(Box::new(
                SizedBox::new().with_width(72.).with_child(Box::new(
                    label(fonts, format!("PID {}", key.pid), 11.5)
                        .with_name(format!("energy-pid-{i}"))
                        .with_dim(true)
                        .with_h_anchor(HAnchor::STRETCH)
                        .with_align(LabelAlign::Right),
                )),
            ))
            .add_flex(Box::new(bar), 1.8)
            .add(Box::new(
                SizedBox::new()
                    .with_width(if wakeups { 62. } else { 54. })
                    .with_child(Box::new(
                        readout(
                            fonts,
                            style,
                            if wakeups {
                                ranking::event_rate(*score)
                            } else {
                                format!("{score:.1}")
                            },
                            14.,
                        )
                        .with_h_anchor(HAnchor::STRETCH)
                        .with_align(LabelAlign::Right)
                        .with_color(color)
                        .with_name(format!("energy-score-{i}")),
                    )),
            ));
        // Keep hit targets fixed while new identities fade in. A reused PID
        // must never inherit the previous occupant's bar or position.
        let line: View = match (data.sampled_at, previous) {
            (Some(at), Some(_)) if !from.is_value() => {
                let fade = std::cell::RefCell::new(
                    crate::ui::instruments::transition::Transition::at(0.55, 1., style.motion, at),
                );
                Box::new(
                    agg_gui::widgets::Opacity::from_fn(
                        move || fade.borrow_mut().tick(),
                        Box::new(line),
                    )
                    .with_h_anchor(HAnchor::STRETCH)
                    .with_v_anchor(VAnchor::STRETCH),
                )
            }
            _ => Box::new(line),
        };
        let open = state.clone();
        list = list.add(fixed(
            29.,
            Box::new(
                Clickable::new(line)
                    .with_name(format!("energy-process-{i}"))
                    .with_tooltip(format!("{} {} ({})", fonts.tr("Inspect"), p.name, key.pid))
                    .with_corner_radius(5.)
                    .with_h_anchor(HAnchor::STRETCH)
                    .with_v_anchor(VAnchor::STRETCH)
                    .on_click(move || open.show_process(key)),
            ),
        ));
    }
    let note = fonts.tr(if idle {
        "Wakeups that bring the CPU out of idle."
    } else if wakeups {
        "Bars compare interrupt wakeups per second with the busiest visible process."
    } else {
        "CPU plus available GPU, disk and network activity. The highest score is 100."
    });
    list = list.add(Box::new(
        label(fonts, note, 12.)
            .with_dim(true)
            .with_h_anchor(HAnchor::STRETCH)
            .with_ellipsis_if_clipped(true)
            .with_tooltip(note)
            .with_name("energy-note"),
    ));
    Box::new(list)
}
