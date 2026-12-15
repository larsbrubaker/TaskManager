//! Shared frame and history caption for all Settings graph previews.
use super::*;

pub(super) fn history(f: &Fonts, prefs: Settings, separate: bool) -> Label {
    let v = crate::theme::visuals(true);
    let range = prefs.history_label();
    label(f, &range, if separate { 11.5 } else { 13. })
        .with_color(v.text_dim.lerp(v.text_color, 0.36))
        .with_h_anchor(HAnchor::STRETCH)
        .with_align(agg_gui::LabelAlign::Right)
        .with_ellipsis_if_clipped(true)
        .with_tooltip(range)
        .with_name("settings-preview-range")
}

pub(super) fn faded(
    preview: Preview,
    content: View,
    accent: agg_gui::Color,
    separate: bool,
) -> View {
    // Fade the border with its graph so the accent never pops at the
    // handoff. Keep a dark surface underneath, even in the light theme.
    let base = Container::new()
        .with_h_anchor(HAnchor::STRETCH)
        .with_v_anchor(VAnchor::STRETCH)
        .with_corner_radius(10.)
        .with_background(crate::theme::visuals(true).window_fill);
    let card = Box::new(
        instrument_frame(accent, crate::theme::visuals(true).window_fill)
            .with_inner_padding(agg_gui::Insets::symmetric(
                12.,
                if separate { 5. } else { 12. },
            ))
            .with_v_anchor(VAnchor::STRETCH)
            .add(content),
    );
    let fade = agg_gui::widgets::Opacity::from_fn(move || preview.0.borrow().opacity(), card)
        .with_h_anchor(HAnchor::STRETCH)
        .with_v_anchor(VAnchor::STRETCH);
    Box::new(
        agg_gui::Stack::new()
            .with_h_anchor(HAnchor::STRETCH)
            .with_v_anchor(VAnchor::STRETCH)
            .add(Box::new(base))
            .add(Box::new(fade)),
    )
}
