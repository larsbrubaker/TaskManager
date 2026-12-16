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

impl Preview {
    pub(in crate::ui::pages::settings) fn chart(&self, s: &AppState, f: &Fonts) -> View {
        let (key, state, f, version, preview) =
            (s.clone(), s.clone(), f.clone(), self.clone(), self.clone());
        let cursor = crate::ui::instruments::LinkedCursor::default();
        let graph = Rebuilder::new(
            revision_of(move || {
                (
                    key.settings_version(),
                    key.telemetry().map(|d| d.generation()),
                    version.0.borrow().revision,
                )
            }),
            move || {
                let Some(data) = state.telemetry() else {
                    return Box::new(label(&f, f.tr("Waiting for CPU readings…"), 14.));
                };
                let prefs = state.settings();
                let plot = preview.0.borrow().shown;
                let needs_device =
                    matches!(plot, Plot::Disk | Plot::Network | Plot::Gpu | Plot::Npu);
                let all = if needs_device {
                    data.latest()
                        .map(|s| devices::devices(&data, s, prefs))
                        .unwrap_or_default()
                } else {
                    Vec::new()
                };
                let (network, disk) = summary::transfer_devices(&data, &all);
                let mix = preview.0.borrow();
                let chosen = mix.shown_id.as_deref().and_then(|id| {
                    all.iter().find(|d| match (&d.id, plot) {
                        (SeriesId::GpuUtil(key), Plot::Gpu)
                        | (SeriesId::NetRx(key), Plot::Network)
                        | (SeriesId::DiskRead(key), Plot::Disk) => id
                            .split_once(':')
                            .is_some_and(|(_, adapter)| adapter == key),
                        (SeriesId::NpuActive(key), Plot::Npu) => id == key,
                        _ => false,
                    })
                });
                let device = chosen.or(match plot {
                    Plot::Cpu | Plot::Memory | Plot::Energy | Plot::Thermals => None,
                    Plot::Npu => all.iter().find(|d| {
                        matches!(d.id, SeriesId::NpuActive(_)) && d.inventory_cores.is_none()
                    }),
                    Plot::Gpu => all.iter().find(|d| matches!(d.id, SeriesId::GpuUtil(_))),
                    Plot::Disk => disk,
                    Plot::Network => network,
                });
                if needs_device && device.is_none() {
                    return Box::new(label(&f, f.tr("Waiting for data…"), 14.));
                }
                panel(&data, &f, prefs, device, preview.clone(), &cursor)
            },
        )
        .with_h_anchor(HAnchor::STRETCH)
        .with_v_anchor(VAnchor::STRETCH);
        fixed(navigation::PREVIEW, Box::new(graph))
    }
}
