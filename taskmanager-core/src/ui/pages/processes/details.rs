//! Live details and confirmed actions. The confirmation captures both the PID
//! and creation stamp. A newer snapshot must still contain that same live row.

use super::*;
use crate::format::format_rate;
use crate::ui::SecondaryButton as _;
use actions::Action;

pub(super) fn build(b: &Rc<Browser>, fonts: &Fonts) -> View {
    let latest = b.latest.borrow();
    let table = latest.as_ref().and_then(|s| s.processes.value());
    let selected = b
        .state
        .selected_process()
        .filter(|k| Some(k.pid) != b.state.hidden_pid());
    let Some(p) = selected.and_then(|k| table?.get(&k)) else {
        let message = if selected.is_some() {
            "The selected process is no longer listed."
        } else if table.is_none() {
            "Process information is unavailable."
        } else if b.rows.borrow().is_empty() {
            "No processes match your filter."
        } else if b.query.borrow().users {
            "Expand an owner to inspect live processes. A + marks a partial total. Memory sums may include shared pages."
        } else {
            "Select a process to inspect its resource use."
        };
        if let Some(s) = &b.sessions {
            return s.panel(fonts, fonts.tr(message));
        }
        if selected.is_none() {
            if let Some(view) = table.and_then(|t| rankings::build(b, fonts, t)) {
                return view;
            }
        }
        return card(
            column().add(Box::new(
                label(fonts, fonts.tr(message), 14.)
                    .with_dim(true)
                    .with_name("process-empty"),
            )),
        );
    };
    let title = format!("{}  ({})", p.name, p.key.pid);
    let mut heading = row()
        .with_gap(4.)
        .add(icons::view(
            &b.icons,
            &b.state,
            fonts,
            latest.as_ref(),
            p.key,
            22.,
        ))
        .add_flex(
            Box::new(
                label(fonts, &title, 18.)
                    .with_ellipsis_mode(agg_gui::EllipsisMode::Middle)
                    .with_tooltip(&title)
                    .with_name("process-title"),
            ),
            1.,
        );
    if b.confirm.get().is_none() {
        heading = heading.add(properties::button(b, fonts));
        for (action, id) in [
            (Action::Copy, "process-copy"),
            (Action::Reveal, "process-reveal"),
        ] {
            heading = action_button(heading, b, fonts, p, action, id);
        }
    }
    let mut message = b.message.borrow().clone();
    if !p.is_exited()
        && p.key.pid.0 > 1
        && latest.as_ref().is_some_and(|s| s.process_count.is_value())
    {
        if let Some(services) = b.state.services() {
            let key = p.key;
            let window = services.closes_window();
            let normal = if window { "Close window" } else { "End task" };
            if let Some((target, force)) = b.confirm.get().filter(|(k, _)| *k == key) {
                let action = if force { "Force quit" } else { normal };
                let spanish = fonts.language == crate::language::Language::Spanish;
                message = if spanish {
                    format!(
                        "¿{} para {} (PID {})? Se pueden perder cambios sin guardar.",
                        fonts.tr(action),
                        p.name,
                        p.key.pid
                    )
                } else {
                    format!(
                        "{action} for {} (PID {})? Unsaved work may be lost.",
                        p.name, p.key.pid
                    )
                };
                let cancel = b.clone();
                let confirm = b.clone();
                // Keep the confirmation away from the original buttons, so a double
                // click on either action cannot accept the confirmation.
                heading = row()
                    .add(Box::new(
                        Button::new(fonts.tr("Cancel"), fonts.ui.clone())
                            .on_click(move || cancel.select(Some(key)))
                            .with_name("process-cancel"),
                    ))
                    .add(Box::new(
                        Button::new(
                            if spanish {
                                "Confirmar".to_owned()
                            } else {
                                format!("Confirm {action}")
                            },
                            fonts.ui.clone(),
                        )
                        .on_click(move || {
                            if confirm.confirm.replace(None) != Some((target, force))
                                || confirm.state.selected_process() != Some(target)
                            {
                                return;
                            }
                            let live = confirm.state.telemetry().is_some_and(|data| {
                                data.latest().is_some_and(|s| {
                                    s.process_count.is_value()
                                        && s.processes
                                            .value()
                                            .and_then(|t| t.get(&target))
                                            .is_some_and(|p| !p.is_exited())
                                })
                            });
                            *confirm.message.borrow_mut() = if !live {
                                "This process is no longer available.".into()
                            } else {
                                match services.end_process(target, force) {
                                    Ok(()) if window && !force => {
                                        "Close requested. The application may ask you to save."
                                            .into()
                                    }
                                    Err(crate::ActionError::Unsupported) if window && !force => {
                                        "No application window is available to close.".into()
                                    }
                                    Ok(()) => "Termination requested.".into(),
                                    Err(e) if spanish => {
                                        format!("No se pudo finalizar el proceso — {e}.")
                                    }
                                    Err(e) => format!("Could not end the process — {e}."),
                                }
                            };
                            confirm.change();
                        })
                        .with_name("process-confirm"),
                    ))
                    .add_flex(
                        Box::new(
                            label(fonts, &title, 18.)
                                .with_ellipsis_mode(agg_gui::EllipsisMode::Middle)
                                .with_name("process-title"),
                        ),
                        1.,
                    );
            } else {
                for (action, id) in [
                    (Action::End, "process-end"),
                    (Action::Force, "process-force"),
                ] {
                    heading = action_button(heading, b, fonts, p, action, id);
                }
            }
        }
    }
    let path = p
        .exe
        .as_deref()
        .unwrap_or(fonts.tr("Executable path unavailable"));
    let text = if message.is_empty() {
        path
    } else {
        fonts.tr(&message)
    };
    let elide = if message.is_empty() {
        agg_gui::EllipsisMode::PathMiddle
    } else {
        agg_gui::EllipsisMode::End
    };
    let mut body = column().with_gap(6.).add(Box::new(heading)).add(Box::new(
        label(fonts, text, 12.)
            .with_tooltip(text)
            .with_h_anchor(HAnchor::STRETCH)
            .with_ellipsis_mode(elide)
            .with_name("process-path"),
    ));
    let mut grid = row().with_gap(6.).with_v_anchor(VAnchor::STRETCH);
    let stats = [
        (
            "Identity",
            match &p.user {
                Reading::Value(name) => name.clone(),
                Reading::Unavailable => fonts.tr("Unavailable").into(),
                Reading::Unsupported => "—".into(),
            },
            fonts.tr(&format!("{:?}", p.status)).to_owned(),
        ),
        (
            "Lifetime",
            format!(
                "{}  {}",
                fonts.tr("Threads"),
                fonts.tr(&display(p.threads, |v| v.to_string()))
            ),
            format!(
                "{}  {}",
                fonts.tr("Parent"),
                p.parent.map_or_else(|| "—".into(), |p| p.to_string())
            ),
        ),
        (
            "Processor",
            fonts
                .tr(&percent(p.cpu_pct.map(|v| v * b.state.process_scale())))
                .to_owned(),
            fonts
                .tr(&display(p.cpu_time, properties::cpu_duration))
                .to_owned(),
        ),
    ];
    let style = b.state.settings();
    for (name, a, c) in stats {
        let mut stack = column()
            .with_gap(3.)
            .add(Box::new(label(fonts, fonts.tr(name), 12.).with_dim(true)));
        for (index, value) in [a, c].into_iter().enumerate() {
            let mut text = if name == "Identity" && index == 1 {
                label(fonts, &value, 12.).with_name("process-status")
            } else {
                readout(fonts, style, &value, 12.)
            }
            .with_h_anchor(HAnchor::STRETCH)
            .with_ellipsis_if_clipped(true);
            let mut hint = value;
            if name == "Processor" && index == 1 {
                text = text.with_name("process-cpu-time");
                if let Some(times) = p.cpu_split {
                    hint = format!(
                        "{}  {hint} · {}  {} · {}  {}",
                        fonts.tr("CPU time"),
                        fonts.tr("User time"),
                        properties::cpu_duration(times.user),
                        fonts.tr("Kernel time"),
                        properties::cpu_duration(times.kernel)
                    );
                }
            }
            stack = stack.add(Box::new(text.with_tooltip(hint)));
        }
        grid = grid.add_flex(Box::new(stack), 1.);
    }
    // Choose one format per column so both directions stay aligned. Keep
    // the full wording on hover even when the labels switch on resize.
    let compact = |value: &str| {
        if value == fonts.tr("Unavailable") {
            fonts.tr("N/A").to_owned()
        } else {
            value.replace("/sec", "/s")
        }
    };
    let peak = fonts.tr(&display(p.peak_memory, format_bytes)).to_owned();
    let memory = fonts.tr(&display(p.memory, format_bytes)).to_owned();
    let rate = |id, name, short: char, reading| {
        let value = fonts.tr(&display(reading, format_rate)).to_owned();
        (
            id,
            format!("{}  {value}", fonts.tr(name)),
            format!("{short} {}", compact(&value)),
        )
    };
    let spanish = fonts.language == crate::language::Language::Spanish;
    for (name, widest, lines) in [
        (
            "Memory",
            format!("{}  1023.9 MB", fonts.tr("Peak")),
            [
                ("process-memory", memory.clone(), compact(&memory)),
                (
                    "process-peak",
                    format!("{}  {peak}", fonts.tr("Peak")),
                    format!("{} {}", fonts.tr("Max"), compact(&peak).replace(' ', "")),
                ),
            ],
        ),
        (
            "Disk I/O",
            format!("{}  88.8 MB/sec", fonts.tr("Write")),
            [
                rate(
                    "process-disk-read",
                    "Read",
                    if spanish { 'L' } else { 'R' },
                    p.disk_read_bps,
                ),
                rate(
                    "process-disk-write",
                    "Write",
                    if spanish { 'E' } else { 'W' },
                    p.disk_write_bps,
                ),
            ],
        ),
        (
            "Network",
            format!("{}  88.8 MB/sec", fonts.tr("Out")),
            [
                rate(
                    "process-net-in",
                    "In",
                    crate::fonts::fa::ARROW_DOWN,
                    p.net_rx_bps,
                ),
                rate(
                    "process-net-out",
                    "Out",
                    crate::fonts::fa::ARROW_UP,
                    p.net_tx_bps,
                ),
            ],
        ),
    ] {
        let pair = |short: bool| -> View {
            let mut stack = FlexColumn::new()
                .with_h_anchor(HAnchor::STRETCH)
                .with_fit_width(true)
                .with_gap(3.);
            for (id, full, small) in &lines {
                stack = stack.add(Box::new(
                    readout(
                        fonts,
                        style,
                        if short { small } else { full },
                        if short { 11. } else { 12. },
                    )
                    .with_h_anchor(HAnchor::STRETCH)
                    .with_name(*id)
                    .with_tooltip(full)
                    .with_ellipsis_if_clipped(true),
                ));
            }
            Box::new(stack)
        };
        let stack = column()
            .with_gap(3.)
            .add(Box::new(label(fonts, fonts.tr(name), 12.).with_dim(true)))
            .add(ranking::caption_with_reserve(
                pair(false),
                pair(true),
                agg_gui::measure_text_metrics(&fonts.display(style), &widest, 12.).width,
            ));
        grid = grid.add_flex(Box::new(stack), 1.);
    }
    body = body.add(performance::fixed(68., Box::new(grid)));
    body = properties::append(body, b, fonts, p);
    card(body)
}

impl Browser {
    pub(super) fn poll_reveal(&self) {
        use std::sync::mpsc::TryRecvError;
        let result = self.reveal.borrow().as_ref().map(|rx| rx.try_recv());
        let message = match result {
            None => return,
            Some(Err(TryRecvError::Empty)) => {
                agg_gui::animation::request_draw_after(std::time::Duration::from_millis(80));
                return;
            }
            Some(Ok(Ok(()))) => String::new(),
            Some(Ok(Err(e))) => format!(
                "{} — {e}",
                self.state
                    .settings()
                    .language
                    .text("Could not reveal executable")
            ),
            Some(Err(TryRecvError::Disconnected)) => "File manager unavailable".into(),
        };
        self.reveal.borrow_mut().take();
        *self.message.borrow_mut() = message;
        self.version.set(self.version.get().wrapping_add(1));
    }
}

pub(super) fn icon_button(f: &Fonts, glyph: char, title: &str) -> Button {
    Button::new("", f.ui.clone())
        .with_icon_sized(glyph, f.icons.clone(), 14.)
        .with_compact()
        .with_min_size(agg_gui::Size::new(28., 24.))
        .with_tooltip(f.tr(title))
        .secondary()
}

fn action_button(
    heading: FlexRow,
    b: &Rc<Browser>,
    f: &Fonts,
    p: &ProcessRow,
    action: Action,
    id: &str,
) -> FlexRow {
    let Some(title) = action.title(b, p) else {
        return heading;
    };
    let key = p.key;
    let browser = b.clone();
    let enabled = action != Action::Reveal || b.reveal.borrow().is_none();
    // Destructive actions keep their labels at every window width.
    let button = match action {
        Action::Copy if b.motion.properties.compact.get() => {
            icon_button(f, crate::fonts::fa::FILES_O, title)
        }
        Action::Reveal if b.motion.properties.compact.get() => {
            icon_button(f, crate::fonts::fa::FOLDER_OPEN, title)
        }
        _ => Button::new(f.tr(title), f.ui.clone()).secondary(),
    };
    heading.add(Box::new(
        button
            .with_name(id)
            .with_enabled_fn(move || enabled)
            .on_click(move || action.invoke(&browser, key)),
    ))
}
