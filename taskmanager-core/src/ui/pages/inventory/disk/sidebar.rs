//! Volume cards, scan breakdown and history for the Disk Space inspector.
use super::*;
use agg_gui::widgets::Stack;
pub(super) fn capacity_list(disk: &Rc<Disk>, f: &Fonts) -> View {
    let v = disk.volumes.data.borrow();
    let light = Color::rgb(0.9, 0.93, 1.);
    let mut rows = FlexColumn::new()
        .with_h_anchor(HAnchor::STRETCH)
        .with_padding(8.)
        .with_gap(10.)
        .add(Box::new(
            label(f, f.tr("Mounted volumes"), 21.)
                .with_color(light)
                .with_strong(true),
        ))
        .add(Box::new(
            label(
                f,
                f.tr("Select a volume and press Start, or choose a folder."),
                14.,
            )
            .with_color(light)
            .with_wrap(true),
        ));
    if v.report.rows.is_empty() {
        rows = rows.add(Box::new(
            label(f, &v.report.note, 14.)
                .with_color(light)
                .with_wrap(true),
        ));
    }
    for (i, r) in v.report.rows.iter().enumerate() {
        let selected = disk.selected.get() == i;
        let mut item = FlexColumn::new()
            .with_padding(12.)
            .with_gap(5.)
            .with_h_anchor(HAnchor::STRETCH);
        let mut title = row().add_flex(
            Box::new(
                label(f, &r[0], 16.)
                    .with_ellipsis_if_clipped(true)
                    .with_color(light),
            ),
            1.,
        );
        if let Some(&(used, total)) = v.report.capacity.get(&r[3]).filter(|p| p.1 > 0) {
            let pct = 100. * used as f32 / total as f32;
            title = title.add(Box::new(
                label(f, format!("{pct:.1}% {}", f.tr("used")), 14.).with_color(light),
            ));
            item = item
                .add(Box::new(title))
                .add(Box::new(Display::meter(
                    Channel::Disk,
                    Reading::Value(pct),
                    false,
                )))
                .add(Box::new(
                    label(
                        f,
                        format!(
                            "{} {} {} {}",
                            r[2],
                            f.tr("available"),
                            f.tr("of"),
                            format_bytes(total)
                        ),
                        13.,
                    )
                    .with_color(light),
                ));
        } else {
            item = item.add(Box::new(title));
        }
        item = item.add(Box::new(
            label(f, &r[3], 13.)
                .with_h_anchor(HAnchor::STRETCH)
                .with_ellipsis_if_clipped(true)
                .with_color(Color::rgb(0.61, 0.75, 0.89))
                .with_name(format!("volume-mount-{i}")),
        ));
        let d = disk.clone();
        rows = rows.add(Box::new(
            Clickable::new(Box::new(item))
                .with_background(if selected {
                    Color::rgb(0.11, 0.23, 0.36)
                } else {
                    Color::rgb(0.10, 0.13, 0.19)
                })
                .with_corner_radius(8.)
                .with_h_anchor(HAnchor::STRETCH)
                .with_tooltip(&r[3])
                .with_name(format!("volume-card-{i}"))
                .on_click(move || {
                    d.follow_scan.set(false);
                    d.selected.set(i);
                    d.change();
                }),
        ));
    }
    performance::scroll(Box::new(rows))
}

pub(super) fn sidebar(disk: &Rc<Disk>, f: &Fonts, d: &Listing) -> View {
    let mut info = FlexColumn::new()
        .with_h_anchor(HAnchor::STRETCH)
        .with_gap(3.);
    let header = |title: &str| Box::new(label(f, f.tr(title), 16.).with_strong(true));
    let line = |name: &str, value: u64, color: Option<Color>| {
        let mut item = row().with_gap(6.);
        if let Some(color) = color {
            item = item.add(Box::new(
                label(f, crate::fonts::fa::CIRCLE.to_string(), 10.).with_color(color),
            ));
        }
        Box::new(
            item.add_flex(
                Box::new(
                    label(f, name, 14.)
                        .with_tooltip(name)
                        .with_ellipsis_if_clipped(true),
                ),
                1.,
            )
            .add(Box::new(label(f, format_bytes(value), 13.).with_dim(true))),
        )
    };
    let volumes = disk.volumes.data.borrow();
    if let Some(r) = volumes.report.rows.get(disk.selected.get()) {
        if let Some(&(used, total)) = volumes.report.capacity.get(&r[3]).filter(|v| v.1 > 0) {
            info = info
                .add(Box::new(
                    row()
                        .add_flex(
                            Box::new(
                                label(f, &r[0], 16.)
                                    .with_strong(true)
                                    .with_ellipsis_if_clipped(true)
                                    .with_name("volume-title"),
                            ),
                            1.,
                        )
                        .add(Box::new(label(f, format_bytes(total), 14.))),
                ))
                .add(Box::new(Display::meter(
                    Channel::Disk,
                    Reading::Value(100. * used as f32 / total as f32),
                    false,
                )))
                .add(Box::new(
                    label(
                        f,
                        format!("{} {}   ·   {} {}", r[1], f.tr("used"), r[2], f.tr("free")),
                        13.,
                    )
                    .with_dim(true),
                ));
        }
    }
    if let Some(s) = &d.report.scan {
        info = info
            .add(fixed(4., Box::new(label(f, "", 1.))))
            .add(Box::new(row().add_flex(header("File type"), 1.).add(
                Box::new(label(f, format_bytes(s.bytes), 14.).with_name("disk-total")),
            )));
        for (i, n) in s.types.iter().enumerate() {
            if *n > 0 {
                let key = Scope::Type(i);
                info = info.add(entry(
                    disk,
                    f,
                    d,
                    key,
                    line(f.tr(KINDS[i]), *n, Some(type_color(i))),
                    *n,
                    type_color(i),
                ));
            }
        }
        if !s.folders.is_empty() {
            info = info.add(header("Largest folders"));
            for (i, (name, value)) in s.folders.iter().take(5).enumerate() {
                let key = Scope::Folder(i);
                info = info.add(entry(
                    disk,
                    f,
                    d,
                    key,
                    line(name, *value, None),
                    *value,
                    current_visuals().accent,
                ));
            }
        }
    }
    if !disk.state().replaying() {
        let clear = disk.clone();
        let history = disk.state().diagnostics();
        let mut title = row().add_flex(header("History"), 1.);
        if !history.scans.is_empty() {
            title = title.add(Box::new(
                Button::new(f.tr("Clear"), f.ui.clone())
                    .with_name("disk-clear")
                    .secondary()
                    .on_click(move || {
                        clear.state().diagnostics().scans.clear();
                        clear.files.view.scan_index.set(0);
                        clear.files.view.scope.set(None);
                        clear.change();
                    }),
            ));
        }
        info = info.add(Box::new(title));
        if history.scans.is_empty() {
            info = info.add(Box::new(
                label(f, f.tr("Completed scans appear here."), 13.).with_dim(true),
            ));
        }
        for (i, (_, item)) in history.scans.iter().enumerate() {
            let Some(scan) = item.scan.as_ref() else {
                continue;
            };
            let restore = disk.clone();
            let caption = format!("{}   ·   {} {}", scan.root, scan.files, f.tr("files"));
            info = info.add(Box::new(
                Clickable::new(line(&caption, scan.bytes, None))
                    .with_h_anchor(HAnchor::STRETCH)
                    .with_name(format!("disk-history-{i}"))
                    .with_tooltip(&item.note)
                    .on_click(move || {
                        if !restore.busy() {
                            restore.restore(i, None);
                        }
                    }),
            ));
        }
    }
    card(column().add_flex(performance::scroll(Box::new(info)), 1.))
}

// Keep the denominator fixed to the whole scan, even when a search has
// reduced the file list to a single match.
fn entry(
    disk: &Rc<Disk>,
    f: &Fonts,
    d: &Listing,
    key: Scope,
    label: View,
    bytes: u64,
    color: Color,
) -> View {
    let fraction = d
        .report
        .scan
        .as_ref()
        .filter(|s| s.bytes > 0)
        .map_or(0., |s| (bytes as f64 / s.bytes as f64).min(1.));
    let active = d.scope == Some(key);
    let tint = color.with_alpha(if active { 0.34 } else { 0.14 });
    let mut bar = row().with_gap(0.).with_v_anchor(VAnchor::STRETCH);
    if fraction > 0. {
        bar = bar.add_flex(
            Box::new(
                Container::new()
                    .with_background(tint)
                    .with_corner_radius(4.)
                    .with_v_anchor(VAnchor::STRETCH)
                    .with_h_anchor(HAnchor::STRETCH),
            ),
            fraction,
        );
    }
    if fraction < 1. {
        bar = bar.add_flex(Box::new(agg_gui::Spacer::new()), 1. - fraction);
    }
    let content = Stack::new()
        .with_h_anchor(HAnchor::STRETCH)
        .with_v_anchor(VAnchor::STRETCH)
        .add(Box::new(bar))
        .add(Box::new(
            row()
                .with_padding(2.)
                .with_v_anchor(VAnchor::CENTER)
                .add_flex(label, 1.),
        ));
    let id = match key {
        Scope::Type(i) => format!("disk-type-{i}"),
        Scope::Folder(i) => format!("disk-folder-{i}"),
    };
    let name = key.title(&d.report, f).unwrap_or_default();
    let tip = format!(
        "{}   ·   {:.1}%   ·   {}",
        name,
        100. * fraction,
        f.tr(if active {
            "All files"
        } else {
            "Show tracked files"
        })
    );
    let jump = disk.clone();
    fixed(
        22.,
        Box::new(
            Clickable::new(Box::new(content))
                .with_name(id)
                .with_tooltip(tip)
                .with_corner_radius(4.)
                .with_background(color.with_alpha(if active { 0.18 } else { 0. }))
                .with_h_anchor(HAnchor::STRETCH)
                .with_v_anchor(VAnchor::STRETCH)
                .on_click(move || jump.inspect((!active).then_some(key))),
        ),
    )
}
