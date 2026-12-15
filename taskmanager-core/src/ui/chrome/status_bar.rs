//! The status bar along the bottom of the content area (PLAN §2), under a separator line
//! and level with the sidebar footer. Its left side is a status dot and a line of text from
//! `AppState::status` showing provider health, live process count, primary IP and generation.
//! The right side controls the Flight Recorder.
//!
//! Built with theme colours; `ui/mod.rs` rebuilds it on `AppState::status_version` (and
//! with the whole row on a look change).

use crate::ui::SecondaryButton as _;
use agg_gui::{DrawCtx, Event, EventResult, Rect, Size};

use agg_gui::theme::Visuals;
use agg_gui::{
    current_visuals, Color, Container, FlexRow, HAnchor, Insets, Label, SizedBox, VAnchor, Widget,
};

use super::{BAR_HEIGHT, LINE, STATUS_TEXT_ID};
use crate::fonts::{fa, Fonts, STATUS_FONT_SIZE};
use crate::state::{AppState, StatusLevel};

/// Gap between the content area's left edge and the dot.
const LEFT_PADDING: f64 = 8.0;
/// Gap between the dot and the text.
const TEXT_GAP: f64 = 2.0;

/// The dot's colour for a status level.
pub fn dot_color(level: StatusLevel, v: &Visuals) -> Color {
    match level {
        StatusLevel::Neutral => v.text_dim,
        StatusLevel::Healthy => v.success_color(),
        StatusLevel::Degraded => v.warning_color(),
    }
}

fn centered(
    state: &AppState,
    fonts: &Fonts,
    version: fn(&AppState) -> u64,
    build: fn(&AppState, &Fonts) -> Box<dyn Widget>,
) -> Box<dyn Widget> {
    let (key, state, fonts) = (state.clone(), state.clone(), fonts.clone());
    Box::new(
        agg_gui::Rebuilder::new(move || version(&key), move || build(&state, &fonts))
            .with_h_anchor(HAnchor::STRETCH)
            .with_v_anchor(VAnchor::CENTER),
    )
}

/// Build the status bar for the current status and look.
pub fn build(state: &AppState, fonts: &Fonts) -> Box<dyn Widget> {
    let v = current_visuals();
    let mut status = state.status();
    if state.replaying() {
        status.level = StatusLevel::Neutral;
    }
    let dot = super::sample_dot::SampleDot::new(state, fonts, status.level);
    let rec = state.diagnostics().recording;
    let text = if state.replaying() {
        centered(state, fonts, AppState::status_version, |s, f| {
            let d = s.diagnostics();
            let text = if f.language == crate::language::Language::Spanish {
                format!(
                    "Reproducción   ·   Muestra {} de {}",
                    d.cursor.unwrap_or(0) + 1,
                    d.tape.len()
                )
            } else {
                format!(
                    "Replay   ·   Sample {} of {}",
                    d.cursor.unwrap_or(0) + 1,
                    d.tape.len()
                )
            };
            Box::new(
                Label::new(
                    format!("{} / {}", d.cursor.unwrap_or(0) + 1, d.tape.len()),
                    f.ui.clone(),
                )
                .with_tooltip(text)
                .with_font_size(STATUS_FONT_SIZE)
                .with_v_anchor(VAnchor::CENTER)
                .with_name(STATUS_TEXT_ID),
            )
        })
    } else {
        let choices = state.status_choices(&status, rec);
        let label = Label::new(&choices[0], fonts.ui.clone())
            .with_tooltip(status.text)
            .with_ellipsis_if_clipped(true)
            .with_font_size(STATUS_FONT_SIZE)
            .with_color(crate::theme::caption_color(&v))
            .with_v_anchor(VAnchor::CENTER)
            .with_name(STATUS_TEXT_ID);
        Box::new(LiveText {
            bounds: Rect::default(),
            children: vec![Box::new(label)],
            choices: choices.into_iter().map(|s| (s, None)).collect(),
        })
    };
    let mut row = FlexRow::new()
        .with_gap(6.0)
        .with_inner_padding(Insets::from_sides(LEFT_PADDING, 10.0, 0.0, 0.0))
        .with_h_anchor(HAnchor::STRETCH)
        .with_v_anchor(VAnchor::STRETCH)
        .add(Box::new(dot))
        .add_flex(text, 1.0);
    let button = |name: &str, id: &str, action: fn(&AppState)| {
        let s = state.clone();
        Box::new(
            agg_gui::Button::new(fonts.tr(name), fonts.ui.clone())
                .secondary()
                .with_v_anchor(VAnchor::CENTER)
                .with_name(id)
                .on_click(move || action(&s)),
        )
    };
    if state.replaying() && state.diagnostics().tape.len() > 1 {
        let scrub = state.clone();
        let cell = state.cursor_cell();
        row = row.add_flex(
            Box::new(
                agg_gui::Slider::new(
                    cell.get(),
                    1.,
                    state.diagnostics().tape.len() as f64,
                    fonts.ui.clone(),
                )
                .with_step(1.)
                .with_v_anchor(VAnchor::CENTER)
                .with_value_cell(cell)
                .with_trailing_fill(true)
                .with_show_value(false)
                .on_change(move |v| scrub.seek(v))
                .with_name("status-scrub"),
            ),
            1.3,
        );
    }
    if rec {
        row = row.add(Box::new(
            Label::new(fa::CIRCLE.to_string(), fonts.icons.clone())
                .with_color(v.error_color())
                .with_font_size(10.)
                .with_v_anchor(VAnchor::CENTER),
        ));
    }
    if rec || state.replaying() {
        row = row.add(Box::new(
            SizedBox::new()
                .with_width(106.)
                .with_height(20.)
                .with_v_anchor(VAnchor::CENTER)
                .with_child(centered(state, fonts, AppState::status_version, |s, f| {
                    let stamp = crate::format::trace_stamp(s.trace_time());
                    let v = current_visuals();
                    Box::new(
                        Label::new(stamp, f.ui.clone())
                            .with_font_size(14.)
                            .with_color(if s.replaying() {
                                v.accent
                            } else {
                                v.warning_color()
                            })
                            .with_v_anchor(VAnchor::CENTER)
                            .with_name("status-time"),
                    )
                })),
        ));
    }
    if state.replaying() {
        if state.diagnostics().tape.len() > 1 {
            row = row.add(Box::new(
                SizedBox::new()
                    .with_width(66.)
                    .with_height(24.)
                    .with_v_anchor(VAnchor::CENTER)
                    .with_child(centered(
                        state,
                        fonts,
                        |s| u64::from(s.diagnostics().playing),
                        |s, f| {
                            let play = s.clone();
                            Box::new(
                                agg_gui::Button::new(
                                    if s.diagnostics().playing {
                                        f.tr("Pause")
                                    } else {
                                        f.tr("Play")
                                    },
                                    f.ui.clone(),
                                )
                                .secondary()
                                .with_v_anchor(VAnchor::CENTER)
                                .with_name("status-play")
                                .on_click(move || play.toggle_play()),
                            )
                        },
                    )),
            ));
        }
        row = row.add(button("Go live", "status-live", |s| {
            s.edit_diagnostics(|d| {
                d.playing = false;
                d.cursor = None;
            })
        }));
    } else if rec {
        row = row.add(button("Stop", "status-stop", AppState::toggle_recording));
    } else if state.telemetry().is_some_and(|t| t.latest().is_some()) {
        if state.diagnostics().tape.is_empty() {
            let s = state.clone();
            row = row.add(Box::new(
                button("Record", "status-record", AppState::toggle_recording)
                    .with_enabled_fn(move || s.can_toggle_recording()),
            ));
        }
        row = row.add(button("Recorder", "status-recorder", |s| {
            s.set_page(crate::Page::Recorder)
        }));
    }
    Box::new(
        SizedBox::new()
            .with_height(BAR_HEIGHT + LINE)
            .with_h_anchor(HAnchor::STRETCH)
            .with_child(Box::new(
                Container::new()
                    .with_background(v.window_fill)
                    .with_border_sides(v.separator, Insets::from_sides(0.0, 0.0, LINE, 0.0))
                    .with_h_anchor(HAnchor::STRETCH)
                    .with_v_anchor(VAnchor::STRETCH)
                    // The container stacks its child at its natural height: give the row
                    // the bar's full height so the dot and text centre in it.
                    .add(Box::new(
                        SizedBox::new()
                            .with_height(BAR_HEIGHT)
                            .with_h_anchor(HAnchor::STRETCH)
                            .with_child(Box::new(row)),
                    )),
            )),
    )
}

/// Measure alternatives once per sample with the actual label font. The sidebar
/// can change the flex slot every frame without replacing the label or controls.
struct LiveText {
    bounds: Rect,
    children: Vec<Box<dyn Widget>>,
    choices: Vec<(String, Option<f64>)>,
}

impl Widget for LiveText {
    fn type_name(&self) -> &'static str {
        "LiveText"
    }
    fn bounds(&self) -> Rect {
        self.bounds
    }
    fn set_bounds(&mut self, bounds: Rect) {
        self.bounds = bounds;
    }
    fn children(&self) -> &[Box<dyn Widget>] {
        &self.children
    }
    fn children_mut(&mut self) -> &mut Vec<Box<dyn Widget>> {
        &mut self.children
    }
    fn v_anchor(&self) -> VAnchor {
        VAnchor::CENTER
    }
    fn layout(&mut self, available: Size) -> Size {
        let width = (available.width.floor() - TEXT_GAP).max(0.);
        let child = &mut self.children[0];
        if let Some(label) = child.as_any_mut().and_then(|a| a.downcast_mut::<Label>()) {
            let last = self.choices.len() - 1;
            for (index, (text, measured)) in self.choices.iter_mut().enumerate() {
                let need = measured.get_or_insert_with(|| {
                    if label.text_str() != text {
                        label.set_text(text.as_str());
                    }
                    label
                        .layout(Size::new(f64::INFINITY, available.height))
                        .width
                        .ceil()
                });
                if *need <= width || index == last {
                    if label.text_str() != text {
                        label.set_text(text.as_str());
                    }
                    break;
                }
            }
        }
        let size = child.layout(Size::new(width, available.height));
        child.set_bounds(Rect::new(TEXT_GAP, 0., width, size.height.round()));
        Size::new(available.width, size.height)
    }
    fn paint(&mut self, _: &mut dyn DrawCtx) {}
    fn on_event(&mut self, _: &Event) -> EventResult {
        EventResult::Ignored
    }
}
