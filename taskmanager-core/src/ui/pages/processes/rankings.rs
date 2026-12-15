//! Fill the unselected details area from the same filtered, unfolded rows
//! as the table. A click resolves the identity again after any live resort.
use super::*;
use crate::process::FaultKind;
pub(super) fn build(b: &Rc<Browser>, f: &Fonts, table: &crate::ProcessTable) -> Option<View> {
    let rows = b.rows.borrow();
    if rows.is_empty() {
        return None;
    }
    let live = rows
        .iter()
        .filter_map(|e| table.get(&e.key()?))
        .filter(|p| !p.is_exited());
    // Capability follows the snapshot, so a filter that excludes every
    // readable task can still be cleared or switched back to CPU.
    let supported = table.iter().any(|p| {
        !p.is_exited() && (p.context_switches.is_value() || p.switches_per_sec.is_value())
    });
    let switches = supported && b.motion.context.shown.get();
    let (first, metric) = if switches {
        (
            leaders(live.clone(), |p| {
                p.switches_per_sec
                    .into_value()
                    .filter(|n| n.is_finite() && *n >= 0.)
            }),
            Metric::Switches,
        )
    } else {
        (
            leaders(live.clone(), |p| {
                p.cpu_pct.into_value().filter(|n| n.is_finite() && *n >= 0.)
            }),
            Metric::Cpu,
        )
    };
    let faults = b.motion.ranking.shown.get();
    let kind = faults
        .then(|| {
            table
                .iter()
                .filter(|p| !p.is_exited())
                .find_map(|p| p.fault_detail.map(|detail| detail.kind))
        })
        .flatten();
    let (other, second) = if faults {
        let metric = Metric::Faults(kind.filter(|_| b.motion.subset.shown.get()));
        (leaders(live, |p| metric.score(p)), metric)
    } else {
        (leaders(live, |p| p.memory.into_value()), Metric::Memory)
    };
    if first.is_empty() && other.is_empty() && !faults && !switches {
        return None;
    }
    let owner = b.clone();
    let left = agg_gui::widgets::Opacity::from_fn(
        move || {
            if supported {
                owner.motion.context.level().abs()
            } else {
                1.
            }
        },
        list(b, f, &first, metric, supported, None),
    )
    .with_h_anchor(HAnchor::STRETCH)
    .with_v_anchor(VAnchor::STRETCH);
    let owner = b.clone();
    let right = agg_gui::widgets::Opacity::from_fn(
        move || {
            owner.motion.ranking.level().abs()
                * if kind.is_some() {
                    owner.motion.subset.level().abs()
                } else {
                    1.
                }
        },
        list(b, f, &other, second, true, kind),
    )
    .with_h_anchor(HAnchor::STRETCH)
    .with_v_anchor(VAnchor::STRETCH);
    let cards = row()
        .with_v_anchor(VAnchor::STRETCH)
        .add_flex(Box::new(left), 1.)
        .add_flex(Box::new(right), 1.);
    Some(Box::new(cards))
}

fn leaders<'a, T: PartialOrd>(
    rows: impl Iterator<Item = &'a ProcessRow>,
    value: impl Fn(&ProcessRow) -> Option<T>,
) -> Vec<&'a ProcessRow> {
    let mut top = Vec::with_capacity(4);
    for p in rows {
        let Some(score) = value(p) else { continue };
        let key = (std::cmp::Reverse(score), p.key);
        let at = top.partition_point(|(other, _)| *other < key);
        if at < 3 {
            top.insert(at, (key, p));
            top.truncate(3);
        }
    }
    top.into_iter().map(|(_, p)| p).collect()
}

#[derive(Clone, Copy)]
enum Metric {
    Cpu,
    Switches,
    Memory,
    Faults(Option<FaultKind>),
}

impl Metric {
    fn score(self, p: &ProcessRow) -> Option<f64> {
        if p.is_exited() {
            return None;
        }
        let value = match self {
            Self::Cpu => f64::from(p.cpu_pct.into_value()?),
            Self::Memory => p.memory.into_value()? as f64,
            Self::Switches => p.switches_per_sec.into_value()?,
            Self::Faults(None) => p.faults_per_sec.into_value()?,
            Self::Faults(Some(kind)) => p.fault_detail.filter(|d| d.kind == kind)?.per_sec?,
        };
        (value.is_finite() && value >= 0.).then_some(value)
    }

    fn relative(self, p: &ProcessRow, peak: f64) -> Reading<f32> {
        self.score(p)
            .map(|v| {
                if peak > 0. {
                    (v / peak * 100.) as f32
                } else {
                    0.
                }
            })
            .into()
    }
}

fn list(
    b: &Rc<Browser>,
    f: &Fonts,
    rows: &[&ProcessRow],
    metric: Metric,
    toggle: bool,
    kind: Option<FaultKind>,
) -> View {
    let (title, id, channel, next) = match metric {
        Metric::Cpu => ("Top CPU processes", "cpu", Channel::Cpu, "Switches/sec"),
        Metric::Switches => (
            "Most context switches/sec",
            "switches",
            Channel::Network,
            "CPU",
        ),
        Metric::Faults(Some(kind)) => (
            faults::rate_title(kind),
            "subset",
            Channel::Thermals,
            "Memory",
        ),
        Metric::Faults(None) => (
            "Most page faults/sec",
            "faults",
            Channel::Thermals,
            "Memory",
        ),
        Metric::Memory => (
            "Top memory processes",
            "memory",
            Channel::Memory,
            "Faults/sec",
        ),
    };
    let color = ink(channel);
    let compact = match metric {
        Metric::Cpu => "CPU",
        Metric::Memory => "Memory",
        Metric::Switches => "Switches/sec",
        Metric::Faults(None) => "Faults/sec",
        Metric::Faults(Some(kind)) => faults::short_rate(kind),
    };
    let mut heading = row()
        .with_gap(7.)
        .add(line_key(color, false))
        .add_flex(caption(f, id, title, compact), 1.);
    if toggle {
        use crate::ui::SecondaryButton as _;
        if let Some(kind) = kind {
            let owner = b.clone();
            let title = if b.motion.subset.shown.get() {
                "All faults"
            } else {
                faults::short_rate(kind)
            };
            heading = heading.add(Box::new(
                Button::new(f.tr(title), f.ui.clone())
                    .secondary()
                    .with_compact()
                    .with_name("rank-subset")
                    .with_font_size(12.)
                    .with_tooltip(f.tr(faults::toggle_hint(kind, b.motion.subset.shown.get())))
                    .on_click(move || owner.toggle_faults()),
            ));
        }
        let owner = b.clone();
        let left = matches!(metric, Metric::Cpu | Metric::Switches);
        heading = heading.add(Box::new(
            Button::new(f.tr(next), f.ui.clone())
                .secondary()
                .with_name(if left {
                    "rank-context-toggle"
                } else {
                    "rank-switch"
                })
                .with_font_size(12.)
                .on_click(move || {
                    let switch = if left {
                        &owner.motion.context
                    } else {
                        &owner.motion.ranking
                    };
                    switch.toggle(owner.state.settings().motion);
                    owner.change();
                }),
        ));
    }
    let mut body = column().with_gap(4.).add(performance::fixed(
        24.,
        Box::new(heading.with_v_anchor(VAnchor::STRETCH)),
    ));
    if rows.is_empty() {
        body = body.add(Box::new(label(f, f.tr("Unavailable"), 13.).with_dim(true)));
    }
    let data = b.state.telemetry();
    let previous = data
        .as_ref()
        .and_then(|d| d.previous.as_deref())
        .and_then(|s| s.processes.value());
    let peak = rows
        .first()
        .and_then(|p| metric.score(p))
        .unwrap_or_default();
    // Apply today's filter to both samples, then match each bar by identity.
    // A row moving into first place must not inherit the old leader's fill.
    let old_peak = previous.map_or(0., |t| {
        b.rows
            .borrow()
            .iter()
            .filter_map(|entry| metric.score(t.get(&entry.key()?)?))
            .fold(0., f64::max)
    });
    for (index, p) in rows.iter().enumerate() {
        let value = match metric {
            Metric::Cpu => percent(p.cpu_pct.map(|v| v * b.state.process_scale())),
            Metric::Switches => display(p.switches_per_sec, ranking::event_rate),
            Metric::Faults(_) => display(metric.score(p).into(), ranking::event_rate),
            Metric::Memory => display(p.memory, format_bytes),
        };
        let key = p.key;
        let from = previous
            .and_then(|t| t.get(&key))
            .map(|old| metric.relative(old, old_peak))
            .unwrap_or_default();
        let bar = crate::ui::instruments::Display::meter(channel, metric.relative(p, peak), false)
            .with_meter_color(color)
            .with_sample_transition(
                from,
                b.state.settings().motion,
                data.as_ref().and_then(|d| d.sampled_at),
            )
            .with_name(format!("rank-{id}-meter-{index}"));
        let browser = b.clone();
        let content = row()
            .with_v_anchor(VAnchor::STRETCH)
            .with_padding(4.)
            .with_gap(5.)
            .add(icons::view(
                &b.icons,
                &b.state,
                f,
                b.latest.borrow().as_ref(),
                key,
                18.,
            ))
            .with_background(color.with_alpha(if index == 0 { 0.09 } else { 0.035 }))
            .add_flex(
                Box::new(
                    label(f, &p.name, 13.)
                        .with_h_anchor(HAnchor::STRETCH)
                        .with_ellipsis_if_clipped(true),
                ),
                1.,
            )
            .add(Box::new(
                label(f, format!("PID {}", key.pid), 12.)
                    .with_name(format!("rank-{id}-pid-{index}"))
                    .with_dim(true),
            ))
            .add(Box::new(
                SizedBox::new()
                    .with_width(83.)
                    .with_v_anchor(VAnchor::STRETCH)
                    .with_child(Box::new(
                        column()
                            .with_gap(1.)
                            .add_flex(
                                Box::new(
                                    readout(f, b.state.settings(), &value, 13.)
                                        .with_name(format!("rank-{id}-value-{index}"))
                                        .with_color(color)
                                        .with_h_anchor(HAnchor::STRETCH)
                                        .with_align(agg_gui::LabelAlign::Right),
                                ),
                                1.,
                            )
                            .add(performance::fixed(6., Box::new(bar))),
                    )),
            ));
        body = body.add_flex(
            Box::new(
                Clickable::new(Box::new(content))
                    .with_h_anchor(HAnchor::STRETCH)
                    .with_v_anchor(VAnchor::STRETCH)
                    .with_name(format!("rank-{id}-{index}"))
                    .with_tooltip(format!("{} {} (PID {})", f.tr("Inspect"), p.name, key.pid))
                    .on_click(move || {
                        let index = browser
                            .rows
                            .borrow()
                            .iter()
                            .position(|e| e.key() == Some(key));
                        if index.is_some() {
                            browser.scroll.set(index);
                            browser.select(Some(key));
                            agg_gui::focus::request_focus(actions::FOCUS);
                        }
                    }),
            ),
            1.,
        );
    }
    card(body)
}

// Keep the unit visible beside both switches. Measure the actual localized
// title in the available space, including during a sidebar transition.
fn caption(f: &Fonts, id: &str, full: &str, short: &str) -> View {
    let hint = format!(
        "{} · {}",
        f.tr(full),
        f.tr("Bars compare each reading with the highest matching value.")
    );
    let make = |text: &str| -> View {
        Box::new(
            label(f, f.tr(text), 15.)
                .with_ellipsis_if_clipped(true)
                .with_name(format!("rank-{id}-title"))
                .with_tooltip(&hint),
        )
    };
    ranking::caption(make(full), make(short))
}
