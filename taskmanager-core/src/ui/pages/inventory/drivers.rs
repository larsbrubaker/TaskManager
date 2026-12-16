//! Driver inventory. Counts describe the complete snapshot, including when
//! the table is filtered. Missing measurements are different from zero.
use super::*;
use crate::theme::visuals as palette;
use crate::{format::format_bytes, platform::inventory::DriverInfo, ui::SecondaryButton};
use agg_gui::{CellInfo, DrawCtx, SizedBox};

pub(super) fn panel(body: FlexColumn) -> View {
    let v = palette(true);
    Box::new(
        Container::new()
            .with_background(v.window_fill)
            .with_border(v.separator, 1.)
            .with_corner_radius(10.)
            .with_padding(10.)
            .with_h_anchor(HAnchor::STRETCH)
            .with_v_anchor(VAnchor::STRETCH)
            .add(Box::new(body)),
    )
}
pub(super) fn muted() -> Color {
    let v = palette(true);
    v.text_dim.lerp(v.text_color, 0.42)
}

type ModuleNames<'a> = std::collections::HashMap<u32, Option<&'a str>>;
/// Only resolve unambiguous indices within this snapshot.
pub(super) fn module_names(report: &Report) -> ModuleNames<'_> {
    let mut names = ModuleNames::new();
    for (row, info) in report.rows.iter().zip(&report.drivers) {
        if let Some(module) = &info.module {
            names
                .entry(module.index)
                .and_modify(|name| *name = None)
                .or_insert(Some(&row[3]));
        }
    }
    names
}

pub(super) const HEADERS: [&str; 5] = ["Driver", "State", "Version", "Wired", "Vendor"];
pub(super) const FILTERS: [&str; 5] = ["All", "Loaded", "Not loaded", "Third-party", "Extensions"];
type Completion = Receiver<Result<(), crate::ActionError>>;
#[derive(Default)]
pub(super) struct Control {
    expanded: Cell<bool>,
    progress: Cell<u64>,
    slide: RefCell<Option<crate::ui::instruments::transition::Transition>>,
    message: RefCell<String>,
    pending: RefCell<Option<Completion>>,
    share: RefCell<Option<crate::ui::instruments::Needle>>,
}
impl Control {
    pub fn clear(&self) {
        self.expanded.set(false);
        self.progress.set(0);
        self.slide.borrow_mut().take();
        self.message.borrow_mut().clear();
        self.pending.borrow_mut().take();
    }
    fn toggle_links(&self, b: &Browser) {
        let open = !self.expanded.get();
        self.expanded.set(open);
        self.slide.replace(Some(
            crate::ui::instruments::transition::Transition::navigation(
                self.progress.get() as f64,
                if open { 1000. } else { 0. },
                b.state.settings().motion,
            ),
        ));
        b.change();
    }

    fn tick(&self, frame: &motion::Frame) -> u64 {
        let mut slide = self.slide.borrow_mut();
        if let Some(t) = slide.as_mut() {
            self.progress.set(frame.tick(t).round() as u64);
            if !t.is_animating() {
                slide.take();
            }
        }
        self.progress.get()
    }

    pub fn poll(&self, b: &Browser) {
        let result = self.pending.borrow().as_ref().map(Receiver::try_recv);
        match result {
            None => return,
            Some(Err(TryRecvError::Empty)) => {
                agg_gui::animation::request_draw_after(std::time::Duration::from_millis(80));
                return;
            }
            Some(Ok(Ok(()))) => self.message.borrow_mut().clear(),
            _ => *self.message.borrow_mut() = "Could not reveal driver".into(),
        }
        self.pending.borrow_mut().take();
        b.change();
    }
}
pub(super) struct Totals {
    pub loaded: usize,
    pub third: Option<usize>,
    pub wired: Option<u64>,
}
pub(super) fn totals(report: &Report) -> Totals {
    let mut loaded = 0;
    let mut wired = Some(0u64);
    let mut third = None;
    for (i, r) in report.rows.iter().enumerate() {
        let info = report.drivers.get(i);
        if let Some(flag) = info.and_then(|a| a.third_party) {
            *third.get_or_insert(0) += usize::from(flag);
        }
        if r[1] == "Loaded" {
            loaded += 1;
            wired = wired.and_then(|sum| sum.checked_add(info?.wired?));
        }
    }
    Totals {
        loaded,
        third,
        wired: wired.filter(|_| loaded > 0),
    }
}
pub(super) fn matches(report: &Report, i: usize, n: usize) -> bool {
    match n {
        1 | 2 => report.rows[i][1] == FILTERS[n],
        3 => report
            .drivers
            .get(i)
            .is_some_and(|v| v.third_party == Some(true)),
        4 => report.drivers.get(i).is_some_and(|v| v.extension),
        _ => true,
    }
}
pub(super) fn search(report: &Report, i: usize, q: &str, names: &ModuleNames) -> bool {
    report.drivers.get(i).is_some_and(|a| {
        a.module.as_ref().is_some_and(|m| {
            m.index.to_string() == q
                || m.uuid
                    .as_ref()
                    .is_some_and(|uuid| uuid.to_lowercase().contains(q))
                || m.image_size
                    .is_some_and(|n| format_bytes(n).to_lowercase().contains(q))
                || m.linked.iter().flatten().any(|index| {
                    names
                        .get(index)
                        .copied()
                        .flatten()
                        .is_some_and(|name| name.to_lowercase().contains(q))
                })
        }) || a.vendor.to_lowercase().contains(q)
            || a.path
                .as_ref()
                .is_some_and(|s| s.to_lowercase().contains(q))
            || a.wired
                .is_some_and(|v| format_bytes(v).to_lowercase().contains(q))
    })
}
pub(super) fn sort(report: &Report, visible: &mut [usize], col: usize) {
    if col == 3 {
        visible.sort_by_key(|&i| report.drivers.get(i).and_then(|m| m.wired))
    } else {
        visible.sort_by_cached_key(|&i| report.drivers.get(i).map(|m| m.vendor.to_lowercase()))
    }
}
pub(super) fn columns() -> Vec<TableColumn> {
    vec![
        TableColumn::remainder().at_least(150.).clip(true),
        TableColumn::exact(104.).clip(true),
        TableColumn::exact(76.).clip(true),
        TableColumn::exact(86.).clip(true),
        TableColumn::exact(100.).clip(true),
    ]
}

fn vendor(info: &DriverInfo) -> &str {
    if info.vendor.is_empty() {
        "—"
    } else {
        &info.vendor
    }
}
fn wired(info: &DriverInfo) -> String {
    info.wired.map_or_else(|| "—".into(), format_bytes)
}

pub(super) fn paint(
    b: &Browser,
    d: &Listing,
    i: usize,
    cell: &CellInfo<'_>,
    ctx: &mut dyn DrawCtx,
    lang: Language,
) {
    let row = &d.report.rows[i];
    let missing = DriverInfo::default();
    let info = d.report.drivers.get(i).unwrap_or(&missing);
    let mut r = cell.rect;
    let v = palette(true);
    let selected = split::highlight(b, d, i, cell, ctx);
    let white = Color::rgb(1., 1., 1.);
    let fg = if selected { white } else { v.text_color };
    let dim = if selected {
        white.with_alpha(0.86)
    } else {
        muted()
    };
    match cell.col {
        0 => {
            let color = if selected {
                white
            } else if row[1] == "Loaded" {
                ChannelPalette::for_look(true).color(Channel::Cpu)
            } else {
                dim
            };
            ctx.set_font_size(15.);
            ctx.set_fill_color(color);
            let icon = crate::fonts::fa::MICROCHIP.to_string();
            if let Some(m) = ctx.measure_text(&icon) {
                ctx.fill_text(&icon, r.x + 7., r.y + m.centered_baseline_y(r.height));
            }
            r.x += 21.;
            r.width -= 21.;
            r.height = 21.;
            r.y += 23.;
            draw_text(ctx, r, &row[0], false, fg);
            r.y -= 19.;
            ctx.set_font_size(11.);
            let text = agg_gui::widgets::table_clip_text_to_width(ctx, &row[3], r.width - 18.);
            if let Some(m) = ctx.measure_text(&text) {
                ctx.set_fill_color(dim);
                ctx.fill_text(&text, r.x + 9., r.y + m.centered_baseline_y(r.height));
            }
        }
        1 => {
            let color = if selected {
                white
            } else if row[1] == "Loaded" {
                ChannelPalette::for_look(true).color(Channel::Cpu)
            } else {
                muted()
            };
            ctx.begin_path();
            ctx.circle(r.x + 11., r.y + r.height / 2., 3.5);
            ctx.set_fill_color(color);
            ctx.fill();
            r.x += 11.;
            r.width -= 11.;
            draw_text(ctx, r, lang.text(&row[1]), false, color);
        }
        2 => draw_text(ctx, r, &row[2], false, fg),
        3 => draw_text(ctx, r, &wired(info), true, fg),
        _ => draw_text(ctx, r, vendor(info), false, fg),
    }
}
fn line(f: &Fonts, text: &str, size: f64) -> Label {
    label(f, text, size)
        .with_color(palette(true).text_color)
        .with_h_anchor(HAnchor::STRETCH)
        .with_tooltip(text)
        .with_ellipsis_if_clipped(true)
}

/// Resolve links once per selection, before the animation starts. Refreshes,
/// searches and sorting rebuild the pane with the new visible row order.
fn link_list(b: &Rc<Browser>, d: &Listing, f: &Fonts, indices: &[u32]) -> View {
    let names = module_names(&d.report);
    let positions: std::collections::HashMap<_, _> = d
        .visible
        .iter()
        .enumerate()
        .filter_map(|(position, &i)| {
            Some((d.report.drivers.get(i)?.module.as_ref()?.index, position))
        })
        .collect();
    let links: Vec<_> = indices
        .iter()
        .map(|&index| {
            let name = names.get(&index).copied().flatten();
            let text = name.map_or_else(|| format!("#{index}"), |id| format!("#{index}  {id}"));
            let target = name.and_then(|_| positions.get(&index).copied());
            (index, text, target)
        })
        .collect();
    let (key, browser, fonts) = (b.clone(), b.clone(), f.clone());
    Box::new(
        Rebuilder::new(
            move || key.drivers.tick(&key.schedule.layout),
            move || {
                let progress = browser.drivers.progress.get() as f64 / 1000.;
                let height = (22. * links.len().min(5) as f64 * progress).round();
                if height < 1. {
                    return fixed(0., Box::new(agg_gui::Spacer::new()));
                }
                let mut content = FlexColumn::new()
                    .with_h_anchor(HAnchor::STRETCH)
                    .with_gap(2.);
                for (index, text, target) in &links {
                    let item = linked_row(&browser, &fonts, *index, text, *target);
                    content = content.add(fixed(20., item));
                }
                let list = agg_gui::ScrollView::new(Box::new(content))
                    .horizontal(false)
                    .vertical(true)
                    .with_fade_color(palette(true).window_fill)
                    .with_h_anchor(HAnchor::STRETCH)
                    .with_v_anchor(VAnchor::STRETCH);
                fixed(height, Box::new(list))
            },
        )
        .with_h_anchor(HAnchor::STRETCH),
    )
}

fn linked_row(b: &Rc<Browser>, f: &Fonts, index: u32, text: &str, target: Option<usize>) -> View {
    let label = line(f, text, 12.);
    let Some(position) = target else {
        return Box::new(
            label
                .with_color(muted())
                .with_name(format!("driver-link-hidden-{index}")),
        );
    };
    let click = b.clone();
    let version = b.version.get();
    Box::new(
        Clickable::new(Box::new(
            label.with_color(ChannelPalette::for_look(true).color(Channel::Network)),
        ))
        .with_h_anchor(HAnchor::STRETCH)
        .with_corner_radius(4.)
        .with_focus_on_click(false)
        .with_name(format!("driver-link-{index}"))
        .on_click(move || {
            // A refresh or a filter change invalidates positions in the old pane.
            if click.version.get() != version {
                return;
            }
            let mut data = click.data.borrow_mut();
            click.drivers.clear();
            click.selection.select(&click, &data, position);
            data.selected = data.visible.get(position).copied();
            click.scroll.set(Some(position));
            click.change();
        }),
    )
}

pub(super) fn detail(b: &Rc<Browser>, f: &Fonts) -> View {
    let d = b.data.borrow();
    let note = f.tr(&d.report.note);
    let footer = label(f, note, 12.)
        .with_wrap(true)
        .with_h_anchor(HAnchor::STRETCH)
        .with_color(muted())
        .with_name("inventory-note");
    let Some(i) = d.selected else {
        b.selection.forget_details();
        return panel(
            column()
                .add(Box::new(line(f, f.tr("No entries to display"), 14.)))
                .add(Box::new(footer)),
        );
    };
    let r = &d.report.rows[i];
    let missing = DriverInfo::default();
    let info = d.report.drivers.get(i).unwrap_or(&missing);
    let mut body = FlexColumn::new()
        .with_h_anchor(HAnchor::STRETCH)
        .with_gap(3.)
        .add(split::identity(
            f,
            crate::fonts::fa::MICROCHIP,
            if r[1] == "Loaded" {
                ChannelPalette::for_look(true).color(Channel::Cpu)
            } else {
                muted()
            },
            "driver-icon",
            line(f, &r[0], 17.).with_name("driver-title"),
            line(f, &r[3], 12.).with_color(muted()),
        ));
    let mut text = format!("{}\n{}", r[0], r[3]);
    let bytes = wired(info);
    for (k, v) in [
        ("State", f.tr(&r[1])),
        ("Version", r[2].as_str()),
        ("Wired", bytes.as_str()),
        ("Vendor", vendor(info)),
    ] {
        let caption = f.tr(k);
        text.push_str(&format!("\n{caption}: {v}"));
        let color = if k == "State" && v == f.tr("Loaded") {
            ChannelPalette::for_look(true).color(Channel::Cpu)
        } else {
            palette(true).text_color
        };
        body = body.add(Box::new(
            row()
                .with_gap(4.)
                .add_flex(Box::new(line(f, caption, 12.).with_color(muted())), 0.61)
                .add_flex(Box::new(line(f, v, 12.).with_color(color)), 0.39),
        ));
    }
    if let Some(module) = &info.module {
        let links = module.linked.as_ref().map(|indices| {
            let names = module_names(&d.report);
            indices
                .iter()
                .map(|index| match names.get(index).copied().flatten() {
                    Some(id) => format!("#{index}  {id}"),
                    None => format!("#{index}"),
                })
                .collect::<Vec<_>>()
        });
        for (key, caption, value) in [
            ("index", "Load index", Some(module.index.to_string())),
            (
                "refs",
                "References",
                module.references.map(|n| n.to_string()),
            ),
            ("size", "Image size", module.image_size.map(format_bytes)),
            (
                "dependencies",
                "Linked modules",
                links.as_ref().map(|v| v.len().to_string()),
            ),
            ("uuid", "UUID", module.uuid.clone()),
        ] {
            let Some(value) = value else { continue };
            let title = f.tr(caption);
            text.push_str(&format!("\n{title}: {value}"));
            let mut tip = value.clone();
            if key == "dependencies" {
                if let Some(names) = links.as_ref().filter(|v| !v.is_empty()) {
                    if names.len() <= 5 {
                        tip = names.join("\n");
                    }
                    text.push('\n');
                    text.push_str(&names.join("\n"));
                }
            }
            let expandable = key == "dependencies" && links.as_ref().is_some_and(|v| !v.is_empty());
            let accent = ChannelPalette::for_look(true).color(Channel::Network);
            let mut field = row()
                .with_gap(4.)
                .add_flex(
                    Box::new(
                        line(f, title, 12.)
                            .with_color(muted())
                            .with_name(format!("driver-{key}-caption")),
                    ),
                    if expandable { 0.65 } else { 0.61 },
                )
                .add_flex(
                    Box::new(
                        line(f, &value, 12.)
                            .with_tooltip(&tip)
                            .with_color(if expandable {
                                accent
                            } else {
                                palette(true).text_color
                            })
                            .with_name(format!("driver-{key}")),
                    ),
                    if expandable { 0.35 } else { 0.39 },
                );
            if expandable {
                let expanded = b.drivers.expanded.get();
                let glyph = if expanded {
                    crate::fonts::fa::ARROW_UP
                } else {
                    crate::fonts::fa::ARROW_DOWN
                };
                field = field.add(Box::new(
                    label(f, glyph.to_string(), 11.).with_color(accent),
                ));
                let toggle = b.clone();
                let mut disclosure = FlexColumn::new()
                    .with_gap(0.)
                    .with_h_anchor(HAnchor::STRETCH)
                    .add(Box::new(
                        Clickable::new(Box::new(field))
                            .with_h_anchor(HAnchor::STRETCH)
                            .with_corner_radius(4.)
                            .with_focus_on_click(false)
                            .with_name("driver-linked-toggle")
                            .on_click(move || toggle.drivers.toggle_links(&toggle)),
                    ));
                if expanded || b.drivers.progress.get() > 0 {
                    if let Some(indices) = &module.linked {
                        disclosure = disclosure.add(link_list(b, &d, f, indices));
                    }
                }
                body = body.add(Box::new(disclosure));
            } else {
                body = body.add(Box::new(field));
            }
        }
    }
    if let Some(third) = info.third_party {
        let kind = if third { "Third-party" } else { "System" };
        let mut description = f.tr(kind).to_owned();
        if info.extension {
            description.push_str(" · ");
            description.push_str(f.tr("Extension"));
        }
        text.push_str(&format!("\n{description}"));
        body = body.add(Box::new(line(f, &description, 13.).with_color(if third {
            ChannelPalette::for_look(true).color(Channel::Energy)
        } else {
            ChannelPalette::for_look(true).color(Channel::Network)
        })));
    }
    if let (Some(value), Some(total)) = (info.wired, totals(&d.report).wired.filter(|n| *n != 0)) {
        use crate::ui::instruments::{Display, Needle};
        let fraction = value as f64 / total as f64;
        let needle = b
            .drivers
            .share
            .borrow_mut()
            .get_or_insert_with(|| Needle::settled(fraction))
            .clone();
        let ring = Display::share(Channel::Memory, fraction, needle, b.state.settings().motion)
            .on_dark_panel();
        let number = share_label(fraction);
        text.push_str(&format!("\n{}: {number}", f.tr("Share of wired memory")));
        let details = column()
            .with_gap(2.)
            .add(Box::new(
                line(f, f.tr("Share of wired memory"), 12.).with_color(muted()),
            ))
            .add(Box::new(
                line(f, &number, 18.)
                    .with_name("driver-share")
                    .with_color(ChannelPalette::for_look(true).color(Channel::Memory)),
            ));
        let content = row()
            .with_v_anchor(VAnchor::STRETCH)
            .add(Box::new(
                SizedBox::new()
                    .with_width(44.)
                    .with_height(44.)
                    .with_child(Box::new(ring)),
            ))
            .add_flex(Box::new(details), 1.);
        body = body.add(fixed(48., Box::new(content)));
    } else {
        b.drivers.share.borrow_mut().take();
    }
    if let Some(path) = &info.path {
        text.push_str(&format!("\n{path}"));
        body = body.add(Box::new(line(f, path, 12.).with_color(muted())));
    }
    body = body.add(Box::new(
        label(f, f.tr("Driver inventory is read-only."), 12.)
            .with_h_anchor(HAnchor::STRETCH)
            .with_wrap(true)
            .with_color(muted())
            .with_name("driver-note"),
    ));
    let fields = split::reveal(b, r[3].clone(), Box::new(body));
    let mut pane = column().with_gap(5.).add_flex(
        Box::new(
            agg_gui::ScrollView::new(fields)
                .horizontal(false)
                .vertical(true)
                .with_fade_color(palette(true).window_fill)
                .with_h_anchor(HAnchor::STRETCH)
                .with_v_anchor(VAnchor::STRETCH),
        ),
        1.,
    );
    let message = b.drivers.message.borrow();
    if !message.is_empty() {
        pane = pane.add(Box::new(
            line(f, f.tr(&message), 12.).with_name("driver-feedback"),
        ));
    }
    if let (Some(path), Some(service)) = (
        &info.path,
        b.state
            .services()
            .filter(|s| !s.is_demo() && s.supports_reveal() && !b.state.replaying()),
    ) {
        let (path, id, show) = (path.clone(), r[3].clone(), b.clone());
        let available = show.drivers.pending.borrow().is_none();
        pane = pane.add(Box::new(
            Button::new(f.tr("Reveal in Finder"), f.ui.clone())
                .secondary()
                .with_name("driver-reveal")
                .with_h_anchor(HAnchor::STRETCH)
                .with_enabled_fn(move || available)
                .on_click(move || {
                    if show.state.replaying() || show.drivers.pending.borrow().is_some() {
                        return;
                    }
                    let (tx, rx) = mpsc::channel();
                    show.drivers.pending.replace(Some(rx));
                    service.reveal_driver(id.clone(), path.clone(), tx);
                    show.change();
                }),
        ));
    }
    let copy = b.clone();
    panel(
        pane.add(Box::new(
            Button::new(f.tr("Copy details"), f.ui.clone())
                .with_h_anchor(HAnchor::STRETCH)
                .with_name("driver-copy")
                .on_click(move || {
                    agg_gui::clipboard::set_text(&text);
                    *copy.drivers.message.borrow_mut() = "Details copied.".into();
                    copy.change();
                }),
        ))
        .add(Box::new(footer)),
    )
}

fn share_label(fraction: f64) -> String {
    if fraction > 0. && fraction < 0.001 {
        "<0.1%".into()
    } else {
        format!("{:.1}%", fraction * 100.)
    }
}

#[test]
fn small_allocations_are_distinct_from_zero() {
    assert_eq!(share_label(0.), "0.0%");
    assert_eq!(share_label(22732. / 66794291.), "<0.1%");
    assert_eq!(share_label(0.001), "0.1%");
}
