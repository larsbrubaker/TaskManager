//! Keep device names, controls and history captions readable when the
//! sidebar and device list leave little room for the active chart.
use super::*;
use crate::settings::Settings;
use agg_gui::{
    widgets::{FlowLeftRightWithWrapping, WeightedWrapRow},
    Insets, Size,
};

pub(super) fn flow() -> FlowLeftRightWithWrapping {
    let mut flow = FlowLeftRightWithWrapping::new();
    flow.row_margin = Insets::ZERO;
    flow.row_padding = Insets::ZERO;
    flow
}

pub(super) fn title(fonts: &Fonts, style: Settings, d: &Device) -> View {
    let name = device_name(fonts, d);
    let compact = matches!(d.id, Id::NetRx(_) | Id::DiskRead(_)) && transfer::compact();
    let title = label(fonts, name, if compact { 20. } else { 33. })
        .with_tooltip(name)
        .with_ellipsis_if_clipped(true)
        .with_name("performance-title");
    let network = matches!(d.id, Id::NetRx(_));
    let value = device_value(fonts, d, false);
    let reading = readout(
        fonts,
        style,
        &value,
        if compact {
            15.
        } else if network {
            18.
        } else {
            22.
        },
    )
    .with_color(ink(d.channel))
    .with_tooltip(value)
    .with_name("performance-value");
    if network || matches!(d.id, Id::DiskRead(_)) {
        // Use fixed breakpoints so the meter never jumps on a sample.
        let mut heading = if compact {
            WeightedWrapRow::new(if network { 198. } else { 100. }, 28., 3.)
        } else {
            WeightedWrapRow::new(if network { 256. } else { 158. }, 42., 6.)
        };
        heading.push(
            Box::new(title.with_h_anchor(HAnchor::STRETCH)),
            if network { 1. } else { 1.62 },
        );
        heading.push(
            Box::new(
                reading
                    .with_h_anchor(HAnchor::STRETCH)
                    .with_align(LabelAlign::Right)
                    .with_ellipsis_if_clipped(true),
            ),
            1.,
        );
        Box::new(heading)
    } else {
        Box::new(row().add_flex(Box::new(title), 1.).add(Box::new(reading)))
    }
}

pub(super) const WINDOW_WIDTH: f64 = 260.;

pub(super) fn window(f: &Fonts, d: &Device, style: Settings, id: &str) -> View {
    let text = format!("{} · {}", d.scale, style.history_label());
    let mut caption = label(f, &text, 11.5).with_name(id).with_dim(true);
    let width = if matches!(d.id, Id::GpuUtil(_)) {
        WINDOW_WIDTH
    } else {
        caption
            .layout(Size::new(1000., 32.))
            .width
            .min(WINDOW_WIDTH)
    };
    Box::new(
        caption
            .with_h_anchor(HAnchor::STRETCH)
            .with_min_size(Size::new(width, 0.))
            .with_align(LabelAlign::Right)
            .with_ellipsis_if_clipped(true)
            .with_tooltip(text),
    )
}
