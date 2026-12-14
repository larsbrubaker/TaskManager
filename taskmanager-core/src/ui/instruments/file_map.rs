//! Area-proportional disk maps. Both layouts keep the same widget per file,
//! so tooltips and selection travel with it when the view changes.
use super::transition::Transition;
use crate::{settings::Motion, Fonts};
use agg_gui::{
    Color, DrawCtx, Event, EventResult, HAnchor, MouseButton, Point, Rect, Size, VAnchor, Widget,
    WidgetBase,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

type View = Box<dyn Widget>;

// A single reusable highlight/shadow mask for a unit sphere under a soft
// upper-left light. Each backend can cache this texture across all 100 tiles.
const RES: u32 = 192;
fn lighting() -> &'static std::sync::Arc<Vec<u8>> {
    use std::sync::{Arc, OnceLock};
    static MASK: OnceLock<Arc<Vec<u8>>> = OnceLock::new();
    MASK.get_or_init(|| {
        let mut pixels = Vec::with_capacity((RES * RES * 4) as usize);
        for row in 0..RES {
            for col in 0..RES {
                let x = (2. * col as f32 + 1.) / RES as f32 - 1.;
                let y = (2. * row as f32 + 1.) / RES as f32 - 1.;
                let z = (1. - x * x - y * y).max(0.).sqrt();
                let light = 0.80 * z - 0.31 * x - 0.51 * y;
                let shine = (0.94 * z - 0.18 * x - 0.289 * y).max(0.).powi(18);
                let shade = (light - 0.64) * 0.52 + shine * 0.24;
                let c = if shade > 0. { 255 } else { 0 };
                let alpha = if z == 0. {
                    0
                } else {
                    (shade.abs().min(0.64) * 255.) as u8
                };
                pixels.extend_from_slice(&[c, c, c, alpha]);
            }
        }
        Arc::new(pixels)
    })
}
pub fn type_color(i: usize) -> Color {
    let [r, g, b] = [
        [244, 113, 104],
        [64, 201, 141],
        [84, 162, 255],
        [249, 195, 68],
        [178, 129, 248],
        [142, 158, 184],
        [91, 190, 203],
    ][i.min(6)];
    Color::rgb(r as f32 / 255., g as f32 / 255., b as f32 / 255.)
}
pub struct File {
    pub index: usize,
    pub bytes: u64,
    pub kind: usize,
    pub name: String,
    pub detail: String,
    pub selected: bool,
}
struct Tile {
    base: WidgetBase,
    bounds: Rect,
    children: Vec<View>,
    file: File,
    size_text: String,
    fonts: Fonts,
    motion: Motion,
    light: f64,
    hover: Option<Transition>,
    click: Rc<dyn Fn(usize)>,
    blend: Rc<Cell<f64>>,
}
pub struct FileMap {
    base: WidgetBase,
    bounds: Rect,
    children: Vec<View>,
    entries: Vec<(usize, u64)>,
    blend: Rc<Cell<f64>>,
    target: Rc<Cell<bool>>,
    motion: Motion,
    layout: MapLayout,
    group: usize,
}

// Geometry outlives the panel. In particular, changing a selection or
// receiving a progress event should not restart a view transition.
#[derive(Clone, Default)]
pub struct MapLayout(Rc<RefCell<Geometry>>);
impl MapLayout {
    // The drawer knows the final viewport height. Pack once for that
    // destination instead of finding a new circle layout on every frame.
    pub fn set_remaining_height(&self, delta: f64) {
        self.0.borrow_mut().remaining_height = delta;
    }
    pub fn reset(&self) {
        self.0.replace(Geometry::default());
    }
}

#[derive(Default)]
struct Geometry {
    entries: Vec<(usize, u64)>,
    size: Size,
    group: usize,
    tree: bool,
    blend: f64,
    initial_blend: f64,
    remaining_height: f64,
    drawer_start: Option<f64>,
    start: Vec<Rect>,
    current: Vec<Rect>,
    end: Vec<Rect>,
    transition: Option<Transition>,
}

impl Geometry {
    fn update(&mut self, map: &FileMap, size: Size) {
        let size = Size::new(size.width, (size.height + self.remaining_height).max(1.));
        let tree = map.target.get();
        let target = if tree { 1. } else { 0. };
        if self.size != size
            || self.entries != map.entries
            || self.tree != tree
            || self.group != map.group
        {
            let resizing = self.remaining_height != 0. && self.size.width == size.width;
            let animate = (self.size == size || resizing)
                && self.group == map.group
                && !self.entries.is_empty()
                && map.motion != Motion::Off;
            let weights: Vec<_> = map.entries.iter().map(|v| v.1 as f64).collect();
            if tree {
                self.end.clear();
                split(
                    &weights,
                    Rect::new(0., 0., size.width, size.height),
                    &mut self.end,
                );
            } else {
                self.end = pack(&weights, size);
            }
            self.drawer_start = None;
            if animate {
                // Stable report indices survive searches and reordering. Entries
                // returning to the map grow from their own destination centers.
                self.start = map
                    .entries
                    .iter()
                    .zip(&self.end)
                    .map(|(key, r)| {
                        self.entries.iter().position(|old| old == key).map_or_else(
                            || Rect::new(r.x + r.width * 0.5, r.y + r.height * 0.5, 0., 0.),
                            |i| self.current[i],
                        )
                    })
                    .collect();
                self.initial_blend = self.blend;
                // Interpolate against the drawer's actual pixel position.
                // Its layout owns the only clock, including on reversal.
                self.transition = if resizing {
                    self.drawer_start = Some(self.remaining_height);
                    None
                } else {
                    Some(Transition::new(0., 1., map.motion))
                };
            } else {
                self.transition = None;
            }
            self.size = size;
            self.entries.clone_from(&map.entries);
            self.tree = tree;
            self.group = map.group;
            self.current.clone_from(&self.end);
        }
        let progress = if map.motion == Motion::Off {
            1.
        } else if let Some(start) = self.drawer_start {
            (1. - self.remaining_height / start).clamp(0., 1.)
        } else {
            self.transition.as_mut().map_or(1., Transition::tick)
        };
        if progress < 1. {
            let mix = |a: f64, b: f64| a + (b - a) * progress;
            self.blend = mix(self.initial_blend, target);
            for ((r, a), b) in self.current.iter_mut().zip(&self.start).zip(&self.end) {
                *r = Rect::new(
                    mix(a.x, b.x),
                    mix(a.y, b.y),
                    mix(a.width, b.width),
                    mix(a.height, b.height),
                );
            }
            return;
        }
        self.drawer_start = None;
        self.transition = None;
        self.blend = target;
        self.current.clone_from(&self.end);
    }
}

fn base() -> WidgetBase {
    WidgetBase::new()
        .with_h_anchor(HAnchor::STRETCH)
        .with_v_anchor(VAnchor::STRETCH)
}

impl FileMap {
    pub fn new(
        files: Vec<File>,
        fonts: &Fonts,
        target: Rc<Cell<bool>>,
        motion: Motion,
        layout: MapLayout,
        group: usize,
        click: impl Fn(usize) + 'static,
    ) -> Self {
        let tree = target.get();
        let initial = if tree { 1. } else { 0. };
        let blend = Rc::new(Cell::new(initial));
        let click = Rc::new(click);
        let mut children = vec![];
        let mut entries = vec![];
        for file in files.into_iter().filter(|item| item.bytes > 0) {
            entries.push((file.index, file.bytes));
            let name = format!("file-tile-{}", file.index);
            let tooltip = file.detail.clone();
            let tile = Tile {
                base: base(),
                bounds: Rect::default(),
                children: vec![],
                size_text: crate::format::format_bytes(file.bytes),
                file,
                fonts: fonts.clone(),
                click: click.clone(),
                blend: blend.clone(),
                motion,
                light: 0.,
                hover: None,
            };
            children.push(Box::new(tile.with_name(name).with_tooltip(tooltip)) as View);
        }
        // Paint the larger labeled tiles last. Hit testing follows this same
        // order while small tiles pass behind larger ones during a transition.
        children.reverse();
        Self {
            base: base(),
            bounds: Rect::default(),
            children,
            entries,
            blend,
            target,
            motion,
            layout,
            group,
        }
    }
}

// Place a disk on the nearest clear ray. Each existing disk excludes an
// interval on the ray after inflating its radius by the next disk's radius.
fn pack(weights: &[f64], size: Size) -> Vec<Rect> {
    let aspect = (size.width / size.height.max(1.)).clamp(0.5, 3.);
    let rays: Vec<_> = (0..96)
        .map(|i| (std::f64::consts::TAU * i as f64 / 96.).sin_cos())
        .collect();
    let mut circles: Vec<(f64, f64, f64)> = vec![];
    let (mut left, mut bottom, mut right, mut top) = (0f64, 0f64, 0f64, 0f64);
    for &weight in weights {
        let radius = weight.sqrt();
        let mut best = (f64::INFINITY, 0., 0.);
        for &(dx, dy) in &rays {
            let mut dist = 0f64;
            for &(x, y, r) in &circles {
                let cross = x * dy - y * dx;
                let sum = (radius + r) * 1.006;
                if cross.abs() < sum {
                    dist = dist.max(x * dx + y * dy + (sum * sum - cross * cross).sqrt());
                }
            }
            let (x, y) = (dx * dist, dy * dist);
            let score = (x / aspect).hypot(y);
            if score < best.0 {
                best = (score, x, y);
            }
        }
        let (_, x, y) = best;
        left = left.min(x - radius);
        right = right.max(x + radius);
        bottom = bottom.min(y - radius);
        top = top.max(y + radius);
        circles.push((x, y, radius));
    }
    let scale = (size.width / (right - left)).min(size.height / (top - bottom));
    let cx = (size.width - (right + left) * scale) * 0.5;
    let cy = (size.height - (top + bottom) * scale) * 0.5;
    circles
        .into_iter()
        .map(|(x, y, r)| {
            Rect::new(
                cx + (x - r) * scale,
                cy + (y - r) * scale,
                2. * r * scale,
                2. * r * scale,
            )
        })
        .collect()
}

fn split(weights: &[f64], area: Rect, tiles: &mut Vec<Rect>) {
    if weights.len() == 1 {
        tiles.push(area);
        return;
    }
    let sum = weights.iter().sum::<f64>();
    let mut first = weights[0];
    let mut i = 1;
    while i + 1 < weights.len() && first + weights[i] * 0.5 < sum * 0.5 {
        first += weights[i];
        i += 1;
    }
    let (mut a, mut b) = (area, area);
    if area.width >= area.height {
        a.width = area.width * first / sum;
        b.x += a.width;
        b.width -= a.width;
    } else {
        a.height = area.height * first / sum;
        b.y += a.height;
        b.height -= a.height;
    }
    split(&weights[..i], a, tiles);
    split(&weights[i..], b, tiles);
}

macro_rules! widget_bounds {
    ($name:literal) => {
        fn type_name(&self) -> &'static str {
            $name
        }
        fn bounds(&self) -> Rect {
            self.bounds
        }
        fn set_bounds(&mut self, b: Rect) {
            self.bounds = b
        }
        fn children(&self) -> &[View] {
            &self.children
        }
        fn children_mut(&mut self) -> &mut Vec<View> {
            &mut self.children
        }
        fn widget_base(&self) -> Option<&WidgetBase> {
            Some(&self.base)
        }
        fn widget_base_mut(&mut self) -> Option<&mut WidgetBase> {
            Some(&mut self.base)
        }
        fn h_anchor(&self) -> HAnchor {
            self.base.h_anchor
        }
        fn v_anchor(&self) -> VAnchor {
            self.base.v_anchor
        }
    };
}
impl Widget for FileMap {
    widget_bounds!("FileMap");
    fn layout(&mut self, size: Size) -> Size {
        if self.children.is_empty() || size.width <= 0. || size.height <= 0. {
            return size;
        }
        let mut geometry = self.layout.0.borrow_mut();
        geometry.update(self, size);
        self.blend.set(geometry.blend);
        for (child, bounds) in self.children.iter_mut().rev().zip(&geometry.current) {
            child.set_bounds(*bounds);
        }
        size
    }
    fn needs_draw(&self) -> bool {
        let geometry = self.layout.0.borrow();
        self.target.get() != geometry.tree || self.children.iter().any(|child| child.needs_draw())
    }
    fn paint(&mut self, _: &mut dyn DrawCtx) {}
    fn next_draw_deadline(&self) -> Option<web_time::Instant> {
        crate::ui::instruments::transition::earliest_frame(
            self.layout
                .0
                .borrow()
                .transition
                .as_ref()
                .and_then(Transition::deadline),
            &self.children,
        )
    }
    fn on_event(&mut self, _: &Event) -> EventResult {
        EventResult::Ignored
    }
}
impl Tile {
    fn shape(&self) -> (f64, f64, f64) {
        let (x, y) = (self.bounds.width / 2., self.bounds.height / 2.);
        let r = x.min(y);
        (x, y, r + (r.min(5.) - r) * self.blend.get())
    }
}
impl Widget for Tile {
    widget_bounds!("FileTile");
    fn hit_test(&self, p: Point) -> bool {
        let (x, y, r) = self.shape();
        if x.min(y) < 0.6 {
            return false;
        }
        ((p.x - x).abs() - x + r)
            .max(0.)
            .hypot(((p.y - y).abs() - y + r).max(0.))
            <= r
    }
    fn layout(&mut self, size: Size) -> Size {
        size
    }
    fn on_event(&mut self, event: &Event) -> EventResult {
        match event {
            Event::MouseEnter | Event::MouseLeave => {
                // Reverse from the last painted intensity even if an input
                // arrives between scheduled frames.
                let target = if matches!(event, Event::MouseEnter) {
                    1.
                } else {
                    0.
                };
                self.hover = Some(Transition::navigation(self.light, target, self.motion));
                agg_gui::animation::request_draw();
            }
            Event::MouseDown {
                button: MouseButton::Left,
                ..
            } => {
                (self.click)(self.file.index);
                return EventResult::Consumed;
            }
            _ => {}
        }
        EventResult::Ignored
    }
    fn needs_draw(&self) -> bool {
        self.hover
            .as_ref()
            .is_some_and(|fade| fade.deadline().is_none_or(|at| at <= agg_gui::clock::now()))
    }
    fn next_draw_deadline(&self) -> Option<web_time::Instant> {
        self.hover.as_ref().and_then(Transition::deadline)
    }
    fn paint(&mut self, ctx: &mut dyn DrawCtx) {
        if let Some(fade) = &mut self.hover {
            self.light = fade.tick();
            if !fade.is_animating() {
                self.hover = None;
            }
        }
        let (x, y, r) = self.shape();
        if x.min(y) < 0.6 {
            return;
        }
        let white = Color::rgb(1., 1., 1.);
        let black = Color::rgb(0.025, 0.045, 0.085);
        let color = type_color(self.file.kind);
        let t = self.blend.get();
        ctx.set_fill_color(color);
        ctx.begin_path();
        ctx.rounded_rect(0.5, 0.5, x * 2. - 1., y * 2. - 1., (r - 0.5).max(0.));
        ctx.fill();
        if t < 1. && x.min(y) > 1. {
            ctx.save();
            ctx.set_global_alpha(1. - t);
            ctx.draw_image_rgba_arc(lighting(), RES, RES, 0.5, 0.5, 2. * x - 1., 2. * y - 1.);
            ctx.restore();
        }
        if self.light > 0. {
            ctx.set_fill_color(white.with_alpha((0.15 * self.light) as f32));
            ctx.begin_path();
            ctx.rounded_rect(0.5, 0.5, x * 2. - 1., y * 2. - 1., (r - 0.5).max(0.));
            ctx.fill();
        }
        if (self.light > 0. || self.file.selected) && x.min(y) > 2. {
            ctx.set_stroke_color(if self.file.selected {
                white
            } else {
                white.with_alpha(self.light as f32)
            });
            ctx.set_line_width(if self.file.selected { 2.5 } else { 1.4 });
            ctx.begin_path();
            ctx.rounded_rect(1.5, 1.5, x * 2. - 3., y * 2. - 3., (r - 1.5).max(0.));
            ctx.stroke();
        }
        if x >= 30. && y >= 12. {
            ctx.set_font(self.fonts.ui.clone());
            // Fit compact labels with a slightly smaller face. Never leave a
            // settled name half-transparent at a particular bubble diameter.
            ctx.set_font_size((2. * x / 8.).clamp(11.5, 13.));
            let Some(m) = ctx.measure_text(&self.file.name) else {
                return;
            };
            let slack = (2. * x - m.width - 10.).min(2. * y - 20.);
            if slack <= 0. {
                return;
            }
            // Ease the second line in as a tile gains space. The text stays
            // centered as it grows from one line to two.
            let detail = ((y - 19.) / 6.).clamp(0., 1.) * ((x - 37.) / 8.).clamp(0., 1.);
            ctx.set_fill_color(black);
            ctx.fill_text(
                &self.file.name,
                x - m.width * 0.5,
                m.centered_baseline_y(2. * y) + 9. * detail,
            );
            if detail > 0. {
                ctx.set_font_size(12.);
                if let Some(n) = ctx
                    .measure_text(&self.size_text)
                    .filter(|n| n.width < 2. * x - 12.)
                {
                    ctx.set_fill_color(black.with_alpha((0.86 * detail) as f32));
                    ctx.fill_text(
                        &self.size_text,
                        x - n.width * 0.5,
                        n.centered_baseline_y(2. * y) - 10.,
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn both_layouts_preserve_relative_areas_and_fit_without_overlap() {
        let weights: Vec<_> = (1..101).rev().map(|i| f64::from(i * i)).collect();
        for (w, h) in [(380., 310.), (520., 170.), (200., 310.)] {
            let balls = pack(&weights, Size::new(w, h));
            let mut tiles = vec![];
            split(&weights, Rect::new(0., 0., w, h), &mut tiles);
            for (i, b) in balls.iter().enumerate() {
                assert!(
                    b.x >= -1e-6
                        && b.y >= -1e-6
                        && b.x + b.width <= w + 1e-6
                        && b.y + b.height <= h + 1e-6
                );
                for a in &balls[..i] {
                    let d = (a.x - b.x + (a.width - b.width) * 0.5)
                        .hypot(a.y - b.y + (a.height - b.height) * 0.5);
                    assert!(d + 1e-6 >= (a.width + b.width) * 0.5);
                }
                let expected = weights[i] / weights[0];
                assert!(((b.width / balls[0].width).powi(2) - expected).abs() < 1e-6);
                assert!(
                    (tiles[i].width * tiles[i].height / (tiles[0].width * tiles[0].height)
                        - expected)
                        .abs()
                        < 1e-6
                );
            }
        }
    }
}
