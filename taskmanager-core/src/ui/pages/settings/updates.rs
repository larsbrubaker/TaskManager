//! The release request survives navigation. Rebuild only the status and
//! actions when it completes so scroll position and switch focus are retained.
use super::*;
use crate::ui::SecondaryButton as _;
use crate::{state::updates::Status, ui::instruments::Display};

pub(super) fn panel(s: &AppState, f: &Fonts, controls: &mut Controls) -> Section {
    let (key, view, fonts) = (s.clone(), s.clone(), f.clone());
    let status = Rebuilder::new(revision_of(move || key.update_line_key()), move || {
        line(&view, &fonts)
    })
    .with_h_anchor(HAnchor::STRETCH)
    .with_v_anchor(VAnchor::STRETCH);
    group(
        f,
        fa::DOWNLOAD,
        "Updates",
        vec![
            fixed(ROW, Box::new(status)),
            option(
                f,
                "Check at startup",
                "Ask GitHub for the latest stable release when TaskManager starts.",
                controls.switch(
                    "pref-auto-update",
                    |p| p.check_at_launch,
                    |p, on| p.check_at_launch = on,
                ),
            ),
        ],
    )
}
fn line(s: &AppState, f: &Fonts) -> View {
    let status = s.update_status();
    let v = current_visuals();
    let (detail, color) = match &status {
        Status::Idle => (
            "Check GitHub for a newer stable version.".to_string(),
            crate::theme::caption_color(&v),
        ),
        Status::Checking(_) => ("Checking GitHub…".into(), crate::theme::caption_color(&v)),
        Status::Current => ("You’re up to date.".into(), v.success_color()),
        Status::Available(tag) => (
            if f.language == crate::language::Language::Spanish {
                format!("{tag} disponible. Consulta GitHub.")
            } else {
                format!("{tag} is available. Review it on GitHub.")
            },
            v.accent,
        ),
        Status::Failed(e) => (e.clone(), v.warning_color()),
    };
    let detail = f.tr(&detail);
    let caption = FlexColumn::new()
        .with_gap(2.)
        .with_h_anchor(HAnchor::STRETCH)
        .with_v_anchor(VAnchor::CENTER)
        .add(Box::new(label(f, f.tr("Stable releases"), 14.)))
        .add(result_caption(
            s,
            label(f, detail, 12.)
                .with_tooltip(detail)
                .with_ellipsis_if_clipped(true)
                .with_h_anchor(HAnchor::STRETCH)
                .with_color(color)
                .with_name("updates-status"),
        ));
    let mut line = row()
        .with_padding(4.)
        .with_v_anchor(VAnchor::STRETCH)
        .add_flex(Box::new(caption), 1.);
    if let Status::Checking(start) = status {
        line = line.add(Box::new(
            SizedBox::new()
                .with_width(110.)
                .with_height(14.)
                .with_v_anchor(VAnchor::CENTER)
                .with_child(Box::new(Display::activity(start, s.settings().motion))),
        ));
    } else {
        let check = s.clone();
        line = line.add(Box::new(
            Button::new(
                if matches!(status, Status::Failed(_)) {
                    f.tr("Retry")
                } else {
                    f.tr("Check now")
                },
                f.ui.clone(),
            )
            .secondary()
            .with_name("check-updates")
            .with_v_anchor(VAnchor::CENTER)
            .on_click(move || check.check_updates()),
        ));
        if matches!(status, Status::Available(_)) {
            let open = s.clone();
            line = line.add(Box::new(
                Button::new(f.tr("View release"), f.ui.clone())
                    .with_v_anchor(VAnchor::CENTER)
                    .with_name("view-update")
                    .on_click(move || open.open_releases()),
            ));
        }
    }
    Box::new(line)
}

/// Anchor the reveal to receipt so returning to Settings never replays an old result.
fn result_caption(s: &AppState, text: Label) -> View {
    use crate::ui::instruments::transition::Transition;
    let Some(start) = s.update_result_at() else {
        return Box::new(text);
    };
    let fade = std::cell::RefCell::new(Transition::navigation_at(
        0.65,
        1.,
        s.settings().motion,
        start,
    ));
    let state = s.clone();
    Box::new(
        agg_gui::widgets::Opacity::from_fn(
            move || fade.borrow_mut().tick_with_motion(state.settings().motion),
            Box::new(row().add_flex(Box::new(text), 1.)),
        )
        .with_h_anchor(HAnchor::STRETCH)
        .with_v_anchor(VAnchor::CENTER),
    )
}
