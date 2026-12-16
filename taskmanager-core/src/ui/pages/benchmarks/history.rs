//! Completed measurements only. Reviewing a result is local and never
//! dispatches work or reconstructs a download address.
use super::*;
use crate::state::diagnostics::BenchmarkResult;
use agg_gui::ScrollView;

fn pair(f: &Fonts, result: &BenchmarkResult) -> String {
    let BenchmarkResult {
        kind,
        value,
        other,
        workers,
        ..
    } = *result;
    let text = if disk_pattern(kind).is_some() {
        format!(
            "{}   {value:.2}    ·    {}   {other:.2}",
            f.tr("Write"),
            f.tr("Read")
        )
    } else if workers == 1 {
        format!(
            "{0} 1   {value:.2}    ·    {0} 2   {other:.2} (1 {1})",
            f.tr("Pass"),
            f.tr("thread")
        )
    } else if workers > 0 {
        format!(
            "1 {}  {value:.2}  ·  {workers} {}  {other:.2}",
            f.tr("thread"),
            f.tr("threads")
        )
    } else {
        format!(
            "{}   {value:.2}    ·    {}   {other:.2}",
            f.tr("Average"),
            f.tr("Peak")
        )
    };
    format!("{text} {}", unit(f, kind))
}
fn review(state: &AppState, session: &Session, index: usize) {
    let mut run = session.run.borrow_mut();
    if run.running {
        return;
    }
    let d = state.diagnostics();
    let Some(item) = d.scores.get(index) else {
        return;
    };
    session.slide.borrow_mut().changed();
    let reviewed = Run {
        positions: run.positions.clone(),
        progress: Needle::settled(1.),
        mode: item.kind,
        average: Some(item.value),
        second: Some(item.other),
        workers: item.workers,
        completed: BATCHES,
        source: item.source.clone(),
        review: Some(index),
        ..Default::default()
    };
    let previous = std::mem::replace(&mut *run, reviewed);
    if previous.review.is_none() {
        session.prior.replace(Some(previous));
    }
    session.changed();
}
pub(super) fn build(state: &AppState, f: &Fonts, session: &Rc<Session>) -> View {
    let r = session.run.borrow();
    let idle = !r.running;
    let mut history = FlexColumn::new()
        .with_h_anchor(HAnchor::STRETCH)
        .with_gap(3.);
    let d = state.diagnostics();
    if d.scores.is_empty() {
        history = history.add(Box::new(
            label(f, f.tr("Completed runs will appear here."), 14.).with_dim(true),
        ));
    }
    for (index, result) in d.scores.iter().enumerate() {
        let kind = result.kind;
        let name = f.tr(NAMES[kind]);
        let test = result
            .source
            .as_ref()
            .map_or_else(|| name.to_owned(), |src| format!("{name} · {src}"));
        let rates = pair(f, result);
        let previous =
            d.scores.iter().skip(index + 1).find(|p| {
                p.kind == kind && p.source == result.source && p.workers == result.workers
            });
        let mut line = row()
            .with_v_anchor(VAnchor::STRETCH)
            .with_gap(7.)
            .with_inner_padding(agg_gui::Insets::from_sides(7., 7., 0., 0.))
            .add(Box::new(
                label(f, rail::icon(kind).to_string(), 14.)
                    .with_v_anchor(VAnchor::STRETCH)
                    .with_color(ink(channel(kind))),
            ))
            .add_flex(
                Box::new(
                    label(f, &test, 14.)
                        .with_ellipsis_if_clipped(true)
                        .with_h_anchor(HAnchor::STRETCH)
                        .with_name(format!("bench-name-{index}")),
                ),
                1.,
            );
        let mut title = format!("{test}   ·   {rates}");
        if let Some(prev) = previous.filter(|p| p.value > 0.) {
            let change = 100. * (result.value / prev.value - 1.);
            let delta = format!("{change:+.1}%");
            let metric = if disk_pattern(kind).is_some() {
                "Write"
            } else if result.workers > 0 {
                "SINGLE THREAD"
            } else {
                "Average"
            };
            title.push_str(&format!(
                "\n{}   ·   {}   {delta}",
                f.tr("Change from previous run"),
                f.tr(metric)
            ));
            line = line.add(Box::new(
                label(f, delta, 12.)
                    .with_name(format!("bench-change-{index}"))
                    .with_color(ink(if change >= 0. {
                        Channel::Cpu
                    } else {
                        Channel::Thermals
                    })),
            ));
        }
        // Give the measurement its own line before it can crowd out the
        // test name. Both lines belong to the same review target.
        let mut entry = agg_gui::widgets::WeightedWrapRow::new(157., 26., 2.);
        entry.push(Box::new(line), 1.);
        entry.push(
            Box::new(
                label(f, rates, 12.)
                    .with_h_anchor(HAnchor::STRETCH)
                    .with_v_anchor(VAnchor::CENTER)
                    .with_align(agg_gui::LabelAlign::Right)
                    .with_ellipsis_if_clipped(true)
                    .with_name(format!("bench-result-{index}")),
            ),
            2.,
        );

        let (s, click) = (state.clone(), session.clone());
        let selected = r.review == Some(index);
        history = history.add(Box::new(
            Clickable::new(Box::new(entry))
                .with_h_anchor(HAnchor::STRETCH)
                .with_corner_radius(6.)
                .with_background(current_visuals().accent.with_alpha(if selected {
                    0.2
                } else {
                    0.
                }))
                .with_enabled_fn(move || idle)
                .with_tooltip(title)
                .with_name(format!("bench-review-{index}"))
                .on_click(move || review(&s, &click, index)),
        ));
    }
    let (clear, refresh) = (state.clone(), session.clone());
    let filled = !d.scores.is_empty();
    let head = row()
        .with_v_anchor(VAnchor::STRETCH)
        .add_flex(
            Box::new(label(f, f.tr("Session history"), 17.).with_strong(true)),
            1.,
        )
        .add(Box::new(
            Button::new(f.tr("Clear history"), f.ui.clone())
                .secondary()
                .with_v_anchor(VAnchor::CENTER)
                .with_name("bench-clear")
                .with_enabled_fn(move || filled && idle)
                .on_click(move || {
                    let mut d = clear.diagnostics();
                    d.scores.clear();
                    d.last_suite = None;
                    let mut r = refresh.run.borrow_mut();
                    refresh.prior.take();
                    if r.review.is_some() {
                        *r = Run {
                            mode: r.mode,
                            ..Default::default()
                        };
                    }
                    refresh.offset.set(0.);
                    refresh.changed();
                }),
        ));
    let list = ScrollView::new(Box::new(history))
        .horizontal(false)
        .vertical(true)
        .with_offset_cell(session.offset.clone())
        .with_h_anchor(HAnchor::STRETCH)
        .with_v_anchor(VAnchor::STRETCH);
    card(
        column()
            .with_gap(6.)
            .add(fixed(28., Box::new(head)))
            .add_flex(Box::new(list), 1.),
    )
}
