//! Test navigation and the last complete suite. The position belongs to
//! the page session so mode changes during a suite continue the same slide.
use super::super::navigation;
use super::*;
use crate::fonts::fa;
use agg_gui::SizedBox;

pub(super) fn icon(i: usize) -> char {
    [
        fa::MICROCHIP,
        fa::CUBES,
        fa::MICROCHIP,
        fa::HDD_O,
        fa::HDD_O,
        fa::TELEVISION,
        fa::GLOBE,
    ][i]
}
pub(super) fn build(state: &AppState, f: &Fonts, session: &Rc<Session>) -> View {
    let run = session.run.borrow();
    let idle = !run.running;
    let d = state.diagnostics();
    let mut children: Vec<View> = vec![];
    let mut active = 0;
    for (i, name) in NAMES.iter().enumerate() {
        if (disk_pattern(i).is_some() && state.disk_job().is_none())
            || (i == GPU && state.gpu_job().is_none())
            || (i == INTERNET && state.download_job().is_none())
        {
            continue;
        }
        let selected = run.mode == i;
        if selected {
            active = children.len();
        }
        let switch = session.clone();
        let mut lines = FlexColumn::new()
            .with_h_anchor(HAnchor::STRETCH)
            .with_v_anchor(VAnchor::CENTER)
            .add(Box::new(
                label(f, f.tr(name), 14.)
                    .with_strong(selected)
                    .with_h_anchor(HAnchor::STRETCH)
                    .with_ellipsis_if_clipped(true),
            ));
        if let Some(latest) = d.scores.iter().find(|result| result.kind == i) {
            lines = lines.add(Box::new(
                label(f, format!("{:.2} {}", latest.value, unit(f, i)), 11.5)
                    .with_dim(true)
                    .with_h_anchor(HAnchor::STRETCH)
                    .with_ellipsis_if_clipped(true),
            ));
        }
        let content = row()
            .with_name(format!("bench-row-{i}"))
            .with_v_anchor(VAnchor::STRETCH)
            .with_inner_padding(agg_gui::Insets::from_sides(10., 4., 0., 0.))
            .add(Box::new(
                label(f, icon(i).to_string(), 15.)
                    .with_v_anchor(VAnchor::STRETCH)
                    .with_color(ink(channel(i))),
            ))
            .add_flex(Box::new(lines), 1.);
        children.push(Box::new(
            Clickable::new(Box::new(content))
                .with_name(format!("bench-mode-{i}"))
                .with_tooltip(f.tr(name))
                .with_corner_radius(7.)
                .with_focus_on_click(false)
                .with_enabled_fn(move || idle || selected)
                .on_click(move || {
                    let mut r = switch.run.borrow_mut();
                    if !r.running && (i != r.mode || r.review.is_some()) {
                        switch.slide.borrow_mut().changed();
                        switch.prior.take();
                        *r = Run {
                            mode: i,
                            ..Default::default()
                        };
                        switch.changed();
                    }
                }),
        ));
    }
    let list = navigation::list(
        children,
        active,
        navigation::RowStyle::Benchmark { preferred: 50. },
        session.slide.clone(),
        state.settings().motion,
        "bench-marker",
    );
    let title = label(f, f.tr("Tests"), 16.).with_strong(true);
    let modes = card(
        column()
            .with_gap(5.)
            .add(Box::new(title))
            .add_flex(list, 1.),
    );
    let all = session.clone();
    let start = state.clone();
    let score = d
        .last_suite
        .map_or_else(|| "—".into(), |rates| format!("{:.0}", points(rates)));
    let mut tip=f.tr("The score uses the geometric mean of three single-thread rates. 1000 points corresponds to 100 M iterations/s on each CPU test and 10 GB/s for memory copy.").to_string();
    if let Some(rates) = d.last_suite {
        for (i, rate) in rates.iter().enumerate() {
            tip.push_str(&format!(
                "\n{}   {:.2} {}",
                f.tr(NAMES[i]),
                rate,
                unit(f, i)
            ));
        }
    }
    let button = Button::new(f.tr("Run score"), f.ui.clone())
        .with_name("bench-all")
        .with_tooltip(f.tr("Run integer, memory copy and floating point for a TaskManager Score"))
        .secondary()
        .with_h_anchor(HAnchor::STRETCH)
        .with_v_anchor(VAnchor::STRETCH)
        .with_enabled_fn(move || idle)
        .on_click(move || {
            let mut run = all.run.borrow_mut();
            if !run.running {
                all.slide.borrow_mut().changed();
                all.prior.take();
                run.mode = 0;
                run.start(&start);
                run.suite = Some([0.; 3]);
                all.changed();
            }
        });
    let score_card = card(
        column()
            .with_gap(4.)
            .add(Box::new(
                label(f, "TaskManager Score", 15.)
                    .with_strong(true)
                    .with_tooltip(&tip),
            ))
            .add_flex(
                Box::new(
                    readout(f, state.settings(), score, 28.)
                        .with_name("bench-score")
                        .with_tooltip(tip)
                        .with_color(ink(Channel::Network)),
                ),
                1.,
            )
            .add(fixed(30., Box::new(button))),
    );
    Box::new(
        SizedBox::new()
            .with_width(190.)
            .with_v_anchor(VAnchor::STRETCH)
            .with_child(Box::new(
                column().add_flex(modes, 1.).add(fixed(123., score_card)),
            )),
    )
}
