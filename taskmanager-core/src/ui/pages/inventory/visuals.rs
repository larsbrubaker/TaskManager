//! Per-report breakdowns for tabular inventories.
use super::*;
use crate::ui::instruments::{Display, Needle};

/// Rebuilds from typing or clicking a filter must not restart the reveal.
#[derive(Clone, Copy, Default)]
pub(super) enum Rings {
    #[default]
    Ready,
    Missing,
    Returning(web_time::Instant),
}

pub(super) fn overview(b: &Rc<Browser>, f: &Fonts) -> View {
    use Request::*;
    let d = b.data.borrow();
    let req = b.request.get();
    let shown = format!(
        "{} {} {} {}",
        d.visible.len(),
        f.tr("of"),
        d.report.rows.len(),
        f.tr("shown")
    );
    let total = d.report.rows.len();
    let mode = b.state.settings().motion;
    if let Some(start) = b.loading.get().filter(|_| total == 0) {
        return card(
            column()
                .with_gap(6.)
                .add(Box::new(
                    label(f, f.tr("Reading inventory…"), 14.).with_name("inventory-count"),
                ))
                .add(Box::new(Display::channel_activity(
                    Channel::Network,
                    start,
                    mode,
                ))),
        );
    }
    let windows_startup = req == Startup && d.report.startup_sources.is_some();
    let partial = windows_startup
        && StartupSource::ALL
            .into_iter()
            .any(|s| d.report.startup_incomplete(s));
    if windows_startup {
        if partial || total == 0 {
            b.rings.set(Rings::Missing);
        } else if mode == crate::settings::Motion::Off {
            b.rings.set(Rings::Ready);
        } else if matches!(b.rings.get(), Rings::Missing) {
            b.rings.set(Rings::Returning(agg_gui::clock::now()));
        }
    } else {
        b.rings.set(Rings::Ready);
    }
    let metric = |slot: usize, name: &str, text: &str, id: &str, ch: Channel, n: Option<usize>| {
        let missing =
            partial && slot > 0 && d.report.startup_incomplete(StartupSource::ALL[slot - 1]);
        let caption = f.tr(if partial && slot == 0 {
            "Partial list"
        } else {
            name
        });
        let driver = req == Drivers;
        let accent = if driver {
            ChannelPalette::for_look(true).color(ch)
        } else {
            ink(ch)
        };
        let caption_color = if driver {
            drivers::muted()
        } else {
            crate::theme::caption_color(&current_visuals())
        };
        // Five-card strips need the entire top line for localized captions.
        let stacked = matches!(req, Startup | Connections | Drivers);
        let title = |text: &str| -> View {
            Box::new(
                label(
                    f,
                    text,
                    if req == Connections {
                        11.5
                    } else if stacked {
                        12.
                    } else {
                        13.
                    },
                )
                .with_name(format!("inventory-caption-{slot}"))
                .with_color(caption_color)
                .with_h_anchor(HAnchor::STRETCH)
                .with_ellipsis_if_clipped(true)
                .with_tooltip(match id {
                    "socket-public" => f.tr("Sockets with a public remote address"),
                    "socket-owners" => f.tr("Distinct process IDs reported by the system"),
                    _ => caption,
                }),
            )
        };
        let heading = match (windows_startup, name) {
            (true, "Startup folder") => ranking::caption(title(caption), title(f.tr("Folder"))),
            (true, "Logon tasks") => ranking::caption(title(caption), title(f.tr("Tasks"))),
            (true, "MSIX / AppX") => ranking::caption(title(caption), title("MSIX")),
            _ => title(caption),
        };
        let size = match (slot, stacked) {
            (0, true) => 13.,
            (0, false) => 15.,
            (_, true) => {
                if text.len() > 2 {
                    13.
                } else {
                    17.
                }
            }
            _ => 21.,
        };
        let lower_bound;
        let text = if missing {
            if n == Some(0) {
                "—"
            } else {
                lower_bound = format!("{text}+");
                &lower_bound
            }
        } else {
            text
        };
        let detail;
        let hint = if !missing {
            text
        } else if n == Some(0) {
            f.tr("Count unknown. This source could not be read completely.")
        } else {
            let reason = if name == StartupSource::Folder.label() {
                "There may be more files. Only distinct entries are counted."
            } else {
                "Only readable entries are counted. There may be more."
            };
            detail = format!("{text} · {}", f.tr(reason));
            &detail
        };
        let value = |s: &str, size: f64| -> View {
            Box::new(
                label(f, s, size)
                    .with_name(id)
                    .with_color(accent)
                    .with_h_anchor(HAnchor::STRETCH)
                    .with_ellipsis_if_clipped(true)
                    .with_tooltip(hint),
            )
        };
        let number = if driver {
            // A large count should keep the same emphasis as a single digit.
            // Only shorten the filtered total when its full text cannot fit.
            let compact = if slot == 0 {
                value(&format!("{} / {total}", d.visible.len()), 15.)
            } else {
                value(text, 13.)
            };
            ranking::caption_with_reserve(value(text, 18.), compact, 1.)
        } else if slot == 0 && req == Connections {
            ranking::caption(
                value(text, size),
                value(&format!("{} / {total}", d.visible.len()), size),
            )
        } else {
            value(text, size)
        };
        // Share two aligned rows across compact summary cards. The localized
        // total on Connections and Startup needs the full lower row.
        let full_row = |child: View| -> View {
            Box::new(row().with_v_anchor(VAnchor::STRETCH).add_flex(child, 1.))
        };
        let (top, main, bottom) = if !stacked {
            let both: View = Box::new(column().with_gap(4.).add(heading).add(number));
            (None, both, None)
        } else if slot == 0 && !driver {
            (None, heading, Some(full_row(number)))
        } else {
            (Some(full_row(heading)), number, None)
        };
        let mut content = row()
            .with_gap(if stacked { 2. } else { 5. })
            .with_v_anchor(VAnchor::STRETCH)
            .add_flex(main, 1.);
        if let Some(n) = n.filter(|&n| !partial && total > 0 && n <= total) {
            let fraction = n as f64 / total as f64;
            let position = b.shares[slot]
                .borrow_mut()
                .get_or_insert_with(|| Needle::settled(fraction))
                .clone();
            let ring = Display::share(ch, fraction, position, mode);
            let ring = match b.rings.get() {
                Rings::Returning(start) => ring.with_share_reveal(start, mode),
                _ if driver => ring.on_dark_panel(),
                _ => ring,
            };
            let ring = ring
                .with_name(format!("inventory-share-{slot}"))
                .with_tooltip(format!(
                    "{} {} {} · {:.1}%",
                    n,
                    f.tr("of"),
                    total,
                    100. * fraction
                ));
            let side = if stacked { 23. } else { 40. };
            content = content.add(Box::new(
                agg_gui::SizedBox::new()
                    .with_width(side)
                    .with_height(side)
                    .with_v_anchor(VAnchor::CENTER)
                    .with_child(Box::new(ring)),
            ));
        } else {
            b.shares[slot].borrow_mut().take();
            if missing {
                // Keep the count in the same column as the share ring returns.
                let info = label(f, crate::fonts::fa::INFO_CIRCLE.to_string(), 15.)
                    .with_name(format!("inventory-incomplete-{slot}"))
                    .with_color(caption_color)
                    .with_h_anchor(HAnchor::CENTER)
                    .with_v_anchor(VAnchor::CENTER)
                    .with_tooltip(hint);
                content = content.add(Box::new(
                    agg_gui::SizedBox::new()
                        .with_width(19.)
                        .with_height(23.)
                        .with_v_anchor(VAnchor::CENTER)
                        .with_child(Box::new(info)),
                ));
            }
        }
        let mut body = column().with_gap(2.);
        for child in top
            .into_iter()
            .chain([Box::new(content) as View])
            .chain(bottom)
        {
            body = body.add_flex(child, 1.);
        }
        if driver {
            instrument_card(body, accent)
        } else if matches!(req, Startup | Services) {
            let owner = b.clone();
            let panel = focus_card(body, accent.with_alpha(0.12), accent, move || {
                let active = slot != 0 && slot == owner.category.get();
                let mut fade = owner.highlights[slot].borrow_mut();
                if owner.state.settings().motion == crate::settings::Motion::Off {
                    fade.take();
                }
                if let Some(motion) = fade.as_mut() {
                    let value = owner.schedule.paint.tick(motion);
                    if motion.is_animating() {
                        return value;
                    }
                    fade.take();
                }
                f64::from(active)
            });
            let click = b.clone();
            Box::new(
                Clickable::new(panel)
                    .with_h_anchor(HAnchor::STRETCH)
                    .with_v_anchor(VAnchor::STRETCH)
                    .with_corner_radius(10.)
                    .with_focus_on_click(false)
                    .with_name(format!("inventory-filter-{slot}"))
                    .on_click(move || {
                        click.update(|d| d.filter = if d.filter == slot { 0 } else { slot })
                    }),
            )
        } else if req == Connections {
            padded_card(body, 7.)
        } else {
            card(body)
        }
    };
    let mut strip = row().with_v_anchor(VAnchor::STRETCH);
    if windows_startup || req == Connections {
        strip = strip.with_gap(6.);
    }
    let data = &d.report.rows;
    if req == Connections {
        use crate::platform::inventory::sockets;
        let listening = data.iter().filter(|r| sockets::matches(r, 2)).count();
        let public = data.iter().filter(|r| sockets::public_peer(r)).count();
        let owners = data
            .iter()
            .filter_map(|r| sockets::owner(r).1)
            .collect::<std::collections::HashSet<_>>()
            .len();
        for (slot, (name, text, id, ch, n, weight)) in [
            (
                "Connections",
                shown,
                "inventory-count",
                Channel::Network,
                Some(d.visible.len()),
                1.62,
            ),
            (
                "Listening",
                listening.to_string(),
                "socket-listening",
                Channel::Cpu,
                Some(listening),
                1.22,
            ),
            (
                "Public",
                public.to_string(),
                "socket-public",
                Channel::Energy,
                Some(public),
                1.,
            ),
            (
                "Processes",
                if owners == 0 && !data.is_empty() {
                    "—".into()
                } else {
                    owners.to_string()
                },
                "socket-owners",
                Channel::Memory,
                None,
                1.09,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            strip = strip.add_flex(metric(slot, name, &text, id, ch, n), weight);
        }
        return fixed(
            connections::HEIGHT,
            Box::new(strip.add_flex(connections::traffic(b, f), 2.44)),
        );
    }
    if req == Drivers {
        let driver = drivers::totals(&d.report);
        let third = driver.third.map_or_else(|| "—".into(), |n| n.to_string());
        let wired = driver
            .wired
            .map_or_else(|| "—".into(), crate::format::format_bytes);
        for (slot, (name, value, id, ch, n)) in [
            (
                "Drivers",
                shown,
                "inventory-count",
                Channel::Network,
                Some(d.visible.len()),
            ),
            (
                "Loaded",
                driver.loaded.to_string(),
                "drivers-loaded",
                Channel::Cpu,
                Some(driver.loaded),
            ),
            (
                "Third-party",
                third,
                "drivers-third",
                Channel::Energy,
                driver.third,
            ),
            (
                "Wired memory",
                wired,
                "drivers-wired",
                Channel::Memory,
                None,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            strip = strip.add_flex(
                metric(slot, name, &value, id, ch, n),
                if slot == 0 { 1.36 } else { 1. },
            );
        }
        return fixed(76., Box::new(strip));
    }
    let count = |col: usize, term: &str| {
        data.iter()
            .filter(|r| r[col].eq_ignore_ascii_case(term))
            .count()
    };
    let distinct = |col: usize| {
        data.iter()
            .map(|r| &r[col])
            .collect::<std::collections::HashSet<_>>()
            .len()
    };
    let metrics = match req {
        Startup if d.report.startup_sources.is_some() => StartupSource::ALL
            .into_iter()
            .map(|source| {
                (
                    source.label(),
                    d.report
                        .startup_sources
                        .iter()
                        .flatten()
                        .filter(|s| **s == source)
                        .count(),
                )
            })
            .collect(),
        Startup => {
            let (mut enabled, mut disabled, mut editable) = (0, 0, 0);
            for item in data.iter().filter_map(|row| d.report.startup.get(&row[3])) {
                if item.enabled {
                    enabled += 1;
                } else {
                    disabled += 1;
                }
                editable += usize::from(item.editable);
            }
            let mut values = vec![
                ("Enabled", enabled),
                ("Disabled", disabled),
                ("Unavailable", total - enabled - disabled),
            ];
            if !b.state.replaying() && (editable > 0 || d.filter == 4) {
                values.push(("Editable", if d.stale { 0 } else { editable }));
            }
            values
        }
        Services => vec![
            ("Running", count(1, "running")),
            ("Other jobs", data.len() - count(1, "running")),
        ],

        Applications => vec![
            ("Sources", distinct(2)),
            (
                "Versions reported",
                data.iter()
                    .filter(|r| r[1] != "—" && !r[1].is_empty())
                    .count(),
            ),
        ],
        _ => vec![("Sources", distinct(1)), ("User entries", count(1, "user"))],
    };
    strip = strip.add_flex(
        metric(
            0,
            "Inventory",
            &shown,
            "inventory-count",
            Channel::Network,
            Some(d.visible.len()),
        ),
        if req == Startup { 1.5 } else { 1.25 },
    );
    if windows_startup || !data.is_empty() {
        for (i, (name, n)) in metrics.into_iter().enumerate() {
            let ch = [
                Channel::Cpu,
                Channel::Energy,
                Channel::Memory,
                Channel::Network,
                Channel::Thermals,
            ][i];
            let id = if name == "Enabled" {
                "startup-enabled"
            } else {
                name
            };
            let share = match req {
                Startup | Services => Some(n),

                Applications if i == 1 => Some(n),

                _ => None,
            };
            let weight = if windows_startup {
                match StartupSource::ALL[i] {
                    StartupSource::Registry => 0.98,
                    StartupSource::Folder => 1.02,
                    StartupSource::Other => 0.94,
                    StartupSource::LogonTask => 1.0,
                    StartupSource::PackagedApp => 1.,
                }
            } else if req == Startup {
                // Reserve room for the longer localized state captions.
                match name {
                    "Disabled" => 1.08,
                    "Unavailable" => 1.18,
                    _ => 0.9,
                }
            } else {
                1.
            };
            strip = strip.add_flex(metric(i + 1, name, &n.to_string(), id, ch, share), weight);
        }
    }
    fixed(76., Box::new(strip))
}
