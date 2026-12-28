//! The Installed Apps list: size marks, names with their icons, and sizes. The
//! cells are painted here, so what a screen reader says of them is here too.
use super::*;
use agg_gui::AccessExt;
use std::hash::{DefaultHasher, Hash, Hasher};

/// What a cell of the app `i` says to a screen reader: the painted text, and in
/// words what the mark and a missing size are painted as.
fn spoken(
    report: &Report,
    marks: &BTreeSet<usize>,
    i: usize,
    col: usize,
    lang: Language,
) -> String {
    let app = report.apps.get(i);
    match col {
        0 if marks.contains(&i) => lang.text("Marked").into(),
        0 => lang.text("Not marked").into(),
        1 => {
            let name = report.rows.get(i).map_or("", |row| row[0].as_str());
            match app.filter(|app| app.package.is_some()) {
                Some(app) => {
                    let source = lang.text(review::source(app.package_source, false));
                    format!("{name}, {}", review::caption(source, app))
                }
                None => name.into(),
            }
        }
        _ => app
            .and_then(|app| app.size)
            .map_or_else(|| lang.text("Size unavailable").into(), format_bytes),
    }
}

/// A number that stays with the app `i` when the list is sorted, filtered or
/// read again. An updated app is a new one here, as it is to the selection.
/// Windows can list a program twice with nothing to tell the two apart, so they
/// are counted in the order of the report.
fn identity(report: &Report, i: usize) -> u64 {
    let known = |i: usize| {
        let app = report.apps.get(i);
        let from = app.map(|app| (&app.identifier, &app.package, app.package_source));
        (report.rows.get(i), from)
    };
    let this = known(i);
    let twins_above = (0..i).filter(|&other| known(other) == this).count();
    let mut hasher = DefaultHasher::new();
    (this, twins_above).hash(&mut hasher);
    hasher.finish()
}

pub(super) fn build(b: &Rc<Browser>, f: &Fonts) -> View {
    let (rows, click, sort, header, paint) =
        (b.clone(), b.clone(), b.clone(), b.clone(), b.clone());
    let (order, text, ids) = (b.clone(), b.clone(), b.clone());
    let lang = f.language;
    let table = agg_gui::Table::builder()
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
        .header_text(move |col| {
            lang.text(["Size mark", "Name", "Size"].get(col).unwrap_or(&""))
                .into()
        })
        .header_state(move |col| {
            let d = order.data.borrow();
            let sorted = d.sort.is_some_and(|sort| sort + 1 == col);
            lang.sorted(sorted.then_some(d.descending)).into()
        })
        .cell_text(move |row, col| {
            let d = text.data.borrow();
            let marks = text.apps.marks.borrow();
            d.visible
                .get(row)
                .map_or_else(String::new, |&i| spoken(&d.report, &marks, i, col, lang))
        })
        .row_id(move |row| {
            let d = ids.data.borrow();
            d.visible.get(row).map_or(0, |&i| identity(&d.report, i))
        })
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
                let fill = paint.apps.sample(i, |t| paint.schedule.paint.tick(t));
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
        .build(f.ui.clone())
        .with_access_name(f.tr("Installed Apps"));
    Box::new(table)
}
