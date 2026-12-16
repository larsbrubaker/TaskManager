//! Shared split-view layout and row transitions for snapshot inventories.
use super::*;
use crate::ui::instruments::transition::Transition;
use agg_gui::{clock, CellInfo, DrawCtx, SizedBox};

fn still_revealing(fade: &Transition) -> bool {
    fade.is_animating() && !fade.ended_by(clock::now())
}

/// One clock for changed row labels. The table remains fully interactive
/// and switch positions, confirmation controls and column headers stay opaque.
#[derive(Default)]
pub(super) struct FilterReveal {
    motion: RefCell<Option<Transition>>,
    changed: RefCell<Vec<bool>>,
    opacity: Cell<f32>,
}
impl FilterReveal {
    pub fn start(&self, old: &[usize], new: &[usize], mode: crate::settings::Motion) {
        if new.is_empty() || mode == crate::settings::Motion::Off {
            self.clear();
            return;
        }
        // Refiltering during a reveal must neither dim the same slot again
        // nor snap a still-brightening label to full opacity.
        let continuing = self.motion.borrow().as_ref().is_some_and(still_revealing);
        if !continuing {
            self.clear();
            if old == new {
                return;
            }
        }
        let mut changed = self.changed.borrow_mut();
        changed.resize(new.len(), false);
        for (pos, id) in new.iter().enumerate() {
            changed[pos] |= old.get(pos) != Some(id);
        }
        if !changed.contains(&true) {
            self.motion.take();
            changed.clear();
        } else if !continuing {
            self.opacity.set(0.5);
            self.motion
                .replace(Some(Transition::navigation(0.5, 1., mode)));
        }
    }
    pub fn clear(&self) {
        self.motion.borrow_mut().take();
        self.changed.borrow_mut().clear();
    }
    pub fn poll(&self, mode: crate::settings::Motion, frame: &motion::Frame) {
        let mut motion = self.motion.borrow_mut();
        if let Some(fade) = motion.as_mut() {
            if mode != crate::settings::Motion::Off {
                self.opacity.set(frame.tick(fade) as f32);
                if fade.is_animating() {
                    return;
                }
            }
            motion.take();
            self.changed.borrow_mut().clear();
        }
    }
    pub fn ink(&self, row: usize, color: Color) -> Color {
        if self.changed.borrow().get(row) == Some(&true) {
            color.with_alpha(color.a * self.opacity.get())
        } else {
            color
        }
    }
}

struct Reveal {
    key: String,
    fade: Rc<RefCell<Transition>>,
}

#[derive(Default)]
pub(super) struct Selection {
    last: RefCell<Option<Reveal>>,
    slide: RefCell<Option<Transition>>,
    position: Cell<Option<f64>>,
}
impl Selection {
    pub fn forget_details(&self) {
        self.last.borrow_mut().take();
    }

    pub fn select(&self, b: &Browser, d: &Listing, row: usize) {
        if d.selected.is_some() && d.visible.get(row).copied() == d.selected {
            return;
        }
        let start = self
            .slide
            .borrow()
            .as_ref()
            .map(Transition::last_value)
            .or_else(|| {
                d.visible
                    .iter()
                    .position(|i| Some(*i) == d.selected)
                    .map(|i| i as f64)
            });
        self.clear();
        if let Some(from) = start.filter(|x| (*x - row as f64).abs() <= 8.) {
            self.slide.replace(Some(Transition::navigation(
                from,
                row as f64,
                b.state.settings().motion,
            )));
        }
    }
    pub fn clear(&self) {
        self.position.set(None);
        self.slide.borrow_mut().take();
    }
    pub fn poll(&self, frame: &motion::Frame) {
        // Sample the moving row once per layout so every clipped cell paints
        // the same pill, even if a frame deadline falls halfway through paint.
        let mut motion = self.slide.borrow_mut();
        if let Some(slide) = motion.as_mut() {
            let pos = frame.tick(slide);
            self.position.set(slide.is_animating().then_some(pos));
            if !slide.is_animating() {
                motion.take();
            }
        }
    }
}
// Both lines follow a single selection clock. Keep confirmation text
// and its buttons fully opaque, even while a row is still moving.
pub(super) fn detail_lines(
    b: &Browser,
    key: String,
    confirm: bool,
) -> impl Fn(agg_gui::Label) -> View {
    let fade = reveal_clock(b, key);
    let state = b.state.clone();
    let schedule = b.schedule.clone();
    if confirm {
        fade.replace(Transition::navigation(1., 1., b.state.settings().motion));
    }
    move |label| {
        // Let the row give long names the full remaining width. Opacity
        // itself measures a bare label at its intrinsic width.
        let line = row().add_flex(Box::new(label), 1.);
        let clock = fade.clone();
        let schedule = schedule.clone();
        let state = state.clone();
        Box::new(
            agg_gui::widgets::Opacity::from_fn(
                move || {
                    let mut fade = clock.borrow_mut();
                    if fade.is_animating()
                        && state.settings().motion == crate::settings::Motion::Off
                    {
                        *fade = Transition::navigation(1., 1., crate::settings::Motion::Off);
                    }
                    schedule.paint.tick(&mut fade)
                },
                Box::new(line),
            )
            .with_h_anchor(HAnchor::STRETCH)
            .with_v_anchor(VAnchor::CENTER),
        )
    }
}

pub(super) fn reveal(b: &Browser, key: String, body: View) -> View {
    let fade = reveal_clock(b, key);
    let schedule = b.schedule.clone();
    Box::new(
        agg_gui::widgets::Opacity::from_fn(
            move || schedule.paint.tick(&mut fade.borrow_mut()),
            body,
        )
        .with_h_anchor(HAnchor::STRETCH),
    )
}

fn reveal_clock(b: &Browser, key: String) -> Rc<RefCell<Transition>> {
    let mut last = b.selection.last.borrow_mut();
    // Rebuilds retain the same clock. Rapid selections join it until its
    // deadline, even if the previous selection missed its final paint.
    if let Some(shown) = last.as_mut() {
        if shown.key == key || still_revealing(&shown.fade.borrow()) {
            shown.key = key;
            return shown.fade.clone();
        }
    }
    let from = if last.is_some() { 0.45 } else { 1. };
    let fade = Rc::new(RefCell::new(Transition::navigation(
        from,
        1.,
        b.state.settings().motion,
    )));
    *last = Some(Reveal {
        key,
        fade: fade.clone(),
    });
    fade
}
pub(super) fn highlight(
    b: &Browser,
    d: &Listing,
    i: usize,
    cell: &CellInfo<'_>,
    ctx: &mut dyn DrawCtx,
) -> bool {
    let r = cell.rect;
    let v = cell.visuals;
    // Table clips each cell. Extend the interior edges so only the two
    // ends of the moving highlight are rounded.
    let offset = match b.selection.position.get() {
        Some(position) => Some(position - cell.row as f64),
        None => (d.selected == Some(i)).then_some(0.),
    };
    let selected = offset.is_some_and(|delta| delta.abs() < 0.5);
    if let Some(delta) = offset.filter(|delta| delta.abs() < 1.) {
        let left = if cell.col == 0 { 1. } else { -10. };
        let last = match b.request.get() {
            Request::Applications => 2,
            Request::Startup => 3,
            _ => 4,
        };
        let right = if cell.col == last { 1. } else { -10. };
        ctx.begin_path();
        ctx.rounded_rect(
            r.x + left,
            r.y + 2. - delta * r.height,
            r.width - left - right,
            r.height - 4.,
            9.,
        );
        ctx.set_fill_color(
            if matches!(
                b.request.get(),
                Request::Applications | Request::Startup | Request::Services
            ) {
                v.accent.with_alpha(0.42)
            } else {
                v.accent
            },
        );
        ctx.fill();
    }
    selected
}
pub(super) fn header(
    req: Request,
    cell: &agg_gui::HeaderInfo<'_>,
    ctx: &mut dyn DrawCtx,
    lang: Language,
    active: bool,
    descending: bool,
    sources: bool,
) {
    ctx.set_font(cell.font.clone());
    let mut r = cell.rect;
    let right = req == Request::Drivers && cell.col == 3;
    let title = match req {
        Request::Drivers => drivers::HEADERS[cell.col],
        Request::Connections => connections::HEADERS[cell.col],
        Request::Services if cell.col == 4 => "PID",
        Request::Startup if sources => ["Source / state", "Name", "Account", "Command"][cell.col],
        _ => req.columns()[cell.col],
    };
    if active {
        let x = if right {
            r.x + 10.
        } else {
            r.x + r.width - 10.
        };
        let y = r.y + r.height / 2.;
        let dy = if descending { -2.5 } else { 2.5 };
        ctx.begin_path();
        ctx.move_to(x - 4., y - dy);
        ctx.line_to(x + 4., y - dy);
        ctx.line_to(x, y + dy);
        ctx.set_fill_color(cell.visuals.accent);
        ctx.fill();
        r.width -= 9.;
        if right {
            r.x += 9.;
        }
    }
    draw_text(
        ctx,
        r,
        lang.text(title),
        right,
        if req == Request::Drivers {
            if active {
                ChannelPalette::for_look(true).color(Channel::Network)
            } else {
                drivers::muted()
            }
        } else if active {
            cell.visuals.accent
        } else {
            cell.visuals.text_dim
        },
    );
}

/// Repeat the row symbol beside the selected identity. Both lines
/// keep their own tooltip when a long process name or bundle ID clips.
pub(super) fn identity(
    f: &Fonts,
    icon: char,
    color: Color,
    id: &str,
    title: Label,
    sub: Label,
) -> View {
    let glyph = label(f, icon.to_string(), 20.)
        .with_color(color)
        .with_name(id)
        .with_align(agg_gui::LabelAlign::Center)
        .with_h_anchor(HAnchor::STRETCH)
        .with_v_anchor(VAnchor::CENTER);
    let badge = Container::new()
        .with_corner_radius(8.)
        .with_background(color.with_alpha(0.12))
        .with_h_anchor(HAnchor::STRETCH)
        .with_v_anchor(VAnchor::STRETCH)
        .add(Box::new(
            row()
                .with_v_anchor(VAnchor::STRETCH)
                .add_flex(Box::new(glyph), 1.),
        ));
    let tile = SizedBox::new()
        .with_width(34.)
        .with_height(34.)
        .with_v_anchor(VAnchor::CENTER)
        .with_child(Box::new(badge));
    let lines = column()
        .with_gap(2.)
        .with_v_anchor(VAnchor::CENTER)
        .add(Box::new(title))
        .add(Box::new(sub));
    fixed(
        46.,
        Box::new(
            row()
                .with_gap(7.)
                .with_v_anchor(VAnchor::STRETCH)
                .add(Box::new(tile))
                .add_flex(Box::new(lines), 1.),
        ),
    )
}

pub(super) fn build(b: Rc<Browser>, f: &Fonts, toolbar: View, stats: View) -> View {
    let sockets = b.request.get() == Request::Connections;
    let filters: &[&str] = if sockets {
        &connections::FILTERS
    } else {
        &drivers::FILTERS
    };
    let prefix = if sockets { "connections" } else { "drivers" };
    let mut buttons = agg_gui::FlexRow::new().with_gap(3.);
    for (i, name) in filters.iter().enumerate() {
        let (click, available) = (b.clone(), b.clone());
        buttons = buttons.add(Box::new(
            Button::new(f.tr(name), f.ui.clone())
                .with_font_size(13.)
                .with_ghost()
                .with_compact()
                .with_enabled_fn(move || {
                    let d = available.data.borrow();
                    sockets
                        || d.filter == i
                        || match i {
                            3 => d.report.drivers.iter().any(|m| m.third_party.is_some()),
                            4 => d.report.drivers.iter().any(|m| m.extension),
                            _ => true,
                        }
                })
                .with_active_fn(|| false)
                .with_name(format!("{prefix}-filter-{i}"))
                .on_click(move || {
                    if click.category.get() != i {
                        click.filter_slide.borrow_mut().changed();
                        click.update(|d| d.filter = i);
                    }
                }),
        ));
    }
    let active = b.clone();
    let tabs = navigation::live_tabs(
        buttons,
        move || (active.category.get(), active.state.settings().motion),
        b.filter_slide.clone(),
        "inventory-filter-marker",
    );
    let (key, time, fonts) = (b.clone(), b.clone(), f.clone());
    let stamp = Rebuilder::new(
        move || key.version.get(),
        move || {
            let Some(s) = time.data.borrow().report.updated_utc else {
                return Box::new(agg_gui::Spacer::new());
            };
            let short = format!("{:02}:{:02}:{:02} UTC", s / 3600 % 24, s / 60 % 60, s % 60);
            let full = format!("{} {short}", fonts.tr("Updated"));
            let stamp = |text: &str| -> View {
                Box::new(
                    label(&fonts, text, 12.)
                        .with_color(crate::theme::caption_color(&current_visuals()))
                        .with_name(if sockets {
                            "connections-time"
                        } else {
                            "driver-time"
                        })
                        .with_h_anchor(HAnchor::STRETCH)
                        .with_align(agg_gui::LabelAlign::Right)
                        .with_ellipsis_if_clipped(true)
                        .with_tooltip(&full),
                )
            };
            ranking::caption_with_reserve(stamp(&full), stamp(&short), 1.)
        },
    )
    .with_h_anchor(HAnchor::STRETCH)
    .with_v_anchor(VAnchor::CENTER);
    let (key, info, fonts) = (b.clone(), b.clone(), f.clone());
    let details = Rebuilder::new(
        move || key.version.get(),
        move || {
            if sockets {
                connections::detail(&info, &fonts)
            } else {
                drivers::detail(&info, &fonts)
            }
        },
    )
    .with_h_anchor(HAnchor::STRETCH)
    .with_v_anchor(VAnchor::STRETCH);
    let split = row()
        .with_v_anchor(VAnchor::STRETCH)
        .add_flex(table(b, f), 1.)
        .add(Box::new(
            SizedBox::new()
                .with_width(if sockets { 226. } else { 240. })
                .with_v_anchor(VAnchor::STRETCH)
                .with_child(Box::new(details)),
        ));
    Box::new(
        column()
            .with_padding(14.)
            .add(fixed(36., toolbar))
            .add(fixed(
                if sockets { connections::HEIGHT } else { 76. },
                stats,
            ))
            .add(fixed(
                28.,
                Box::new(row().add(tabs).add_flex(Box::new(stamp), 1.)),
            ))
            .add_flex(Box::new(split), 1.),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Motion;
    use std::time::Duration;

    #[test]
    fn filter_reveal_tracks_only_visible_slots_until_the_original_deadline() {
        let _clock = clock::scoped_virtual(None);
        let reveal = FilterReveal::default();
        let frame = motion::Frame::default();
        let mode = Motion::Fps60;
        let alpha = |row| reveal.ink(row, Color::rgb(1., 1., 1.)).a;
        reveal.start(&[1, 2, 3], &[1, 3, 4], mode);
        clock::advance(Duration::from_millis(80));
        reveal.poll(mode, &frame);
        let mid = alpha(1);
        assert!(mid > 0.5 && mid < 1.);
        assert_eq!(alpha(0), 1.);
        reveal.start(&[1, 3, 4], &[2, 3], mode);
        assert_eq!([alpha(0), alpha(1), alpha(2)], [mid, mid, 1.]);
        reveal.start(&[2, 3], &[2, 3], mode);
        assert_eq!(alpha(0), mid);
        // A new input after an idle window starts a fresh reveal even
        // without a paint at the end of the prior transition.
        clock::advance(Duration::from_millis(130));
        reveal.start(&[2, 3], &[2, 4], mode);
        assert_eq!([alpha(0), alpha(1)], [1., 0.5]);
        reveal.poll(Motion::Off, &frame);
        assert_eq!(alpha(1), 1.);
    }
}
