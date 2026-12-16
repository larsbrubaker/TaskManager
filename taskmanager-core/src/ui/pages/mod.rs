//! Content hosted below the shared page title.

mod artwork;
mod devices;
pub mod hardware;
mod navigation;
pub mod performance;
mod power;
mod pressure;
pub mod processes;
mod ranking;
pub mod summary;
mod visibility;
use visibility::when_visible;

use crate::{
    format::format_percent,
    theme::{Channel, ChannelPalette},
    AppState, Fonts, Reading, SeriesId,
};
use agg_gui::{
    current_visuals, Clickable, Color, Container, FlexColumn, FlexRow, HAnchor, Label, VAnchor,
    Widget,
};
type View = Box<dyn Widget>;

/// Rebuilder accepts a single counter. Compare the whole key before advancing
/// it, since a replay generation can decrease as a selection revision increases.
fn revision_of<T: Copy + Eq>(read: impl Fn() -> T) -> impl Fn() -> u64 {
    let last = std::cell::Cell::new(None);
    let revision = std::cell::Cell::new(0_u64);
    move || {
        let key = read();
        if last.replace(Some(key)) != Some(key) {
            revision.set(revision.get().wrapping_add(1));
        }
        revision.get()
    }
}

fn label(fonts: &Fonts, text: impl Into<String>, size: f64) -> Label {
    Label::new(text, fonts.ui.clone())
        .with_has_backbuffer(!fonts.shared_text_cache)
        .with_font_size(size)
        .with_v_anchor(VAnchor::CENTER)
}

fn readout(
    fonts: &Fonts,
    style: crate::settings::Settings,
    text: impl Into<String>,
    size: f64,
) -> Label {
    Label::new(text, fonts.display(style))
        .with_has_backbuffer(!fonts.shared_text_cache)
        .with_ignore_system_font(true)
        .with_font_size(size)
        .with_v_anchor(VAnchor::CENTER)
}

fn row() -> FlexRow {
    FlexRow::new()
        .with_h_anchor(HAnchor::STRETCH)
        .with_gap(10.0)
}

fn column() -> FlexColumn {
    FlexColumn::new()
        .with_h_anchor(HAnchor::STRETCH)
        .with_v_anchor(VAnchor::STRETCH)
        .with_gap(10.0)
}

fn line_key(color: Color, dashed: bool) -> View {
    trace_key(color, usize::from(dashed))
}

/// Match the solid, dashed and dotted strokes used by TraceGraph.
fn trace_key(color: Color, index: usize) -> View {
    let segment = |width| {
        Box::new(
            agg_gui::SizedBox::fixed(width, 2.).with_child(Box::new(
                Container::new()
                    .with_background(color)
                    .with_corner_radius(1.),
            )),
        )
    };
    let mut key = FlexRow::new().with_v_anchor(VAnchor::CENTER).with_gap(4.);
    key = match index {
        0 => key.add(segment(16.)),
        1 => key.add(segment(6.)).add(segment(6.)),
        _ => key
            .with_gap(3.)
            .add(segment(2.))
            .add(segment(2.))
            .add(segment(2.)),
    };
    Box::new(
        agg_gui::SizedBox::fixed(16., 2.)
            .with_v_anchor(VAnchor::CENTER)
            .with_child(Box::new(key)),
    )
}

fn instrument_card(body: FlexColumn, accent: Color) -> View {
    instrument_card_on(body, accent, crate::theme::visuals(true).window_fill)
}

fn instrument_card_on(body: FlexColumn, accent: Color, background: Color) -> View {
    Box::new(
        instrument_frame(accent, background)
            .with_v_anchor(VAnchor::STRETCH)
            .add(Box::new(body)),
    )
}

fn instrument_frame(accent: Color, background: Color) -> Container {
    Container::new()
        .with_h_anchor(HAnchor::STRETCH)
        .with_corner_radius(10.)
        .with_padding(12.)
        .with_background(background.lerp(accent, 0.025))
        .with_border(accent.with_alpha(0.32), 1.)
}

/// Paint the animated focus layer behind the controls so fading never
/// changes their hit targets or the opacity of a live reading.
fn focus_card(
    body: FlexColumn,
    fill: Color,
    border: Color,
    opacity: impl Fn() -> f64 + 'static,
) -> View {
    let v = current_visuals();
    let layer = || {
        Container::new()
            .with_corner_radius(10.)
            .with_h_anchor(HAnchor::STRETCH)
            .with_v_anchor(VAnchor::STRETCH)
    };
    let normal = layer()
        .with_background(v.window_fill)
        .with_border(v.separator, 1.);
    let active = layer().with_background(fill).with_border(border, 1.);
    let focus = agg_gui::widgets::Opacity::from_fn(opacity, Box::new(active));
    let contents = Container::new()
        .with_padding(10.)
        .with_h_anchor(HAnchor::STRETCH)
        .with_v_anchor(VAnchor::STRETCH)
        .add(Box::new(body));
    Box::new(
        agg_gui::Stack::new()
            .with_h_anchor(HAnchor::STRETCH)
            .with_v_anchor(VAnchor::STRETCH)
            .add(Box::new(normal))
            .add(Box::new(focus))
            .add(Box::new(contents)),
    )
}

fn card(body: FlexColumn) -> View {
    padded_card(body, 10.)
}

fn padded_card(body: FlexColumn, padding: f64) -> View {
    let v = current_visuals();
    Box::new(
        Container::new()
            .with_background(v.window_fill)
            .with_border(v.separator, 1.0)
            .with_corner_radius(10.0)
            .with_padding(padding)
            .with_h_anchor(HAnchor::STRETCH)
            .with_v_anchor(VAnchor::STRETCH)
            .add(Box::new(body)),
    )
}

fn display<T>(reading: Reading<T>, format: impl FnOnce(T) -> String) -> String {
    match reading {
        Reading::Value(v) => format(v),
        Reading::Unavailable => "Unavailable".into(),
        Reading::Unsupported => "—".into(),
    }
}

fn percent(reading: Reading<f32>) -> String {
    display(reading, |v| format_percent(v.into()))
}

fn ink(channel: Channel) -> Color {
    let v = current_visuals();
    let color = ChannelPalette::for_look(v.is_dark()).color(channel);
    if v.is_dark() {
        color
    } else {
        color.lerp(v.text_color, 0.42)
    }
}

fn link(state: &AppState, id: SeriesId, content: View, name: &str) -> View {
    let state = state.clone();
    Box::new(
        Clickable::new(content)
            .with_h_anchor(HAnchor::STRETCH)
            .with_v_anchor(VAnchor::STRETCH)
            .with_corner_radius(9.)
            .with_focus_on_click(false)
            .on_click(move || state.show_performance(id.clone()))
            .with_name(name),
    )
}
pub mod benchmarks;
pub mod diagnostics;
pub mod inventory;
pub mod settings;

/// Shared by the Processor charts and the per-block recorder meters.
fn media_floors<'a>(
    data: &'a crate::TelemetryState,
    f: &Fonts,
) -> Vec<(String, String, &'a crate::History)> {
    data.machine()
        .sensors
        .iter()
        .filter(|s| s.kind == crate::telemetry::SensorKind::Residency)
        .filter_map(|s| {
            let key = crate::telemetry::media_floor_key(&s.id)?;
            let title = f.tr(crate::telemetry::media_floor_name(key)?);
            let history = data.history().get(&SeriesId::Sensor(s.id.clone()))?;
            Some((format!("media-{key}"), format!("{title} · {key}"), history))
        })
        .collect()
}

#[cfg(test)]
mod text_cache_tests {
    use super::*;

    #[test]
    fn shared_masks_survive_localization_and_display_font_selection() {
        let fonts = crate::install_theme_and_fonts(2.).unwrap();
        let state = AppState::new();
        assert!(label(&fonts, "Caption", 14.).buffered);
        assert!(readout(&fonts, state.settings(), "48%", 14.).buffered);
        let shared = fonts.with_shared_text_cache().localized(&state);
        assert!(!label(&shared, "Caption", 14.).buffered);
        let style = crate::settings::Settings {
            display_font: crate::settings::DisplayFont::CascadiaCode,
            ..state.settings()
        };
        assert!(!readout(&shared, style, "48%", 14.).buffered);
    }
}
