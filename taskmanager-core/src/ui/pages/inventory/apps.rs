//! Installed app selection is separate from sizing marks. A confirmation
//! always targets exactly one application and its explicitly checked files.
mod review;
use super::super::artwork::{badge, paint_icon};
use super::*;
use crate::ui::SecondaryButton as _;
use crate::{
    fonts::fa,
    format::format_bytes,
    platform::inventory::apps::{AppIcon, Application, PackageSource, Removal},
    ui::instruments::{transition::Transition, Display},
};
use agg_gui::{Checkbox, LabelAlign, SizedBox};
use std::collections::BTreeSet;

#[derive(Default)]
pub(super) struct Control {
    marks: RefCell<BTreeSet<usize>>,
    fills: RefCell<std::collections::BTreeMap<usize, Transition>>,
    files: RefCell<BTreeSet<usize>>,
    review: Cell<bool>,
    height: Cell<f64>,
    slide: RefCell<Option<Transition>>,
    pub removing: Cell<bool>,
    target: Cell<Option<usize>>,
}
impl Control {
    pub fn clear_marks(&self) {
        self.marks.borrow_mut().clear();
        self.fills.borrow_mut().clear();
    }
    fn fill(&self, i: usize) -> f64 {
        let mut fills = self.fills.borrow_mut();
        if let Some(slide) = fills.get_mut(&i) {
            let value = slide.tick();
            if !slide.is_animating() {
                fills.remove(&i);
            }
            return value;
        }
        if self.marks.borrow().contains(&i) {
            1.
        } else {
            0.
        }
    }
    fn toggle(&self, i: usize, mode: crate::settings::Motion) {
        let from = self.fill(i);
        let mut marks = self.marks.borrow_mut();
        let to = if marks.insert(i) {
            1.
        } else {
            marks.remove(&i);
            0.
        };
        self.fills
            .borrow_mut()
            .insert(i, Transition::navigation(from, to, mode));
    }
    pub fn reset(&self) {
        self.review.set(false);
        self.slide.borrow_mut().take();
        self.height.set(0.);
        self.files.borrow_mut().clear();
    }
    fn animate(&self, b: &Browser, open: bool) {
        self.review.set(open);
        self.slide.replace(Some(Transition::drawer(
            self.height.get(),
            if open { 84. } else { 0. },
            b.state.settings().motion,
        )));
        b.change();
    }
    fn tick(&self) -> u64 {
        if let Some(slide) = self.slide.borrow_mut().as_mut() {
            self.height.set(slide.tick());
        }
        // A rounded pixel can reach full height while the drawer is still opening.
        // Reserve the final rebuild (and confirmation) for the exact endpoint.
        // Also reserve zero for the fully closed drawer so the Uninstall
        // button is restored even when the last step is under half a pixel.
        let height = self.height.get() * 2.;
        if self.review.get() {
            height.floor() as u64
        } else {
            height.ceil() as u64
        }
    }
}

fn remove(b: &Browser) {
    let Some(provider) = b.state.services() else {
        return;
    };
    if !b.apps.review.get()
        || b.apps.height.get() != 84.
        || b.pending.borrow().is_some()
        || b.state.replaying()
    {
        return;
    }
    let mut d = b.data.borrow_mut();
    if d.stale {
        return;
    }
    let Some(i) = d.selected else { return };
    let Some(app) = d.report.apps.get(i) else {
        return;
    };
    let Some(revision) = app.revision else { return };
    let pending = if app.package.is_some() {
        "Removing package…"
    } else if app.windows_installer {
        "Waiting for Windows Installer…"
    } else {
        "Moving to Trash…"
    };
    let related = app
        .related
        .iter()
        .flatten()
        .enumerate()
        .filter(|(n, _)| b.apps.files.borrow().contains(n))
        .map(|(_, file)| file.clone())
        .collect();
    let choice = Removal {
        row: d.report.rows[i].clone(),
        revision,
        related,
    };
    let (send, recv) = mpsc::channel();
    b.pending.replace(Some(recv));
    b.apps.removing.set(true);
    b.loading.set(Some(agg_gui::clock::now()));
    b.apps.target.set(Some(i));
    b.apps.animate(b, false);
    d.report.note = pending.into();
    drop(d);
    provider.uninstall(choice, send);
}

pub(super) fn finish(b: &Browser, result: Result<Report, String>) {
    let mut d = b.data.borrow_mut();
    b.apps.files.borrow_mut().clear();
    match result {
        Ok(report) => {
            b.apps.reset();
            b.state.capture_report(Request::Applications, &report);
            b.apps.clear_marks();
            d.report = report;
            d.selected = None;
            d.filter(Request::Applications, b.state.settings().language);
        }
        Err(message) => d.report.note = message,
    }
    b.change();
}

pub(super) fn build(b: Rc<Browser>, f: &Fonts, toolbar: View) -> View {
    let (key, footer, fonts) = (b.clone(), b.clone(), f.clone());
    let summary = Rebuilder::new(
        move || key.poll(),
        move || {
            let d = footer.data.borrow();
            let marks = footer.apps.marks.borrow();
            let count = format!(
                "{} {} {} {}",
                d.visible.len(),
                fonts.tr("of"),
                d.report.rows.len(),
                fonts.tr("shown")
            );
            let mut content = row().add_flex(
                Box::new(line(&fonts, &count, 13.).with_name("inventory-count")),
                1.,
            );
            if !marks.is_empty() {
                let total = marked_size(&d.report.apps, &marks);
                let text = format!(
                    "{} {} · {}",
                    marks.len(),
                    fonts.tr("marked"),
                    total.map_or_else(|| "—".into(), format_bytes)
                );
                content = content.add(Box::new(
                    line(&fonts, &text, 13.)
                        .with_color(ink(Channel::Network))
                        .with_name("app-marked"),
                ));
            }
            Box::new(content)
        },
    )
    .with_h_anchor(HAnchor::STRETCH);
    let (key, detail, fonts) = (b.clone(), b.clone(), f.clone());
    let details = Rebuilder::new(
        move || (key.version.get() << 8) | key.apps.tick(),
        move || details(&detail, &fonts),
    )
    .with_h_anchor(HAnchor::STRETCH)
    .with_v_anchor(VAnchor::STRETCH);
    let list = card(
        column()
            .add_flex(table(&b, f), 1.)
            .add(fixed(23., Box::new(summary))),
    );
    let split = row()
        .with_v_anchor(VAnchor::STRETCH)
        .add_flex(list, 0.96)
        .add_flex(Box::new(details), 1.04);
    Box::new(
        column()
            .with_padding(14.)
            .add(fixed(36., toolbar))
            .add_flex(Box::new(split), 1.),
    )
}

fn marked_size(apps: &[Application], marks: &BTreeSet<usize>) -> Option<u64> {
    let mut counted = BTreeSet::new();
    marks.iter().try_fold(0u64, |sum, &index| {
        let app = apps.get(index)?;
        if app
            .package
            .as_ref()
            .is_some_and(|id| !counted.insert((app.package_source, id)))
        {
            return Some(sum);
        }
        sum.checked_add(app.size?)
    })
}

fn table(b: &Rc<Browser>, f: &Fonts) -> View {
    let (rows, click, sort, header, paint) =
        (b.clone(), b.clone(), b.clone(), b.clone(), b.clone());
    let lang = f.language;
    let table = Table::builder()
        .columns(vec![
            TableColumn::exact(33.).clip(true),
            TableColumn::remainder().at_least(105.).clip(true),
            TableColumn::exact(97.).clip(true),
        ])
        .sense_click(true)
        .header_height(33.)
        .scroll_to_row_cell(b.scroll.clone())
        .rows_provider(Box::new(move || TableRows::Homogeneous {
            count: rows.data.borrow().visible.len(),
            height: 42.,
        }))
        .on_row_click(Box::new(move |row, col| {
            let mut d = click.data.borrow_mut();
            let Some(&i) = d.visible.get(row) else { return };
            if col == 0 {
                click.apps.toggle(i, click.state.settings().motion);
            } else if d.selected != Some(i) {
                click.selection.select(&click, &d, row);
                click.apps.reset();
                d.selected = Some(i);
            }
            click.change();
        }))
        .header_click(Box::new(move |col, _, _| {
            if col == 0 {
                sort.apps.clear_marks();
                sort.change();
            } else {
                sort.update(|d| {
                    d.descending = d.sort == Some(col - 1) && !d.descending;
                    d.sort = Some(col - 1);
                });
            }
            EventResult::Consumed
        }))
        .header_painter(Box::new(move |cell, ctx| {
            let d = header.data.borrow();
            ctx.set_font(cell.font.clone());
            if cell.col == 0 {
                if !header.apps.marks.borrow().is_empty() {
                    draw_text(ctx, cell.rect, "×", false, cell.visuals.text_color);
                }
                return;
            }
            let active = d.sort == Some(cell.col - 1);
            let title = lang.text(if cell.col == 1 { "Name" } else { "Size" });
            if active {
                let r = cell.rect;
                let x = if cell.col == 2 {
                    r.x + 16.
                } else {
                    r.x + r.width - 16.
                };
                let y = r.y + r.height * 0.5;
                let dy = if d.descending { -3. } else { 3. };
                ctx.begin_path();
                ctx.move_to(x - 5., y - dy);
                ctx.line_to(x + 5., y - dy);
                ctx.line_to(x, y + dy);
                ctx.set_fill_color(cell.visuals.accent);
                ctx.fill();
            }
            draw_text(
                ctx,
                cell.rect,
                title,
                cell.col == 2,
                if active {
                    cell.visuals.accent
                } else {
                    cell.visuals.text_dim
                },
            );
        }))
        .cell_painter(Box::new(move |cell, ctx| {
            let d = paint.data.borrow();
            let Some(&i) = d.visible.get(cell.row) else {
                return;
            };
            split::highlight(&paint, &d, i, cell, ctx);
            let mut r = cell.rect;
            let v = cell.visuals;
            ctx.set_font(cell.font.clone());
            if cell.col == 0 {
                let fill = paint.apps.fill(i);
                ctx.begin_path();
                ctx.rounded_rect(r.x + 7., r.y + 12., 18., 18., 5.);
                ctx.set_fill_color(v.text_dim.with_alpha(0.18).lerp(v.accent, fill as f32));
                ctx.fill();
                if fill > 0. {
                    let text = fa::CHECK.to_string();
                    ctx.set_font_size(9. + 4. * fill);
                    ctx.set_fill_color(Color::rgba(1., 1., 1., fill as f32));
                    if let Some(m) = ctx.measure_text(&text) {
                        ctx.fill_text(
                            &text,
                            r.x + 16. - m.width / 2.,
                            r.y + m.centered_baseline_y(r.height),
                        );
                    }
                }
            } else if cell.col == 1 {
                let name = &d.report.rows[i][0];
                if let Some(icon) = d.report.apps.get(i).and_then(|app| app.icon.as_ref()) {
                    paint_icon(ctx, icon, r.x - 1., r.y + 5., 32.);
                } else {
                    let (glyph, color) = badge(name);
                    ctx.begin_path();
                    ctx.rounded_rect(r.x + 2., r.y + 8., 26., 26., 7.);
                    ctx.set_fill_color(v.window_fill.lerp(color, 0.16));
                    ctx.fill();
                    ctx.set_fill_color(color);
                    ctx.set_font_size(14.);
                    let text = glyph.to_string();
                    if let Some(m) = ctx.measure_text(&text) {
                        ctx.fill_text(
                            &text,
                            r.x + 15. - m.width / 2.,
                            r.y + m.centered_baseline_y(r.height),
                        );
                    }
                }
                r.x += 30.;
                r.width -= 30.;
                if let Some(app) = d.report.apps.get(i).filter(|a| a.package.is_some()) {
                    let mut title = r;
                    title.y += 9.;
                    draw_text(ctx, title, name, false, v.text_color);
                    let source = review::source(app.package_source, false);
                    ctx.set_font_size(11.);
                    let sub = agg_gui::widgets::table_clip_text_to_width(
                        ctx,
                        &review::caption(lang.text(source), app),
                        r.width - 18.,
                    );
                    if let Some(m) = ctx.measure_text(&sub) {
                        ctx.set_fill_color(v.text_dim);
                        ctx.fill_text(&sub, r.x + 9., r.y - 9. + m.centered_baseline_y(r.height));
                    }
                } else {
                    draw_text(ctx, r, name, false, v.text_color);
                }
            } else {
                let value = d
                    .report
                    .apps
                    .get(i)
                    .and_then(|a| a.size)
                    .map(format_bytes)
                    .unwrap_or_else(|| "—".into());
                draw_text(ctx, r, &value, true, v.text_color);
            }
        }))
        .build(f.ui.clone());
    Box::new(table)
}

fn line(f: &Fonts, text: &str, size: f64) -> agg_gui::Label {
    label(f, text, size)
        .with_h_anchor(HAnchor::STRETCH)
        .with_ellipsis_if_clipped(true)
        .with_tooltip(text)
}
fn date(secs: Option<i64>) -> String {
    let Some(t) = secs.and_then(|s| time::OffsetDateTime::from_unix_timestamp(s).ok()) else {
        return "—".into();
    };
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02} UTC",
        t.year(),
        u8::from(t.month()),
        t.day(),
        t.hour(),
        t.minute()
    )
}
fn details(b: &Rc<Browser>, f: &Fonts) -> View {
    let d = b.data.borrow();
    let mut body = column().with_gap(9.);
    let note = line(f, f.tr(&d.report.note), 12.)
        .with_dim(true)
        .with_name("inventory-note");
    let Some(i) = d.selected else {
        b.selection.forget_details();
        if let Some(start) = b.loading.get() {
            body = body.add(Box::new(Display::channel_activity(
                Channel::Network,
                start,
                b.state.settings().motion,
            )));
        } else {
            body = body.add(Box::new(label(f, f.tr("No entries to display"), 16.)));
        }
        return card(body.add(Box::new(note)));
    };
    let r = &d.report.rows[i];
    let missing = Application::default();
    let app = d.report.apps.get(i).unwrap_or(&missing);
    let settings = if app.revision.is_none() && !d.stale && b.pending.borrow().is_none() {
        host::button(b, f)
    } else {
        None
    };
    let external = settings.is_some();
    let note = if external {
        host::notice(b)
            .map(|msg| line(f, f.tr(msg), 12.).with_name("inventory-note"))
            .unwrap_or(note)
    } else {
        note
    };
    let can_remove =
        !d.stale && app.revision.is_some() && !b.state.replaying() && b.pending.borrow().is_none();
    let icon: View = if let Some(icon) = &app.icon {
        Box::new(DetailIcon {
            icon: icon.clone(),
            bounds: Default::default(),
            children: vec![],
        })
    } else {
        let (glyph, color) = badge(&r[0]);
        Box::new(
            Container::new()
                .with_background(current_visuals().window_fill.lerp(color, 0.16))
                .with_corner_radius(15.)
                .with_inner_padding(agg_gui::Insets {
                    top: 5.,
                    ..Default::default()
                })
                .with_h_anchor(HAnchor::STRETCH)
                .with_v_anchor(VAnchor::STRETCH)
                .add(Box::new(
                    row().with_v_anchor(VAnchor::STRETCH).add_flex(
                        Box::new(
                            label(f, glyph.to_string(), 31.)
                                .with_color(color)
                                .with_align(LabelAlign::Center)
                                .with_v_anchor(VAnchor::CENTER)
                                .with_h_anchor(HAnchor::STRETCH),
                        ),
                        1.,
                    ),
                )),
        )
    };
    let subtitle = format!("{}   ·   {}", r[1], f.tr(&r[2]));
    let heading = column()
        .with_gap(4.)
        .add(Box::new(line(f, &r[0], 22.).with_name("app-name")))
        .add(Box::new(line(f, &subtitle, 14.).with_dim(true)));
    let top = row()
        .with_v_anchor(VAnchor::STRETCH)
        .add(Box::new(
            SizedBox::new()
                .with_width(60.)
                .with_height(60.)
                .with_child(icon),
        ))
        .add_flex(Box::new(heading), 1.);
    body = body.add(fixed(
        60.,
        split::reveal(b, format!("{} {}", r[0], r[3]), Box::new(top)),
    ));
    if !app.package_source.flatpak()
        && app.package_source != PackageSource::Msix
        && r[3] != "—"
        && !r[3].is_empty()
    {
        body = body.add(Box::new(line(f, &r[3], 13.).with_dim(true)));
    }
    let publisher = if app.publisher.is_empty() {
        "—".into()
    } else {
        app.publisher.clone()
    };
    let mut fields = vec![("Publisher", publisher)];
    if app.package_source == PackageSource::Msix {
        fields.push(("Application ID", app.identifier.clone()));
    } else if let Some(id) = &app.package {
        fields = vec![
            ("Package", id.clone()),
            (
                "Installed size",
                app.size.map_or_else(|| "—".into(), format_bytes),
            ),
        ];
        if !app.publisher.is_empty() {
            fields.push(("Publisher", app.publisher.clone()));
        }
        if app.package_source.flatpak() {
            fields[0] = ("Application ID", app.identifier.clone());
            if let Some((_, branch)) = id.rsplit_once('/') {
                fields.push(("Branch", branch.into()));
            }
        }
    } else if app.windows_installer || external {
        if let Some(size) = app.size {
            fields.push(("Estimated size", format_bytes(size)));
        }
    } else {
        fields.extend([
            ("Last opened", date(app.opened)),
            ("Modified", date(app.modified)),
        ]);
    }
    let title_share = if external { 0.46 } else { 0.38 };
    for (title, value) in fields {
        body = body.add(Box::new(
            row()
                .add_flex(
                    Box::new(line(f, f.tr(title), 13.).with_dim(true)),
                    title_share,
                )
                .add_flex(
                    Box::new(line(f, &value, 13.).with_name(format!("app-meta-{title}"))),
                    1. - title_share,
                ),
        ));
    }
    let mut bar = if let Some(button) = settings {
        let name = r[0].clone();
        let owner = b.clone();
        let copy = Box::new(
            Button::new(f.tr("Copy name"), f.ui.clone())
                .secondary()
                .with_v_anchor(VAnchor::CENTER)
                .with_name("app-copy-name")
                .on_click(move || {
                    agg_gui::clipboard::set_text(&name);
                    owner.host.result.set(Some(host::Outcome::Copied(i)));
                    owner.change();
                }),
        );
        row()
            .with_v_anchor(VAnchor::STRETCH)
            .add(copy)
            .add_flex(Box::new(agg_gui::Spacer::new()), 1.)
            .add(button)
    } else {
        let count = app
            .related
            .as_ref()
            .map_or_else(|| "—".into(), |v| v.len().to_string());
        let section = if app.package.is_some() {
            f.tr(review::source(app.package_source, true)).to_owned()
        } else if app.windows_installer {
            "Windows Installer".to_string()
        } else {
            format!("{} ({count})", f.tr("Related files"))
        };
        row()
            .with_v_anchor(VAnchor::STRETCH)
            .add_flex(Box::new(line(f, &section, 16.)), 1.)
    };
    let launchers = review::launchers(&d.report, app);
    let height = b.apps.height.get();
    if height > 0. && (app.package_source == PackageSource::Msix || !launchers.is_empty()) {
        bar = bar.add(review::scope(f, launchers.len(), height));
    } else if can_remove && !b.apps.review.get() && height == 0. {
        let ask = b.clone();
        bar = bar.add(Box::new(
            Button::new(f.tr("Uninstall…"), f.ui.clone())
                .with_v_anchor(VAnchor::CENTER)
                .with_name("app-review")
                .on_click(move || ask.apps.animate(&ask, true)),
        ));
    } else if !can_remove && !external {
        bar = bar.add(Box::new(label(f, f.tr("Read only"), 13.).with_dim(true)));
    }
    let gap = 9. * height / 84.;
    let mut controls = column().with_gap(gap).add(fixed(34., Box::new(bar)));
    if height > 0. {
        controls = controls.add(fixed(height, review::review(b, f, &r[0], app)));
    }
    body = body.add(fixed(34. + gap + height, Box::new(controls)));
    let mut files = FlexColumn::new()
        .with_h_anchor(HAnchor::STRETCH)
        .with_gap(6.);
    if external {
        for hint in [
            "Find this app by name in Installed apps.",
            "Choose Uninstall if Windows offers it.",
        ] {
            files = files.add(Box::new(line(f, f.tr(hint), 13.)));
        }
    } else if let Some(id) = &app.package {
        files = review::members(
            f,
            &launchers,
            &d.report.apps,
            app.package_source,
            id,
            !d.stale && app.revision.is_some() && !b.state.replaying(),
        );
    } else if app.windows_installer {
        files = files
            .add(Box::new(line(f, f.tr("Product code"), 12.).with_dim(true)))
            .add(Box::new(
                line(f, &app.identifier, 13.).with_name("app-product-code"),
            ))
            .add(Box::new(
                line(
                    f,
                    f.tr("Save your work and close the app before continuing."),
                    13.,
                )
                .with_dim(true),
            ));
    } else if let Some(related) = &app.related {
        if related.is_empty() {
            files = files.add(Box::new(
                line(f, f.tr("No matching files found"), 13.).with_dim(true),
            ));
        }
        for (n, file) in related.iter().enumerate() {
            let mut entry = row().with_v_anchor(VAnchor::STRETCH);
            if can_remove {
                let edit = b.clone();
                entry = entry.add(Box::new(
                    Checkbox::new("", f.ui.clone(), b.apps.files.borrow().contains(&n))
                        .with_v_anchor(VAnchor::CENTER)
                        .with_name(format!("app-related-{n}"))
                        .on_change(move |checked| {
                            if checked {
                                edit.apps.files.borrow_mut().insert(n);
                            } else {
                                edit.apps.files.borrow_mut().remove(&n);
                            }
                            edit.change();
                        }),
                ));
            }
            let text = column()
                .with_gap(2.)
                .add(Box::new(line(f, f.tr(&file.kind), 14.)))
                .add(Box::new(line(f, &file.path, 11.5).with_dim(true)));
            files = files.add(fixed(45., Box::new(entry.add_flex(Box::new(text), 1.))));
        }
    } else {
        files = files.add(Box::new(
            line(f, f.tr("Related file information unavailable"), 13.).with_dim(true),
        ));
    }
    body = body.add_flex(performance::scroll(Box::new(files)), 1.);
    if let Some(start) = b.loading.get().filter(|_| !b.state.replaying()) {
        let activity =
            Display::channel_activity(Channel::Network, start, b.state.settings().motion)
                .with_name("app-activity");
        body = body.add(Box::new(activity));
    }
    let footer = review::notice(f, note, &d.report.note, b.apps.target.get() == Some(i));
    card(body.add(footer))
}

struct DetailIcon {
    icon: AppIcon,
    bounds: agg_gui::Rect,
    children: Vec<View>,
}
impl agg_gui::Widget for DetailIcon {
    fn type_name(&self) -> &'static str {
        "AppIcon"
    }
    fn children(&self) -> &[View] {
        &self.children
    }
    fn children_mut(&mut self) -> &mut Vec<View> {
        &mut self.children
    }
    fn bounds(&self) -> agg_gui::Rect {
        self.bounds
    }
    fn set_bounds(&mut self, b: agg_gui::Rect) {
        self.bounds = b;
    }
    fn on_event(&mut self, _: &agg_gui::Event) -> agg_gui::EventResult {
        agg_gui::EventResult::Ignored
    }
    fn layout(&mut self, available: agg_gui::Size) -> agg_gui::Size {
        available
    }
    fn paint(&mut self, ctx: &mut dyn agg_gui::DrawCtx) {
        let r = self.bounds;
        let size = r.width.min(r.height);
        paint_icon(
            ctx,
            &self.icon,
            (r.width - size) / 2.,
            (r.height - size) / 2.,
            size,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::Control;
    use crate::settings::Motion;
    use agg_gui::clock;
    use std::time::Duration;
    #[test]
    fn shared_packages_are_counted_once() {
        use super::Application;
        let app = Application {
            size: Some(48),
            package: Some("suite".into()),
            ..Default::default()
        };
        let apps = [
            app.clone(),
            app,
            Application {
                size: Some(2),
                ..Default::default()
            },
            Application::default(),
        ];
        assert_eq!(super::marked_size(&apps, &[0, 1, 2].into()), Some(50));
        assert_eq!(super::marked_size(&apps, &[0, 3].into()), None);
    }

    #[test]
    fn same_flatpak_in_two_installations_counts_twice() {
        use crate::platform::inventory::apps::{Application, PackageSource};
        let mut app = Application {
            size: Some(48),
            package: Some("app/org.example.Editor/x86_64/stable".into()),
            package_source: PackageSource::FlatpakUser,
            ..Default::default()
        };
        let user = app.clone();
        app.package_source = PackageSource::FlatpakSystem;
        assert_eq!(super::marked_size(&[user, app], &[0, 1].into()), Some(96));
    }

    #[test]
    fn reversing_a_mark_keeps_the_current_fill() {
        let _time = clock::scoped_virtual(None);
        let control = Control::default();
        control.toggle(2, Motion::Fps60);
        clock::advance(Duration::from_millis(50));
        let partial = control.fill(2);
        assert!(partial > 0. && partial < 1.);
        control.toggle(2, Motion::Fps60);
        assert!((control.fill(2) - partial).abs() < 1e-6);
        clock::advance(Duration::from_millis(250));
        assert_eq!(control.fill(2), 0.);
        assert!(control.fills.borrow().is_empty());
        control.toggle(1, Motion::Off);
        assert_eq!(control.fill(1), 1.);
        control.clear_marks();
        assert_eq!(control.fill(1), 0.);
    }
}
