//! Update preview pixels in place so the combo and tooltip stay mounted
//! during interpolation. The native icon always receives the measured value.
use super::*;
use crate::telemetry::state::SampleTime;
use crate::ui::instruments::{
    indicator::{layout, render, Layout, Readings},
    transition::Transition,
};
use std::{cell::RefCell, rc::Rc};

/// The panel owns the motion and the last raster. A translated or rethemed
/// widget may mount halfway through a transition, even while fading to Off.
#[derive(Clone, Default)]
pub(super) struct Preview {
    frames: Rc<RefCell<Frames>>,
    source: agg_gui::screenshot::SharedRgbaImage,
}

#[derive(Clone, Default)]
pub(super) struct Previews {
    pub(super) app: Preview,
    pub(super) tray: Preview,
}

#[derive(Default)]
struct Frames {
    visible: Option<bool>,
    opacity: f64,
    fade: Option<Transition>,
    mode: MeterIcon,
    tracks: Layout,
    resize: Option<(Layout, Transition)>,
    target: Readings,
    shown: [Option<f32>; 3],
    movement: [Option<Transition>; 3],
}

impl Frames {
    fn deadline(&self) -> Option<web_time::Instant> {
        self.movement
            .iter()
            .flatten()
            .chain(self.fade.as_ref())
            .chain(self.resize.as_ref().map(|(_, slide)| slide))
            .filter_map(Transition::deadline)
            .min()
    }

    fn advance(
        &mut self,
        next: Readings,
        mode: MeterIcon,
        motion: Motion,
        sampled_at: Option<SampleTime>,
    ) -> Option<Vec<u8>> {
        let visible = mode != MeterIcon::Off;
        let goal = f64::from(visible);
        match self.visible.replace(visible) {
            None => self.opacity = goal, // Saved preferences start fully settled.
            Some(_) if motion == Motion::Off => {
                self.fade = None;
                self.opacity = goal;
            }
            Some(old) if old != visible => {
                self.fade = Some(Transition::drawer_fraction(self.opacity, goal, motion));
            }
            _ => {}
        }
        if let Some(fade) = &mut self.fade {
            self.opacity = fade.tick_for_widget(motion);
            if !fade.is_animating() {
                self.fade = None;
            }
        }
        if !visible {
            // Fade the last actual pixels. A reversal starts from these same
            // widths and readings, even if samples arrived in the meantime.
            self.movement = Default::default();
            self.resize = None;
            self.mode = MeterIcon::Off;
            self.target = Readings::default();
            if self.opacity == 0. {
                self.tracks = layout(mode);
                self.shown = [None; 3];
            }
            return None;
        }
        let previous = self.shown;
        let changed = mode != self.mode;
        let before = self.tracks;
        let destination = layout(mode);
        if motion == Motion::Off {
            self.resize = None;
        } else if changed && before != destination && before.iter().any(|(_, w)| *w > 0.) {
            self.resize = Some((before, Transition::drawer(0., 1., motion)));
        }
        self.tracks = destination;
        if let Some((from, slide)) = &mut self.resize {
            let t = slide.tick_for_widget(motion);
            if slide.is_animating() {
                for ((x, w), &(left, width)) in self.tracks.iter_mut().zip(from.iter()) {
                    *x = left + (*x - left) * t;
                    *w = width + (*w - width) * t;
                }
            } else {
                self.resize = None;
            }
        }
        let old = self.target.levels();
        for (i, to) in next.levels().into_iter().enumerate() {
            // Hold the last visible reading as its track shrinks. An unavailable
            // reading on a selected channel still becomes a dash immediately.
            if destination[i].1 == 0. && self.tracks[i].1 > 0. {
                self.movement[i] = None;
                continue;
            }
            if motion == Motion::Off || to.is_none() || before[i].1 == 0. {
                self.movement[i] = None;
            } else if old[i] != to {
                // A restored track starts at the selection change. Live
                // updates share the summary bars' clock, even on a late paint.
                self.movement[i] = previous[i].zip(to).map(|(a, b)| {
                    match sampled_at.filter(|_| old[i].is_some()) {
                        Some(at) => Transition::at(a.into(), b.into(), motion, at),
                        None => Transition::new(a.into(), b.into(), motion),
                    }
                });
            }
            self.shown[i] = match &mut self.movement[i] {
                Some(t) => Some(t.tick_for_widget(motion) as f32),
                None => to,
            };
        }
        self.target = next;
        self.mode = mode;
        (before != self.tracks || previous != self.shown)
            .then(|| render(self.tracks, 56, self.shown))
    }
}

/// The larger meters use the live clock even while a recording is paused.
/// Rebuild only this row, so an open icon menu never loses keyboard focus.
pub(super) fn summary(s: &AppState, f: &Fonts) -> View {
    use crate::ui::instruments::Display;
    let (key, state, fonts) = (s.clone(), s.clone(), f.clone());
    let strip = Rebuilder::new(
        move || {
            key.live_telemetry()
                .map_or(0, |data| data.generation())
                .wrapping_add(key.settings_version())
        },
        move || {
            let prefs = state.settings();
            let levels = state.desktop_readings().levels();
            let data = state.live_telemetry();
            let at = data.as_ref().and_then(|d| d.sampled_at);
            let previous = data
                .as_ref()
                .and_then(|d| d.previous.as_deref())
                .map(Readings::from_sample)
                .unwrap_or_default()
                .levels();
            let mut strip = row()
                .with_gap(18.)
                .with_padding(4.)
                .with_v_anchor(VAnchor::STRETCH);
            for (i, (channel, name, id)) in [
                (Channel::Cpu, "CPU", "desktop-cpu"),
                (Channel::Gpu, "GPU", "desktop-gpu"),
                (Channel::Memory, "Memory", "desktop-memory"),
            ]
            .into_iter()
            .enumerate()
            {
                let color = ink(channel);
                let value = levels[i].map_or_else(|| "—".into(), |n| format!("{n:.0}%"));
                let caption = label(&fonts, fonts.tr(name), 13.)
                    .with_color(color)
                    .with_h_anchor(HAnchor::STRETCH)
                    .with_ellipsis_if_clipped(true)
                    .with_tooltip(fonts.tr(if channel == Channel::Gpu {
                        "Busiest GPU"
                    } else {
                        name
                    }));
                let title = row()
                    .with_gap(3.)
                    .add_flex(Box::new(caption), 1.)
                    .add(Box::new(
                        readout(&fonts, prefs, value, 13.)
                            .with_name(id)
                            .with_color(color),
                    ));
                let bar = Display::meter(channel, levels[i].into(), false)
                    .with_meter_color(
                        ChannelPalette::for_look(current_visuals().is_dark()).color(channel),
                    )
                    .with_sample_transition(previous[i].into(), prefs.motion, at);
                strip = strip.add_flex(
                    Box::new(
                        column()
                            .with_gap(3.)
                            .add(Box::new(title))
                            .add(Box::new(bar)),
                    ),
                    1.,
                );
            }
            Box::new(strip)
        },
    )
    .with_h_anchor(HAnchor::STRETCH)
    .with_v_anchor(VAnchor::STRETCH);
    fixed(ROW, Box::new(strip))
}

impl Controls {
    /// Keep the combo mounted while just the icon follows the live sampler.
    pub(super) fn meter_menu(
        &mut self,
        f: &Fonts,
        id: &'static str,
        preview: Preview,
        get: fn(Settings) -> MeterIcon,
        set: fn(&mut Settings, MeterIcon),
    ) -> View {
        let deadline = self.register_meter();
        let s = &self.state;
        let choices = [
            (MeterIcon::Off, "Off"),
            (MeterIcon::Cpu, "CPU"),
            (MeterIcon::Memory, "Memory"),
            (MeterIcon::Both, "CPU + memory"),
            (MeterIcon::Gpu, "GPU"),
            (MeterIcon::CpuGpu, "CPU + GPU"),
            (MeterIcon::GpuMemory, "GPU + memory"),
            (MeterIcon::All, "CPU + GPU + RAM"),
        ];
        let (key, view, font) = (s.clone(), s.clone(), f.ui.clone());
        let Preview { frames, source } = preview;
        let image = source.clone();
        let alpha = Rc::new(std::cell::Cell::new(0.));
        let opacity = alpha.clone();
        let preview = Rebuilder::new(
            move || {
                let prefs = key.settings();
                let mode = get(prefs);
                let r = key.desktop_readings().selected(mode);
                let sampled_at = key.live_telemetry().and_then(|data| data.sampled_at);
                let mut frames = frames.borrow_mut();
                if let Some(pixels) = frames.advance(r, mode, prefs.motion, sampled_at) {
                    *image.borrow_mut() = Some((pixels, 56, 56));
                }
                opacity.set(frames.opacity);
                deadline.set(frames.deadline());
                if mode == MeterIcon::Off && frames.opacity == 0. {
                    image.borrow_mut().take();
                }
                let encode = |n: Option<u8>| n.map_or(0, |v| u64::from(v) + 1);
                (key.settings_version() << 25)
                    | (u64::from(image.borrow().is_some()) << 24)
                    | (encode(r.gpu) << 16)
                    | (encode(r.cpu) << 8)
                    | encode(r.memory)
            },
            move || {
                let mode = get(view.settings());
                if source.borrow().is_none() {
                    return Box::new(SizedBox::new().with_width(28.).with_height(28.));
                }
                let mut icon = agg_gui::widgets::ImageView::new(font.clone(), source.clone())
                    .with_min_height(28.)
                    .with_outline(false)
                    .with_fill_background(false)
                    .with_name(format!("{id}-preview"));
                if mode != MeterIcon::Off {
                    icon = icon.with_tooltip(
                        view.desktop_readings()
                            .tooltip(mode, view.settings().language),
                    );
                }
                Box::new(agg_gui::widgets::Opacity::new(
                    alpha.clone(),
                    Box::new(icon),
                ))
            },
        )
        .with_h_anchor(HAnchor::STRETCH)
        .with_v_anchor(VAnchor::STRETCH);
        Box::new(
            SizedBox::new()
                .with_width(219.)
                .with_height(28.)
                .with_v_anchor(VAnchor::CENTER)
                .with_child(Box::new(
                    FlexRow::new()
                        .with_gap(9.)
                        .with_v_anchor(VAnchor::CENTER)
                        .add(Box::new(
                            SizedBox::new()
                                .with_width(28.)
                                .with_height(28.)
                                .with_child(Box::new(preview)),
                        ))
                        .add(self.menu(f, id, get, choices, set)),
                )),
        )
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use agg_gui::clock;
    use std::time::Duration;
    #[test]
    fn previews_obey_frame_deadlines_and_stop_rendering_when_idle() {
        let _time = clock::scoped_virtual(None);
        let reading = |n| Readings {
            cpu: Some(n),
            gpu: None,
            memory: Some(30),
        };
        for rate in [Motion::Fps30, Motion::Fps60, Motion::Fps120] {
            let mut frames = Frames::default();
            let mut update = |n| frames.advance(reading(n), MeterIcon::Both, rate, None);
            assert!(update(0).is_some());
            assert!(update(100).is_none());
            let half = Duration::from_secs_f64(0.5 / f64::from(rate.fps()));
            clock::advance(half);
            assert!(update(100).is_none());
            clock::advance(half);
            assert!(update(100).is_some());
            clock::advance(Duration::from_millis(400));
            assert_eq!(
                update(100).unwrap(),
                reading(100).pixels(MeterIcon::Both, 56)
            );
            assert!(update(100).is_none());
        }
    }
}
