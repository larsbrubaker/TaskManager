//! Live min/max readings and session recording transport.
use super::{performance::fixed, *};
use crate::ui::SecondaryButton as _;
use crate::{fonts::fa, state::recorder::PlaybackRate};
use crate::{
    state::diagnostics::Diagnostics,
    ui::instruments::{Display, LinkedCursor, TraceGraph},
    History,
};
use agg_gui::{Button, Rebuilder, SizedBox, Slider};

pub fn build(state: &AppState, fonts: &Fonts) -> View {
    let (key, s, f) = (state.clone(), state.clone(), fonts.clone());
    if state.page() == crate::Page::PowerFreq {
        let reset = s.clone();
        let mut toolbar = row().with_v_anchor(VAnchor::STRETCH).add_flex(
            Box::new(label(
                &f,
                if s.replaying() {
                    f.tr("Recorded ranges through the selected sample")
                } else {
                    f.tr("Sensor ranges since launch or last reset")
                },
                15.,
            )),
            1.,
        );
        if !s.replaying() {
            toolbar = toolbar.add(Box::new(
                Button::new(f.tr("Reset ranges"), f.ui.clone())
                    .with_name("reset-ranges")
                    .on_click(move || reset.edit_diagnostics(Diagnostics::reset)),
            ));
        }
        return super::power::build(state, fonts, Box::new(toolbar));
    }
    let (key2, s2, f2) = (key.clone(), s.clone(), f.clone());
    let transport = Rebuilder::new(
        move || {
            let d = key.diagnostics();
            u64::from(d.recording) + 2 * u64::from(d.cursor.is_some()) + 4 * d.tape.len() as u64
        },
        move || transport(&s, &f),
    )
    .with_h_anchor(HAnchor::STRETCH);
    let cursor = LinkedCursor::default();
    let charts = Rebuilder::new(
        move || key2.diagnostics().version,
        move || charts(&s2, &f2, &cursor),
    )
    .with_h_anchor(HAnchor::STRETCH)
    .with_v_anchor(VAnchor::STRETCH);
    let mut body = column()
        .with_padding(12.)
        .with_gap(6.)
        .add(Box::new(transport));
    if state.trace_files().is_some() {
        let (key, s, f) = (state.clone(), state.clone(), fonts.clone());
        let files = Rebuilder::new(
            move || {
                let d = key.diagnostics();
                key.trace_files().map_or(0, |x| x.0) * 4
                    + 2 * u64::from(d.recording)
                    + u64::from(d.tape.is_empty())
            },
            move || file_bar(&s, &f),
        )
        .with_h_anchor(HAnchor::STRETCH)
        .with_v_anchor(VAnchor::STRETCH);
        body = body.add(fixed(30., Box::new(files)));
    }
    Box::new(body.add_flex(Box::new(charts), 1.))
}

fn file_bar(s: &AppState, f: &Fonts) -> View {
    let (_, pending, message) = s.trace_files().unwrap_or_default();
    let available = !pending && !s.diagnostics().recording;
    let mut bar = row().with_v_anchor(VAnchor::STRETCH);
    if available {
        let open = s.clone();
        bar = bar.add(Box::new(
            Button::new(f.tr("Open trace…"), f.ui.clone())
                .secondary()
                .with_name("flight-open")
                .with_v_anchor(VAnchor::CENTER)
                .on_click(move || open.trace_file(false)),
        ));
        if !s.diagnostics().tape.is_empty() {
            let save = s.clone();
            bar = bar.add(Box::new(
                Button::new(f.tr("Save trace…"), f.ui.clone())
                    .secondary()
                    .with_name("flight-save")
                    .with_v_anchor(VAnchor::CENTER)
                    .on_click(move || save.trace_file(true)),
            ));
        }
    }
    let text = if message.is_empty() {
        f.tr("Traces include processes, users, paths and reports viewed while recording.")
            .to_owned()
    } else {
        message
    };
    Box::new(
        bar.add_flex(
            Box::new(
                label(f, &text, 14.)
                    .with_tooltip(text)
                    .with_ellipsis_if_clipped(true)
                    .with_dim(true)
                    .with_name("flight-notice"),
            ),
            1.,
        ),
    )
}

// Rebuild just the play button. Replacing the scrubber when seeking pauses
// playback would drop the pointer capture midway through a drag.
fn playback(s: &AppState, f: &Fonts, bar: FlexRow) -> FlexRow {
    let step = |forward: bool| {
        let (icon, name, id) = if forward {
            (fa::STEP_FORWARD, "Next sample", "flight-next")
        } else {
            (fa::STEP_BACKWARD, "Previous sample", "flight-prev")
        };
        let (enabled, click) = (s.clone(), s.clone());
        Box::new(
            Button::new(icon.to_string(), f.icons.clone())
                .secondary()
                .with_compact()
                .with_v_anchor(VAnchor::CENTER)
                .with_min_size(agg_gui::Size::new(30., 24.))
                .with_tooltip(f.tr(name))
                .with_name(id)
                .with_enabled_fn(move || {
                    let d = enabled.diagnostics();
                    d.cursor
                        .is_some_and(|i| if forward { i + 1 < d.tape.len() } else { i > 0 })
                })
                .on_click(move || {
                    let current = click.cursor_cell().get();
                    click.seek(if forward { current + 1. } else { current - 1. });
                }),
        ) as View
    };
    let (key, state, fonts) = (s.clone(), s.clone(), f.clone());
    let play = Rebuilder::new(
        move || u64::from(key.diagnostics().playing),
        move || {
            let click = state.clone();
            let title = if state.diagnostics().playing {
                "Pause"
            } else {
                "Play"
            };
            Box::new(
                Button::new(fonts.tr(title), fonts.ui.clone())
                    .with_name("flight-play")
                    .with_h_anchor(HAnchor::STRETCH)
                    .with_v_anchor(VAnchor::CENTER)
                    .on_click(move || click.toggle_play()),
            )
        },
    )
    .with_h_anchor(HAnchor::STRETCH)
    .with_v_anchor(VAnchor::CENTER);
    let rate = s.clone();
    let speed = agg_gui::ComboBox::new(
        PlaybackRate::ALL
            .map(|r| format!("{}×", r.factor()))
            .to_vec(),
        s.playback_rate() as usize,
        f.ui.clone(),
    )
    .with_name("flight-speed")
    .with_tooltip(f.tr("Playback speed"))
    .with_h_anchor(HAnchor::STRETCH)
    .with_v_anchor(VAnchor::CENTER)
    .on_change(move |i| {
        if let Some(&r) = PlaybackRate::ALL.get(i) {
            rate.set_playback_rate(r);
        }
    });
    let slot = |width, child: View| {
        Box::new(
            SizedBox::fixed(width, 28.)
                .with_v_anchor(VAnchor::CENTER)
                .with_child(child),
        )
    };
    bar.add(step(false))
        .add(slot(72., Box::new(play)))
        .add(step(true))
        .add(slot(78., Box::new(speed)))
}

fn transport(s: &AppState, f: &Fonts) -> View {
    let d = s.diagnostics();
    let rec = s.clone();
    let mut bar = row().with_gap(6.).with_v_anchor(VAnchor::STRETCH);
    let (mode, ch) = if d.recording {
        ("RECORDING", Channel::Kernel)
    } else if d.cursor.is_some() {
        ("REPLAY", Channel::Memory)
    } else {
        ("LIVE", Channel::Cpu)
    };
    bar = bar.add(Box::new(
        label(f, f.tr(mode), 16.)
            .with_color(ink(ch))
            .with_name("flight-mode"),
    ));
    if d.cursor.is_none() {
        let mut facts = Vec::new();
        if let Some(t) = s.telemetry() {
            let m = t.machine();
            if let Some(name) = m.machine_name.value() {
                facts.push(name.clone());
            }
            if let Some(name) = m.cpu.brand.value() {
                facts.push(name.clone());
            }
            if m.cpu.logical_cores > 0 {
                facts.push(format!("{} {}", m.cpu.logical_cores, f.tr("logical CPUs")));
            }
        }
        let summary = facts.join("   ·   ");
        bar = bar.add_flex(
            Box::new(
                label(f, &summary, 14.)
                    .with_tooltip(summary)
                    .with_ellipsis_if_clipped(true)
                    .with_name("flight-machine"),
            ),
            1.,
        );
    }
    if let Some(index) = d.cursor {
        if d.tape.len() > 1 {
            bar = playback(s, f, bar);
            let scrub = s.clone();
            bar = bar.add_flex(
                Box::new(
                    Slider::new((index + 1) as f64, 1., d.tape.len() as f64, f.ui.clone())
                        .with_step(1.)
                        .with_v_anchor(VAnchor::CENTER)
                        .with_value_cell(s.cursor_cell())
                        .with_show_value(false)
                        .with_trailing_fill(true)
                        .on_change(move |v| scrub.seek(v))
                        .with_name("flight-scrub"),
                ),
                1.,
            );
        }
    }
    // Keep the slider and play controls together. The transport owns
    // the same widgets on both sides of the wrap point, including during
    // a drag or while a playback speed menu is open.
    let timeline = (d.cursor.is_some() && d.tape.len() > 1)
        .then(|| std::mem::replace(&mut bar, row().with_gap(6.).with_v_anchor(VAnchor::STRETCH)));
    let count = if d.tape.is_empty() {
        f.tr("Up to 3,600 samples").into()
    } else {
        format!("{} {}", d.tape.len(), f.tr("samples"))
    };
    let count = label(f, &count, 14.)
        .with_name("flight-count")
        .with_tooltip(count)
        .with_ellipsis_if_clipped(true);
    bar = if d.cursor.is_some() {
        bar.add_flex(
            Box::new(
                count
                    .with_h_anchor(HAnchor::STRETCH)
                    .with_align(agg_gui::LabelAlign::Right),
            ),
            1.,
        )
    } else {
        bar.add(Box::new(count))
    };
    if !d.recording && !d.tape.is_empty() {
        let replay = s.clone();
        bar = bar.add(Box::new(
            Button::new(
                if d.cursor.is_some() {
                    f.tr("Go live")
                } else {
                    f.tr("Replay")
                },
                f.ui.clone(),
            )
            .on_click(move || {
                replay.edit_diagnostics(|d| {
                    d.playing = false;
                    d.cursor = if d.cursor.is_some() {
                        None
                    } else {
                        d.tape.len().checked_sub(1)
                    }
                })
            })
            .with_name("flight-replay")
            .with_v_anchor(VAnchor::CENTER),
        ));
    }
    let title = if d.recording {
        "Stop"
    } else if d.tape.is_empty() {
        "Record"
    } else {
        "Replace recording"
    };
    let actions = bar.add(Box::new(
        Button::new(f.tr(title), f.ui.clone())
            .with_enabled_fn({
                let state = s.clone();
                move || {
                    state.can_toggle_recording()
                        && state.telemetry().is_some_and(|t| t.latest().is_some())
                }
            })
            .on_click(move || rec.toggle_recording())
            .with_name("flight-record")
            .with_v_anchor(VAnchor::CENTER),
    ));
    if let Some(timeline) = timeline {
        let mut groups = agg_gui::widgets::WeightedWrapRow::new(336., 30., 6.);
        groups.push(Box::new(timeline), 1.44);
        groups.push(Box::new(actions), 1.);
        Box::new(groups)
    } else {
        fixed(30., Box::new(actions))
    }
}

fn charts(s: &AppState, f: &Fonts, cursor: &LinkedCursor) -> View {
    let d = s.diagnostics();
    let mut body = column();
    let specs = [
        ("CPU", "%", Channel::Cpu),
        ("GPU 0", "%", Channel::Gpu),
        ("Neural engine 0", "%", Channel::Npu),
        ("System power", "W", Channel::Energy),
        ("CPU temperature", "°C", Channel::Thermals),
        ("Memory", "%", Channel::Memory),
        ("Kernel", "%", Channel::Kernel),
        ("Processes", "", Channel::Memory),
        ("Network in", "", Channel::Network),
        ("Network out", "", Channel::Energy),
        ("Media engines", "%", Channel::Disk),
        ("Media above VMIN", "%", Channel::Disk),
    ];
    // Use a consistent set of panels for the entire capture, even when
    // scrubbing back to a sample where a channel has a gap.
    let present = |idx: usize| {
        if d.cursor.is_some() {
            d.tape.iter().any(|v| v[idx].is_value())
        } else {
            d.live.iter().any(|v| v[idx].is_value())
        }
    };
    let mut ids = [0, 1, 2, 3, 4, 5];
    for (i, id) in ids.iter_mut().enumerate().take(5).skip(1) {
        if !present(i) {
            *id = i + 5;
        }
    }
    if present(10) {
        ids[3] = 10;
    } else if present(11) {
        ids[3] = 11;
    }
    let telemetry = s.telemetry();
    let sampled_at = telemetry.as_ref().and_then(|data| data.sampled_at);
    let timeline = telemetry
        .as_ref()
        .map(|d| d.timeline.clone())
        .unwrap_or_default();
    let v = crate::theme::visuals(true);
    let palette = ChannelPalette::for_look(true);
    for (pair, indices) in ids.chunks(2).enumerate() {
        let mut strip = row().with_v_anchor(VAnchor::STRETCH);
        for (j, &i) in indices.iter().enumerate() {
            let (title, unit, ch) = specs[i];
            let style = s.settings();
            let width = if style.compress {
                style.columns() * 4
            } else {
                style.columns() + 1
            };
            let mut history = History::new(width);
            // Absolute indices keep compression buckets anchored after the
            // live ring rolls over, and when scrubbing a longer recording.
            let total = d.cursor.map_or(d.live_count, |end| end as u64 + 1);
            history.pad_unavailable(total.saturating_sub(width as u64));
            if let Some(end) = d.cursor {
                for frame in &d.tape[end.saturating_sub(width - 1)..=end] {
                    history.push(frame[i]);
                }
            } else {
                for frame in d.live.iter().skip(d.live.len().saturating_sub(width)) {
                    history.push(frame[i]);
                }
            }
            let (prior, limit) = limits(i, &history, style);
            let value = history.latest().unwrap_or(Reading::Unavailable);
            let format_value = move |value| {
                display(value, |n: f32| {
                    if i == 4 {
                        crate::format::format_temperature(n.into(), style.temperature)
                    } else if matches!(i, 8 | 9) {
                        crate::format::format_rate(f64::from(n) * 1024.)
                    } else if i == 7 {
                        format!("{n:.0}")
                    } else {
                        format!("{n:.1} {unit}")
                    }
                })
            };
            let text = format_value(value);
            let color = if style.colored {
                palette.color(ch)
            } else {
                v.text_color
            };
            let slot = pair * 2 + j;
            let header = row()
                .add_flex(
                    Box::new(
                        label(f, f.tr(title), 16.)
                            .with_color(v.text_color)
                            .with_ellipsis_if_clipped(true)
                            .with_name(format!("flight-title-{slot}"))
                            .with_tooltip(f.tr(if i == 10 {
                                "Busiest video engine"
                            } else if i==11 { "Highest share of time above the minimum voltage floor across media blocks."
                            } else {
                                title
                            })),
                    ),
                    1.,
                )
                .add(Box::new(
                    readout(f, style, f.tr(&text), 17.)
                        .with_name(format!("flight-value-{slot}"))
                        .with_color(color),
                ));
            let graph = TraceGraph::new(ch)
                .on_dark_panel()
                .styled(style)
                .sampled(sampled_at);
            let graph = if i == 4 {
                // Keep small thermal changes legible, including during replay.
                graph.temperature(Some(&history), Some(f), true)
            } else {
                let (old, new) = (f64::from(prior), f64::from(limit));
                let graph = match i {
                    3 => graph.watt_axes(f, old, new),
                    7 => graph.count_axes(f, old, new),
                    // The diagnostic frame stores KiB/s. Only the labels
                    // need conversion to the shared byte-rate formatter.
                    8 | 9 => graph.rate_axes(f, old * 1024., new * 1024.),
                    _ => graph.percent_axes(f, false),
                };
                graph.with_scale(ch, Some(&history), old, new)
            };
            let end = d.cursor;
            let seek = end.map(|index| {
                let state = s.clone();
                Box::new(move |age: u64| {
                    if let Some(target) = index.checked_sub(age as usize) {
                        state.seek((target + 1) as f64);
                    }
                }) as Box<dyn Fn(u64)>
            });
            let graph = graph
                .inspect(f, &timeline, Some(&history))
                .link_cursor(cursor, slot, Some(Box::new(format_value)), seek)
                .with_name(format!("flight-plot-{slot}"));
            let units = telemetry
                .as_deref()
                .and_then(|data| unit_strip(i, data, f, style, ch));
            let meters = units.unwrap_or_else(|| {
                let previous = history.iter().rev().nth(1).unwrap_or_default();
                Box::new(
                    Display::meter(ch, value.map(|v| v * 100. / limit), false)
                        .on_dark_panel()
                        .with_resource_colors(style.colored)
                        .with_name(format!("flight-meter-{slot}"))
                        .with_sample_transition(
                            previous.map(|v| v * 100. / prior),
                            style.motion,
                            sampled_at,
                        ),
                )
            });
            strip = strip.add_flex(
                Box::new(
                    instrument_frame(color, v.window_fill)
                        .with_padding(9.)
                        .with_v_anchor(VAnchor::STRETCH)
                        .add(Box::new(
                            column()
                                .with_gap(4.)
                                .add(Box::new(header))
                                .add_flex(Box::new(graph), 1.)
                                .add(fixed(15., meters)),
                        )),
                ),
                1.,
            );
        }
        body = body.add_flex(Box::new(strip), 1.);
    }
    Box::new(
        Container::new()
            .with_background(v.bg_color)
            .with_corner_radius(12.)
            .with_h_anchor(HAnchor::STRETCH)
            .with_v_anchor(VAnchor::STRETCH)
            .with_padding(9.)
            .add(Box::new(body)),
    )
}

fn limits(index: usize, history: &History, style: crate::settings::Settings) -> (f32, f32) {
    match index {
        3 | 7..=9 => {
            let peak = |values: Vec<Reading<f32>>| {
                values
                    .into_iter()
                    .filter_map(Reading::into_value)
                    .fold(10f32, f32::max)
                    .ceil()
            };
            let (old, _) = history.previous_window(style.columns(), style.regions());
            (peak(old), peak(style.visible(history)))
        }
        4 => (110., 110.),
        _ => (100., 100.),
    }
}

/// A unit strip uses the same histories as Performance, including its gaps.
/// Keep a single total meter on machines too wide for legible per-core cells.
fn unit_strip(
    index: usize,
    data: &crate::TelemetryState,
    f: &Fonts,
    style: crate::settings::Settings,
    channel: Channel,
) -> Option<View> {
    let mut units = Vec::new();
    if index == 0 {
        let count = data.latest()?.cpu.per_cpu.len();
        if !(2..=32).contains(&count) {
            return None;
        }
        for i in 0..count {
            let history = data.history().get(&SeriesId::CpuCore(i))?;
            units.push((format!("core-{i}"), format!("CPU {i}"), history));
        }
    } else if index == 11 {
        units = media_floors(data, f);
    } else if matches!(index, 1 | 10) {
        let id = &data.latest()?.gpus.first()?.id;
        for key in data.history().ids() {
            let (name, title) = match key {
                SeriesId::GpuRenderer(g) if g == id && index == 1 => {
                    ("gpu-renderer".into(), "Renderer")
                }
                SeriesId::GpuTiler(g) if g == id && index == 1 => ("gpu-tiler".into(), "Tiler"),
                SeriesId::GpuQueue(g, kind) if g == id && kind.is_media() == (index == 10) => {
                    (format!("gpu-{kind:?}"), kind.label())
                }
                _ => continue,
            };
            units.push((name, f.tr(title).to_owned(), data.history().get(key)?));
        }
    }
    if units.is_empty() {
        return None;
    }
    let mut strip = row()
        .with_v_anchor(VAnchor::STRETCH)
        .with_gap(if units.len() > 16 { 2. } else { 5. });
    for (id, title, h) in units {
        let value = h.latest().unwrap_or_default();
        let prev = h.iter().rev().nth(1).unwrap_or_default();
        let meter = Display::meter(channel, value, false)
            .on_dark_panel()
            .with_resource_colors(style.colored)
            .with_sample_transition(prev, style.motion, data.sampled_at)
            .with_name(format!("flight-{id}"))
            .with_tooltip(format!("{title} · {}", f.tr(&percent(value))));
        strip = strip.add_flex(Box::new(meter), 1.);
    }
    Some(Box::new(strip))
}
