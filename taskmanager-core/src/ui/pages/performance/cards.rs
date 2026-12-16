//! Device selection follows the marker through the stationary labels. Each
//! card has one live thumbnail, independent of the two contrasting text colors.
use super::*;
use agg_gui::{DrawCtx, Event, EventResult, Insets, Rect, Size, Stack};
use std::cell::RefCell;

pub(super) const STEP: f64 = 84.;
const GRAPH: f64 = 74.;

// Retain click targets while the thumbnails update. A change in device
// identity or order rebuilds the list and cancels a pending selection.
pub(super) fn list(state: &AppState, fonts: &Fonts, slide: Rc<RefCell<navigation::Slide>>) -> View {
    let (key, state, fonts) = (state.clone(), state.clone(), fonts.clone());
    let all = Rc::new(RefCell::new(Vec::<Device>::new()));
    let refresh = all.clone();
    let sample = Cell::new(None);
    let revision = Cell::new(0_u64);
    Box::new(
        Rebuilder::new(
            revision_of(move || {
                let data = key.telemetry();
                let version = (
                    key.settings_version(),
                    key.device_version(),
                    data.as_ref().map(|d| d.generation()),
                );
                if sample.replace(Some(version)) != Some(version) {
                    let current = data
                        .and_then(|d| d.latest().map(|s| devices(&d, s, key.settings())))
                        .unwrap_or_default();
                    let old = refresh.replace(current);
                    if old
                        .iter()
                        .map(|d| &d.id)
                        .ne(refresh.borrow().iter().map(|d| &d.id))
                    {
                        revision.set(revision.get().wrapping_add(1));
                    }
                }
                (revision.get(), key.device_version(), key.settings_version())
            }),
            move || {
                let devices = all.borrow();
                if devices.is_empty() {
                    return Box::new(label(&fonts, fonts.tr("Waiting for data…"), 14.)) as View;
                }
                let active = devices
                    .iter()
                    .position(|d| d.id == state.device())
                    .unwrap_or_default();
                let rows = devices
                    .iter()
                    .enumerate()
                    .map(|(i, d)| {
                        let (key, render, fonts, all, slide) = (
                            state.clone(),
                            state.clone(),
                            fonts.clone(),
                            all.clone(),
                            slide.clone(),
                        );
                        let face = Rebuilder::new(
                            move || key.telemetry().map_or(0, |d| d.generation()),
                            move || {
                                let Some(data) = render.telemetry() else {
                                    return Box::new(agg_gui::Spacer::new()) as View;
                                };
                                device_row(
                                    &render,
                                    &data,
                                    &fonts,
                                    &all.borrow()[i],
                                    i,
                                    slide.clone(),
                                )
                            },
                        )
                        .with_h_anchor(HAnchor::STRETCH)
                        .with_v_anchor(VAnchor::STRETCH);
                        link(
                            &state,
                            d.id.clone(),
                            Box::new(face),
                            &format!("device-{}", d.key()),
                        )
                    })
                    .collect();
                navigation::list(
                    rows,
                    active,
                    navigation::RowStyle::Device(STEP),
                    slide.clone(),
                    state.settings().motion,
                    "device-marker",
                )
            },
        )
        .with_h_anchor(HAnchor::STRETCH),
    )
}

fn device_row(
    state: &AppState,
    data: &TelemetryState,
    fonts: &Fonts,
    d: &Device,
    index: usize,
    slide: Rc<RefCell<navigation::Slide>>,
) -> View {
    let v = current_visuals();
    use crate::fonts::fa;
    let glyph = match d.channel {
        Channel::Cpu | Channel::Kernel => fa::MICROCHIP,
        Channel::Memory => fa::CUBES,
        Channel::Disk => fa::HDD_O,
        Channel::Network if d.is_fan() => fa::COG,
        Channel::Network => fa::GLOBE,
        Channel::Gpu => fa::TELEVISION,
        Channel::Npu => fa::CUBE,
        Channel::Thermals => fa::THERMOMETER_HALF,
        Channel::Energy => fa::BOLT,
    };

    let graph = !d.traces.is_empty();
    let value = device_value(fonts, d, true);
    let face = |selected: bool| -> View {
        let white = Color::rgb(1., 1., 1.);
        let (primary, secondary, channel) = if selected {
            (white, white.with_alpha(0.91), white)
        } else {
            (
                v.text_color,
                crate::theme::caption_color(&v),
                ink(d.channel),
            )
        };
        let (title, subtitle) = if matches!(&d.id,Id::DiskRead(id) if id==&d.subtitle) {
            (d.subtitle.as_str(), d.name.as_str())
        } else {
            (device_name(fonts, d), device_subtitle(fonts, d))
        };
        let title = row()
            .with_gap(6.)
            .add(Box::new(
                label(fonts, glyph.to_string(), 14.).with_color(channel),
            ))
            .add_flex(line(fonts, title, 15., primary), 1.);
        let text = column()
            .with_gap(2.)
            .add(Box::new(title))
            .add(line(fonts, subtitle, 11., secondary))
            .add(line(fonts, &value, 13., channel));

        let right = if graph { 8. + GRAPH + 4. } else { 8. };
        let content = row()
            .with_inner_padding(Insets::from_sides(8., right, 8., 8.))
            .with_v_anchor(VAnchor::STRETCH)
            .add_flex(Box::new(text), 1.);
        let bg = if selected {
            v.accent.lerp(Color::rgb(0., 0., 0.), 0.18)
        } else {
            v.window_fill
        };
        let panel = Container::new()
            .with_background(bg)
            .with_border(if selected { v.accent } else { v.separator }, 1.)
            .with_corner_radius(8.)
            .with_h_anchor(HAnchor::STRETCH)
            .with_v_anchor(VAnchor::STRETCH)
            .add(Box::new(content));

        Box::new(Face {
            slide: slide.clone(),
            index,
            selected,
            bounds: Rect::default(),
            clip: Rect::default(),
            children: vec![Box::new(panel)],
        })
    };
    let mut card = Stack::new()
        .with_h_anchor(HAnchor::STRETCH)
        .with_v_anchor(VAnchor::STRETCH)
        .add(face(false))
        .add(face(true));
    if graph {
        let graph = SizedBox::new()
            .with_width(GRAPH)
            .with_h_anchor(HAnchor::RIGHT)
            .with_margin(Insets::from_sides(0., 9., 0., 0.))
            .with_height(47.)
            .with_v_anchor(VAnchor::CENTER)
            .with_child(Box::new(
                Container::new()
                    .with_h_anchor(HAnchor::STRETCH)
                    .with_v_anchor(VAnchor::STRETCH)
                    .with_background(v.window_fill)
                    .with_corner_radius(5.)
                    .add(Box::new(d.graph(data, state.settings()))),
            ));

        card = card.add_aligned(Box::new(graph));
    }
    Box::new(card)
}

// Clip text and its background together. Blending the colors independently
// would wash out dark lettering halfway through a light-theme transition.
struct Face {
    slide: Rc<RefCell<navigation::Slide>>,
    index: usize,
    selected: bool,
    bounds: Rect,
    clip: Rect,
    children: Vec<View>,
}

impl Widget for Face {
    fn type_name(&self) -> &'static str {
        "DeviceFace"
    }
    fn bounds(&self) -> Rect {
        self.bounds
    }
    fn set_bounds(&mut self, r: Rect) {
        self.bounds = r;
    }
    fn children(&self) -> &[View] {
        &self.children
    }
    fn children_mut(&mut self) -> &mut Vec<View> {
        &mut self.children
    }
    fn layout(&mut self, size: Size) -> Size {
        // Y increases upward. A positive offset puts the highlight at the
        // top of this row. Both faces use the same rounded boundary.
        let offset = (self.index as f64 - self.slide.borrow().position) * STEP;
        let distance = offset.abs().round().min(size.height);
        let height = if self.selected {
            size.height - distance
        } else {
            distance
        };
        let y = if (offset > 0.) == self.selected {
            size.height - height
        } else {
            0.
        };
        self.clip = Rect::new(0., y, size.width, height);
        if height > 0. {
            self.children[0].layout(size);
            self.children[0].set_bounds(Rect::new(0., 0., size.width, size.height));
        }
        size
    }
    fn clip_children_rect(&self) -> Option<(f64, f64, f64, f64)> {
        let r = self.clip;
        Some((r.x, r.y, r.width, r.height))
    }
    // The parent owns the selection clock. These static labels and their
    // backgrounds need no rasterization below the scrolling viewport.
    fn skip_paint_when_clipped_out(&self) -> bool {
        true
    }
    fn suppresses_paint(&self) -> bool {
        self.clip.height <= 0.
    }
    fn paint(&mut self, _: &mut dyn DrawCtx) {}
    fn on_event(&mut self, _: &Event) -> EventResult {
        EventResult::Ignored
    }
}
