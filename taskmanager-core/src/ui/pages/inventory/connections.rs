//! Local socket snapshots. The system traffic card has a separate live clock.
use super::*;
use crate::{
    fonts::fa,
    format::format_rate,
    platform::inventory::sockets::{self, endpoints, family, owner},
    ui::instruments::TraceGraph,
    History, HistoryStore,
};
use agg_gui::{CellInfo, DrawCtx, Rect};
use std::sync::Arc;

pub(super) const FILTERS: [&str; 6] = [
    "All",
    "Connected",
    "Listening",
    "Public",
    "UDP",
    "Local IPC",
];
pub(super) const HEADERS: [&str; 5] = ["Application", "Protocol", "State", "Local", "Remote"];

pub(super) fn search(report: &Report, i: usize, q: &str) -> bool {
    family(report, i).to_lowercase().contains(q)
        || report
            .sockets
            .get(i)
            .is_some_and(|v| v.user.to_lowercase().contains(q) || v.descriptor.contains(q))
}
pub(super) fn sort(report: &Report, visible: &mut [usize], col: usize) {
    visible.sort_by_key(|&i| {
        let (a, b) = endpoints(&report.rows[i]);
        if col == 3 {
            a
        } else {
            b
        }
    })
}
pub(super) fn columns() -> Vec<TableColumn> {
    vec![
        TableColumn::remainder().at_least(132.).clip(true),
        TableColumn::exact(90.).clip(true),
        TableColumn::exact(102.).clip(true),
        TableColumn::exact(124.).clip(true),
        TableColumn::exact(124.).clip(true),
    ]
}

fn caption(ctx: &mut dyn DrawCtx, r: Rect, text: &str, size: f64, color: Color) {
    ctx.set_font_size(size);
    let shown = agg_gui::widgets::table_clip_text_to_width(ctx, text, r.width - 12.);
    if let Some(m) = ctx.measure_text(&shown) {
        ctx.set_fill_color(color);
        ctx.fill_text(&shown, r.x + 6., r.y + m.centered_baseline_y(r.height));
    }
}

fn identity(report: &Report, i: usize) -> String {
    let pid = owner(&report.rows[i])
        .1
        .map_or_else(|| "—".to_owned(), |pid| pid.to_string());
    match report.sockets.get(i).map(|v| v.user.as_str()) {
        None | Some("") => pid,
        Some(user) => format!("{pid} · {user}"),
    }
}

fn state(row: &[String; 4]) -> String {
    if sockets::matches(row, 2) {
        "LISTEN".into()
    } else {
        row[2].to_ascii_uppercase()
    }
}

pub(super) fn paint(
    b: &Browser,
    d: &Listing,
    i: usize,
    cell: &CellInfo<'_>,
    ctx: &mut dyn DrawCtx,
    mono: &Arc<agg_gui::text::Font>,
) {
    let row = &d.report.rows[i];
    let selected = split::highlight(b, d, i, cell, ctx);
    let v = cell.visuals;
    let fg = if selected {
        Color::rgb(1., 1., 1.)
    } else {
        v.text_color
    };
    let dim = if selected {
        fg.with_alpha(0.85)
    } else {
        v.text_dim
    };
    let mut r = cell.rect;
    let listening = sockets::matches(row, 2);
    let (glyph, ch) = if row[1] == "UNIX" {
        (fa::PLUG, Channel::Memory)
    } else if listening {
        (fa::CIRCLE, Channel::Cpu)
    } else if row[1] == "UDP" {
        (fa::PAPER_PLANE, Channel::Thermals)
    } else {
        (fa::GLOBE, Channel::Network)
    };
    let accent = if selected { fg } else { ink(ch) };
    match cell.col {
        0 | 1 => {
            if cell.col == 0 {
                caption(ctx, r, &glyph.to_string(), 14., accent);
                r.x += 21.;
                r.width -= 21.;
            }
            let (title, sub) = if cell.col == 0 {
                (owner(row).0, identity(&d.report, i))
            } else {
                (row[1].as_str(), family(&d.report, i).to_string())
            };
            r.height = 20.;
            r.y += 23.;
            caption(ctx, r, title, 13., fg);
            r.y -= 18.;
            caption(ctx, r, &sub, 11., dim);
        }
        2 => {
            ctx.set_font(mono.clone());
            caption(
                ctx,
                r,
                &state(row),
                11.5,
                if listening { accent } else { fg },
            );
        }
        _ => {
            let (local, remote) = endpoints(row);
            let value = if cell.col == 3 { local } else { remote };
            ctx.set_font(mono.clone());
            if row[1] != "UNIX" && value.len() > 15 {
                if let Some((address, port)) = value.rsplit_once(':') {
                    r.height = 20.;
                    r.y += 23.;
                    caption(ctx, r, address, 11.5, fg);
                    r.y -= 18.;
                    caption(ctx, r, &format!(":{port}"), 11.5, dim);
                    return;
                }
            }
            caption(ctx, r, value, 11.5, if value == "—" { dim } else { fg });
        }
    }
}

fn line(f: &Fonts, text: &str, size: f64) -> Label {
    label(f, text, size)
        .with_tooltip(text)
        .with_h_anchor(HAnchor::STRETCH)
        .with_ellipsis_if_clipped(true)
}

pub(super) fn detail(b: &Rc<Browser>, f: &Fonts) -> View {
    let d = b.data.borrow();
    let footer = label(f, f.tr(&d.report.note), 12.)
        .with_wrap(true)
        .with_dim(true)
        .with_h_anchor(HAnchor::STRETCH)
        .with_name("inventory-note");
    let Some(i) = d.selected else {
        b.selection.forget_details();
        return card(
            column()
                .add(Box::new(line(f, f.tr("No entries to display"), 14.)))
                .add(Box::new(footer)),
        );
    };
    let r = &d.report.rows[i];
    let (local, remote) = endpoints(r);
    let mut body = FlexColumn::new()
        .with_gap(4.)
        .with_h_anchor(HAnchor::STRETCH)
        .add(Box::new(line(f, owner(r).0, 18.).with_name("socket-title")))
        .add(Box::new(
            line(f, &identity(&d.report, i), 13.).with_dim(true),
        ));
    let protocol = format!("{}  ·  {}", r[1], family(&d.report, i));
    let title = row()
        .add_flex(Box::new(line(f, &protocol, 13.)), 1.)
        .add(Box::new(label(f, state(r), 12.).with_color(
            if sockets::matches(r, 2) {
                ink(Channel::Cpu)
            } else {
                ink(Channel::Network)
            },
        )));
    body = body.add(fixed(29., Box::new(title)));
    for (name, value, id) in [
        ("Local endpoint", local, "socket-local"),
        ("Remote endpoint", remote, "socket-remote"),
    ] {
        body = body
            .add(Box::new(line(f, f.tr(name), 12.).with_dim(true)))
            .add(Box::new(
                Label::new(value, f.mono.clone())
                    .with_ignore_system_font(true)
                    .with_font_size(13.)
                    .with_wrap(true)
                    .with_tooltip(value)
                    .with_h_anchor(HAnchor::STRETCH)
                    .with_name(id),
            ));
    }
    if let Some(meta) = d.report.sockets.get(i).filter(|m| !m.descriptor.is_empty()) {
        body = body
            .add(Box::new(
                line(f, f.tr("File descriptor"), 12.).with_dim(true),
            ))
            .add(Box::new(line(f, &meta.descriptor, 13.)));
    }
    if sockets::public_peer(r) {
        body = body.add(Box::new(
            line(f, f.tr("Public peer"), 13.).with_color(ink(Channel::Energy)),
        ));
    }
    card(
        column()
            .add_flex(
                performance::scroll(split::reveal(
                    b,
                    format!("{} {} {}", r[0], r[1], r[3]),
                    Box::new(body),
                )),
                1.,
            )
            .add(Box::new(footer)),
    )
}

// All interfaces use the same sampler clock. Preserve gaps on ticks where
// none of the interfaces supplied a rate, including the first observation.
fn aggregate(store: &HistoryStore, rx: bool) -> History {
    let mut sums = Vec::<Option<f32>>::new();
    for series in store.ids().filter(|id| {
        matches!(
            (rx, id),
            (true, SeriesId::NetRx(_)) | (false, SeriesId::NetTx(_))
        )
    }) {
        if let Some(h) = store.get(series) {
            sums.resize(sums.len().max(h.len()), None);
            for (sum, value) in sums.iter_mut().zip(h.iter().rev()) {
                if let Reading::Value(v) = value {
                    if v.is_finite() && v >= 0. {
                        *sum.get_or_insert(0.) += v
                    }
                }
            }
        }
    }
    let mut history = History::new(sums.len().max(1));
    history.pad_unavailable(store.samples_recorded().saturating_sub(sums.len() as u64));
    for sum in sums.into_iter().rev() {
        history.push(sum.map_or(Reading::Unavailable, Reading::Value));
    }
    history
}

pub(super) fn traffic(b: &Rc<Browser>, f: &Fonts) -> View {
    let (key, state, fonts) = (b.state.clone(), b.state.clone(), f.clone());
    let live = Rebuilder::new(
        move || key.telemetry().map_or(0, |v| v.generation()),
        move || {
            let Some(t) = state.telemetry() else {
                return card(column().add(Box::new(line(&fonts, fonts.tr("System traffic"), 13.))));
            };
            let (rx, tx) = (aggregate(t.history(), true), aggregate(t.history(), false));
            let prefs = state.settings();
            let peak = [&rx, &tx]
                .into_iter()
                .flat_map(|h| prefs.visible(h))
                .filter_map(Reading::into_value)
                .fold(1f32, f32::max);
            let chart = TraceGraph::new(Channel::Network)
                .styled(prefs)
                .sampled(t.sampled_at)
                .with_trace(Channel::Network, Some(&rx), f64::from(peak) * 1.08)
                .with_trace(Channel::Thermals, Some(&tx), f64::from(peak) * 1.08);
            let rate = |h: &History| {
                h.latest()
                    .and_then(Reading::into_value)
                    .map_or_else(|| "—".into(), |v| format_rate(v.into()))
            };
            let tip = format!(
                "{} {} · {} {}",
                fonts.tr("Received"),
                rate(&rx),
                fonts.tr("Sent"),
                rate(&tx)
            );
            let title = line(&fonts, fonts.tr("System traffic"), 13.)
                .with_dim(true)
                .with_name("system-traffic")
                .with_tooltip(tip);
            let legend = row()
                .with_gap(3.)
                .add_flex(Box::new(title), 1.)
                .add(Box::new(
                    label(&fonts, fa::ARROW_DOWN.to_string(), 12.)
                        .with_color(ink(Channel::Network))
                        .with_tooltip(fonts.tr("Received")),
                ))
                .add(Box::new(
                    label(&fonts, fa::ARROW_UP.to_string(), 12.)
                        .with_color(ink(Channel::Thermals))
                        .with_tooltip(fonts.tr("Sent")),
                ));
            card(
                column()
                    .with_gap(3.)
                    .add(fixed(18., Box::new(legend)))
                    .add_flex(Box::new(chart), 1.),
            )
        },
    )
    .with_h_anchor(HAnchor::STRETCH)
    .with_v_anchor(VAnchor::STRETCH);
    Box::new(live)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{telemetry::NetSample, Snapshot};
    #[test]
    fn traffic_legend_is_renderable() {
        let fonts = crate::install_theme_and_fonts(1.).expect("bundled fonts");
        for symbol in [fa::ARROW_DOWN, fa::ARROW_UP] {
            assert!(fonts.ui.has_glyph(symbol));
        }
    }
    #[test]
    fn totals_align_late_interfaces_and_preserve_missing_ticks() {
        let mut store = HistoryStore::new(6);
        let mut sample = Snapshot::new(std::time::Instant::now());
        sample.networks.push(NetSample {
            id: "first".into(),
            rx_bps: Reading::Value(5.),
            ..Default::default()
        });
        store.record(&sample);
        sample.networks.push(NetSample {
            id: "second".into(),
            rx_bps: Reading::Value(2.),
            tx_bps: Reading::Value(0.),
            ..Default::default()
        });
        store.record(&sample);
        sample.networks.clear();
        store.record(&sample);
        use Reading::{Unavailable, Value};
        assert_eq!(
            aggregate(&store, true).iter().collect::<Vec<_>>(),
            [Value(5.), Value(7.), Unavailable]
        );
        assert_eq!(
            aggregate(&store, false).iter().collect::<Vec<_>>(),
            [Unavailable, Value(0.), Unavailable]
        );
    }
}
