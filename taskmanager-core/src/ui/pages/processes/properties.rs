//! Expand details without remounting the search field or scrolling the table.
use super::*;
use agg_gui::{Event, Size};

use crate::format::format_count;
use crate::settings::Motion;
use crate::ui::instruments::Display;
use crate::ui::{instruments::transition::Transition, SecondaryButton as _};

const EXTRA: f64 = 144.;

#[derive(Default)]
pub(super) struct Panel {
    expanded: Cell<bool>,
    pub(super) compact: Cell<bool>,
    slide: RefCell<Option<Transition>>,
    height: Cell<f64>,
}

impl Panel {
    pub(super) fn target(&self, open: bool, mode: Motion) {
        self.expanded.set(open);
        self.slide.replace((mode != Motion::Off).then(|| {
            Transition::drawer_fraction(self.height.get() / EXTRA, f64::from(open), mode)
        }));
    }
    pub(super) fn opening(&self) -> bool {
        self.expanded.get() && self.slide.borrow().is_some()
    }
    fn tick(&self, mode: Motion) {
        let mut slide = self.slide.borrow_mut();
        if mode == Motion::Off {
            *slide = None;
        }
        let mut h = EXTRA * f64::from(self.expanded.get());
        if let Some(t) = slide.as_mut() {
            h = EXTRA * t.tick_with_motion(mode);
            if !t.is_animating() {
                *slide = None;
            }
        }
        self.height.set(h.round());
    }
}

// Keep the card and its controls mounted as the table gives up space. The
// container clips the incoming rows while their opacity follows its height.
struct Details {
    browser: Rc<Browser>,
    bounds: Rect,
    children: Vec<View>,
}

impl Details {
    fn deadline(&self) -> Option<web_time::Instant> {
        let motion = &self.browser.motion;
        motion
            .properties
            .slide
            .borrow()
            .as_ref()
            .and_then(Transition::deadline)
            .into_iter()
            .chain(motion.context.deadline())
            .chain(motion.ranking.deadline())
            .chain(motion.calls.deadline())
            .chain(motion.io_details.deadline())
            .chain(motion.memory.deadline())
            .chain(motion.page_ins.deadline())
            .chain(motion.subset.deadline())
            .min()
    }
}

impl Widget for Details {
    fn type_name(&self) -> &'static str {
        "ProcessDetails"
    }
    fn bounds(&self) -> Rect {
        self.bounds
    }
    fn set_bounds(&mut self, rect: Rect) {
        self.bounds = rect;
    }
    fn children(&self) -> &[View] {
        &self.children
    }
    fn children_mut(&mut self) -> &mut Vec<View> {
        &mut self.children
    }
    fn h_anchor(&self) -> HAnchor {
        HAnchor::STRETCH
    }
    fn needs_draw(&self) -> bool {
        self.deadline().is_some_and(|t| agg_gui::clock::now() >= t)
            || self.children.iter().any(|c| c.needs_draw())
    }
    fn next_draw_deadline(&self) -> Option<web_time::Instant> {
        crate::ui::instruments::transition::earliest_frame(self.deadline(), &self.children)
    }
    fn layout(&mut self, size: Size) -> Size {
        let b = &self.browser;
        b.refresh();
        let panel = &b.motion.properties;
        if panel.expanded.get()
            && !b
                .latest
                .borrow()
                .as_ref()
                .and_then(|s| s.processes.value())
                .is_some_and(|t| {
                    b.state
                        .selected_process()
                        .is_some_and(|k| t.get(&k).is_some())
                })
        {
            panel.target(false, Motion::Off);
        }
        // The localized action strip can take 500 points. Keep a further
        // 240 for the process identity and the card's padding.
        panel.compact.set(size.width < 740.);
        panel.tick(b.state.settings().motion);
        let h = 156. + panel.height.get();
        self.children[0].layout(Size::new(size.width, h));
        self.children[0].set_bounds(Rect::new(0., 0., size.width, h));
        Size::new(size.width, h)
    }
    fn paint(&mut self, _: &mut dyn DrawCtx) {}
    fn on_event(&mut self, _: &Event) -> EventResult {
        EventResult::Ignored
    }
}

pub(super) fn details(browser: &Rc<Browser>, fonts: &Fonts) -> View {
    let (key, b, f) = (browser.clone(), browser.clone(), fonts.clone());
    let card = Rebuilder::new(
        revision_of(move || {
            let mode = key.state.settings().motion;
            (
                key.version(),
                key.motion.context.advance(mode),
                key.motion.ranking.advance(mode),
                key.motion.subset.advance(mode),
                key.motion.calls.advance(mode),
                key.motion.io_details.advance(mode),
                key.motion.memory.advance(mode),
                key.motion.page_ins.advance(mode),
                key.motion.properties.height.get() > 0.,
                key.motion.properties.compact.get(),
            )
        }),
        move || details::build(&b, &f),
    )
    .with_h_anchor(HAnchor::STRETCH)
    .with_v_anchor(VAnchor::STRETCH);
    Box::new(Details {
        browser: browser.clone(),
        bounds: Rect::default(),
        children: vec![Box::new(card)],
    })
}

pub(super) fn button(browser: &Rc<Browser>, f: &Fonts) -> View {
    let b = browser.clone();
    let label = if b.motion.properties.expanded.get() {
        "Fewer details"
    } else {
        "Properties"
    };
    let button = if b.motion.properties.compact.get() {
        let icon = if b.motion.properties.expanded.get() {
            crate::fonts::fa::ARROW_DOWN
        } else {
            crate::fonts::fa::INFO_CIRCLE
        };
        details::icon_button(f, icon, label)
    } else {
        Button::new(f.tr(label), f.ui.clone()).secondary()
    };
    Box::new(button.with_name("process-properties").on_click(move || {
        b.motion.properties.target(
            !b.motion.properties.expanded.get(),
            b.state.settings().motion,
        );
        b.change();
    }))
}

fn started(ms: u64) -> Reading<String> {
    let Ok(t) = time::OffsetDateTime::from_unix_timestamp_nanos(i128::from(ms) * 1_000_000) else {
        return Reading::Unavailable;
    };
    Reading::Value(format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02} UTC",
        t.year(),
        u8::from(t.month()),
        t.day(),
        t.hour(),
        t.minute(),
        t.second()
    ))
}

pub(super) fn cpu_duration(d: std::time::Duration) -> String {
    if d.is_zero() || d.as_secs() > 0 {
        crate::format::format_duration_short(d)
    } else if d.as_millis() == 0 {
        "<1 ms".into()
    } else {
        format!("{} ms", d.as_millis())
    }
}

pub(super) fn append(
    mut body: FlexColumn,
    b: &Rc<Browser>,
    f: &Fonts,
    p: &ProcessRow,
) -> FlexColumn {
    if b.motion.properties.height.get() == 0. {
        return body;
    }
    let subset = p.fault_detail.filter(|_| b.motion.subset.shown.get());
    let has_messages = p.messages_sent.is_value() || p.messages_received.is_value();
    // Some kernels report system calls without storage byte accounting.
    // Show the available pair directly when there is nothing to switch to.
    let has_bytes = p.disk_total_read.is_value() || p.disk_total_written.is_value();
    let io_details = !has_bytes || b.motion.io_details.shown.get();
    let counts = p.io_syscalls.or(p.io_operations);
    let operations = counts.filter(|_| io_details);
    let count = |n| display(n, |v: u32| format_count(v.into()));
    // Keep both memory cells in the first column. Only offer a second
    // pair when it contains a reading, including a measured zero.
    let detail = p.memory_detail.filter(|_| !p.private_memory.is_value());
    let anon = detail.is_some_and(|m| m.anonymous.is_some() || m.swap.is_some());
    let mapped = detail.is_some_and(|m| m.file.is_some() || m.shared.is_some());
    let files = mapped && (!anon || b.motion.memory.shown.get());
    let mut values = vec![
        (
            "Architecture",
            "arch",
            display(p.arch.as_ref(), Clone::clone),
        ),
        (
            "Started",
            "start",
            display(p.started_unix_ms.and_then(started), |v| v),
        ),
        (
            "Priority",
            "priority",
            display(p.priority, |v| v.to_string()),
        ),
        (
            subset.map_or("Page faults", |d| faults::title(d.kind)),
            "faults",
            display(
                subset.map_or(p.page_faults, |d| Reading::Value(d.total)),
                format_count,
            ),
        ),
        match detail {
            Some(m) if files => (
                "Resident file mappings",
                "file",
                display(m.file.into(), format_bytes),
            ),
            Some(m) => (
                "Resident anonymous memory",
                "anon",
                display(m.anonymous.into(), format_bytes),
            ),
            None => (
                "Private memory",
                "private",
                display(p.private_memory, format_bytes),
            ),
        },
        (
            "Up time",
            "uptime",
            display(p.uptime_secs, |secs| {
                crate::format::format_duration_short(std::time::Duration::from_secs(secs))
            }),
        ),
        if let Some(ops) = operations {
            (
                if p.io_syscalls.is_some() {
                    "Read system calls since launch"
                } else {
                    "Read operations since launch"
                },
                "read-ops",
                format_count(ops[0]),
            )
        } else if has_messages && io_details {
            (
                "Task messages received since launch",
                "messages-received",
                count(p.messages_received),
            )
        } else {
            (
                "Total read",
                "read",
                display(p.disk_total_read, format_bytes),
            )
        },
        if let Some(ops) = operations {
            (
                if p.io_syscalls.is_some() {
                    "Write system calls since launch"
                } else {
                    "Write operations since launch"
                },
                "write-ops",
                format_count(ops[1]),
            )
        } else if has_messages && io_details {
            (
                "Task messages sent since launch",
                "messages-sent",
                count(p.messages_sent),
            )
        } else {
            (
                "Total written",
                "written",
                display(p.disk_total_written, format_bytes),
            )
        },
        (
            "Energy impact",
            "energy",
            display(p.energy_score, |v| format!("{v:.1} / 100")),
        ),
        ("GPU", "gpu", percent(p.gpu_pct)),
        ("NPU", "npu", percent(p.npu_pct)),
        (
            subset.map_or("Page faults/sec", |d| faults::rate_title(d.kind)),
            "fault-rate",
            display(
                subset.map_or(p.faults_per_sec, |d| d.per_sec.into()),
                ranking::event_rate,
            ),
        ),
    ];
    let can_switch = p.cpu_split.is_some() && (p.unix_calls.is_value() || p.mach_calls.is_value());
    let columns = if can_switch && b.motion.calls.shown.get() {
        values.insert(
            4,
            (
                "Unix system calls since launch",
                "unix-calls",
                count(p.unix_calls),
            ),
        );
        values.insert(
            9,
            (
                "Mach system calls since launch",
                "mach-calls",
                count(p.mach_calls),
            ),
        );
        5
    } else if let Some(times) = p.cpu_split {
        values.insert(4, ("User time", "user-time", cpu_duration(times.user)));
        values.insert(
            9,
            ("Kernel time", "kernel-time", cpu_duration(times.kernel)),
        );
        5
    } else {
        4
    };
    if let Some(m) = detail {
        values.insert(
            2 * columns,
            if files {
                (
                    "Resident shared memory",
                    "shmem",
                    display(m.shared.into(), format_bytes),
                )
            } else {
                (
                    "Private anonymous swap",
                    "swap",
                    display(m.swap.into(), format_bytes),
                )
            },
        );
    }
    if b.state.rank_wakeups().get()
        && b.state.rank_idle().get()
        && (p.idle_wakeups.is_value() || p.idle_wakeups_per_sec.is_value())
    {
        values.push((
            "Package idle wakeups/sec",
            "idle-wakeups",
            display(p.idle_wakeups_per_sec, ranking::event_rate),
        ));
    } else if p.interrupt_wakeups.is_value() || p.wakeups_per_sec.is_value() {
        values.push((
            "Wakeups/sec",
            "wakeups",
            display(p.wakeups_per_sec, ranking::event_rate),
        ));
    }
    let switches = p.context_switches.is_value() || p.switches_per_sec.is_value();
    let page_ins = p.page_ins.is_value() || p.page_ins_per_sec.is_value();
    if page_ins && (!switches || b.motion.page_ins.shown.get()) {
        values.push((
            "Page ins/sec",
            "page-in-rate",
            display(p.page_ins_per_sec, ranking::event_rate),
        ));
    } else if switches {
        values.push((
            "Switches/sec",
            "switch-rate",
            display(p.switches_per_sec, ranking::event_rate),
        ));
    }
    let style = b.state.settings();
    let data = b.state.telemetry();
    let old = data
        .as_ref()
        .and_then(|d| d.previous.as_deref())
        .and_then(|s| s.processes.value())
        .and_then(|t| t.get(&p.key))
        .filter(|r| !r.is_exited());
    for (i, values) in [
        &values[..columns],
        &values[columns..2 * columns],
        &values[2 * columns..],
    ]
    .into_iter()
    .enumerate()
    {
        let ink = current_visuals().text_color;
        let mut line = row().with_gap(6.);
        for (title, id, value) in values {
            let value = f.tr(value);
            let exact = match *id {
                "private" => p.private_memory,
                "anon" => detail.and_then(|m| m.anonymous).into(),
                "file" => detail.and_then(|m| m.file).into(),
                "shmem" => detail.and_then(|m| m.shared).into(),
                "swap" => detail.and_then(|m| m.swap).into(),
                "read" => p.disk_total_read,
                "written" => p.disk_total_written,
                _ => Reading::Unavailable,
            }
            .into_value()
            .map(|n| format!("{} B", format_count(n)));
            let exact = if matches!(*id, "user-time" | "kernel-time") {
                p.cpu_split.map(|times| {
                    let d = if *id == "user-time" {
                        times.user
                    } else {
                        times.kernel
                    };
                    format!("{}.{:09} s", d.as_secs(), d.subsec_nanos())
                })
            } else if *id == "idle-wakeups" {
                p.idle_wakeups
                    .into_value()
                    .map(|n| format!("{} · {}", f.tr("Package idle wakeups"), format_count(n)))
            } else if *id == "page-in-rate" {
                p.page_ins
                    .into_value()
                    .map(|n| format!("{} · {}", f.tr("Page ins"), format_count(n)))
            } else if *id == "switch-rate" {
                p.context_switches
                    .into_value()
                    .map(|n| format!("{} · {}", f.tr("Context switches"), format_count(n)))
            } else {
                exact
            };
            // Keep headings short enough for six cells in a compact panel.
            let short_start =
                b.motion.properties.compact.get() && *id == "start" && value.ends_with(" UTC");
            let caption = match *id {
                "start" if short_start => "Started (UTC)",
                "read-ops" => "Reads",
                "write-ops" => "Writes",
                "messages-sent" => "Msgs sent",
                "messages-received" => "Msgs in",
                "unix-calls" => "Unix calls",
                "mach-calls" => "Mach calls",
                "user-time" => "User CPU",
                "kernel-time" => "Kernel CPU",
                "fault-rate" => subset.map_or("Faults/sec", |d| faults::short_rate(d.kind)),
                "faults" if *title == "Copy-on-write faults" => "COW faults",
                "anon" => "Anon RAM",
                "file" => "File RAM",
                "shmem" => "Shared RAM",
                "swap" => "Swap",
                "energy" => "Energy",
                "idle-wakeups" => "Idle/s",
                _ => title,
            };
            let memory = anon && mapped && matches!(*id, "anon" | "file" | "shmem" | "swap");
            let events = switches && page_ins && matches!(*id, "switch-rate" | "page-in-rate");
            let io_pair = has_bytes
                && (has_messages || counts.is_some())
                && matches!(
                    *id,
                    "read"
                        | "written"
                        | "read-ops"
                        | "write-ops"
                        | "messages-sent"
                        | "messages-received"
                );
            let pair = can_switch
                && matches!(
                    *id,
                    "user-time" | "kernel-time" | "unix-calls" | "mach-calls"
                );
            let heading_text = |name: &str| -> View {
                let text = Box::new(
                    label(f, f.tr(name), 11.5)
                        .with_name(format!("property-{id}-caption"))
                        .with_tooltip(f.tr(title))
                        .with_color(ink.with_alpha(0.62)),
                );
                if memory
                    || pair
                    || io_pair
                    || events
                    || (*id == "faults" && p.fault_detail.is_some())
                {
                    Box::new(
                        row()
                            .with_fit_width(true)
                            .with_h_anchor(HAnchor::FIT)
                            .with_gap(4.)
                            .add(text)
                            .add(Box::new(
                                label(f, crate::fonts::fa::EXCHANGE.to_string(), 11.)
                                    .with_color(current_visuals().accent),
                            )),
                    )
                } else {
                    text
                }
            };
            let short = match caption {
                "Page faults" => Some("Faults"),
                "Private memory" => Some("Private"),
                "Wakeups/sec" => Some("Wake/s"),
                "Switches/sec" if events => Some("Ctx/s"),
                "Page ins/sec" => Some("Pg in/s"),
                _ => None,
            };
            let heading = row().with_gap(4.);
            let mut heading = if let Some(short) = short {
                heading.add_flex(
                    ranking::caption(heading_text(caption), heading_text(short)),
                    1.,
                )
            } else {
                heading.add(heading_text(caption))
            };
            let level = match *id {
                "user-time" | "kernel-time" => {
                    let share = |row: &ProcessRow| {
                        row.cpu_split
                            .and_then(|split| split.kernel_pct())
                            .map(|kernel| {
                                if *id == "user-time" {
                                    100. - kernel
                                } else {
                                    kernel
                                }
                            })
                            .into()
                    };
                    let channel = if *id == "user-time" {
                        Channel::Cpu
                    } else {
                        Channel::Kernel
                    };
                    Some((channel, share(p), old.map(share)))
                }
                "energy" => Some((Channel::Energy, p.energy_score, old.map(|r| r.energy_score))),
                "gpu" => Some((Channel::Gpu, p.gpu_pct, old.map(|r| r.gpu_pct))),
                "npu" => Some((Channel::Npu, p.npu_pct, old.map(|r| r.npu_pct))),
                _ => None,
            };
            if let Some((channel, value, previous)) = level.filter(|(_, v, _)| v.is_value()) {
                // A high user share is normal. Reserve the load ramp for utilization.
                let mut bar = Display::meter(channel, value, false);
                if style.colored && matches!(*id, "user-time" | "kernel-time") {
                    bar = bar.with_meter_color(super::super::ink(channel));
                }
                let bar = bar
                    .with_resource_colors(style.colored)
                    .with_sample_transition(
                        previous.unwrap_or_default(),
                        style.motion,
                        data.as_ref().and_then(|d| d.sampled_at),
                    );
                heading = heading.add_flex(Box::new(bar), 1.);
            }
            let cell: View = Box::new(
                column().with_gap(1.).add(Box::new(heading)).add(Box::new(
                    readout(
                        f,
                        style,
                        if short_start {
                            value.trim_end_matches(" UTC")
                        } else {
                            value
                        },
                        if short_start { 12. } else { 13. },
                    )
                    .with_color(ink)
                    .with_name(format!("property-{id}"))
                    .with_tooltip(exact.as_deref().unwrap_or(value))
                    .with_ellipsis_if_clipped(true)
                    .with_h_anchor(HAnchor::STRETCH),
                )),
            );
            let cell = match (p.fault_detail, *id) {
                (Some(detail), "faults" | "fault-rate") => {
                    faults::cell(b, f, detail.kind, id, cell)
                }
                _ if memory => property_toggle(b, f, id, cell, |b| &b.motion.memory),
                _ if events => property_toggle(b, f, id, cell, |b| &b.motion.page_ins),
                _ if pair => property_toggle(b, f, id, cell, |b| &b.motion.calls),
                _ if io_pair => {
                    let name = if matches!(*id, "read" | "read-ops" | "messages-received") {
                        "property-read-toggle"
                    } else {
                        "property-write-toggle"
                    };
                    let hint = if io_details {
                        if p.io_operations.is_some() {
                            "Show bytes read and written"
                        } else {
                            "Show disk read and write totals"
                        }
                    } else if p.io_syscalls.is_some() {
                        "Show read and write system calls"
                    } else if p.io_operations.is_some() {
                        "Show read and write operations"
                    } else {
                        "Show task messages sent and received"
                    };
                    toggle_cell(b, f, name, hint, cell, |b| &b.motion.io_details)
                }
                _ => cell,
            };
            // Keep both rows aligned, including recordings without CPU splits.
            let weight = if matches!(*id, "start" | "uptime") {
                match (columns, b.motion.properties.compact.get()) {
                    (5, true) => 1.8,
                    (5, false) => 1.55,
                    (_, true) => 1.35,
                    (_, false) => 1.2,
                }
            } else {
                1.
            };
            line = line.add_flex(cell, weight);
        }
        let browser = b.clone();
        let fade = agg_gui::widgets::Opacity::from_fn(
            move || {
                let progress =
                    (browser.motion.properties.height.get() / 48. - i as f64).clamp(0., 1.);
                progress * progress * (3. - 2. * progress)
            },
            Box::new(line),
        )
        .with_h_anchor(HAnchor::STRETCH);
        body = body.add(performance::fixed(42., Box::new(fade)));
    }
    body
}

/// Fade related values together without changing the height of the drawer.
fn property_toggle(
    b: &Rc<Browser>,
    f: &Fonts,
    id: &str,
    child: View,
    switch: fn(&Browser) -> &ranking::Switch,
) -> View {
    let (name, hint) = match id {
        "anon" | "file" | "shmem" | "swap" => (
            if matches!(id, "anon" | "file") {
                "property-resident-toggle"
            } else {
                "property-swap-toggle"
            },
            if switch(b).shown.get() {
                "Show anonymous RAM and swap"
            } else {
                "Show file mappings and shared RAM"
            },
        ),
        "switch-rate" | "page-in-rate" => (
            "property-page-ins-toggle",
            if id == "page-in-rate" {
                "Show context switches per second"
            } else {
                "Show page ins per second"
            },
        ),
        _ => (
            if matches!(id, "user-time" | "unix-calls") {
                "property-unix-toggle"
            } else {
                "property-mach-toggle"
            },
            if switch(b).shown.get() {
                "Show user and kernel CPU time"
            } else {
                "Show Unix and Mach system calls"
            },
        ),
    };
    toggle_cell(b, f, name, hint, child, switch)
}

fn toggle_cell(
    b: &Rc<Browser>,
    f: &Fonts,
    name: &str,
    hint: &str,
    child: View,
    switch: fn(&Browser) -> &ranking::Switch,
) -> View {
    let owner = b.clone();
    let faded = agg_gui::widgets::Opacity::from_fn(move || switch(&owner).level().abs(), child)
        .with_h_anchor(HAnchor::STRETCH);
    let click = b.clone();
    Box::new(
        Clickable::new(Box::new(faded))
            .with_v_anchor(VAnchor::STRETCH)
            .with_h_anchor(HAnchor::STRETCH)
            .with_name(name)
            .with_tooltip(f.tr(hint))
            .on_click(move || {
                switch(&click).toggle(click.state.settings().motion);
                click.change();
            }),
    )
}
