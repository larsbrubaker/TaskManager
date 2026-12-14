//! Update preview pixels in place so the combo and tooltip stay mounted
//! during interpolation. The native icon always receives the measured value.
use super::*;
use crate::ui::instruments::{
    indicator::{layout, render, Layout, Readings},
    transition::Transition,
};

#[derive(Default)]
struct Frames {
    mode: MeterIcon,
    tracks: Layout,
    resize: Option<(Layout, Transition)>,
    target: Readings,
    shown: [Option<f32>; 3],
    movement: [Option<Transition>; 3],
}

impl Frames {
    fn advance(&mut self, next: Readings, mode: MeterIcon, motion: Motion) -> Option<Vec<u8>> {
        let previous = self.shown;
        let changed = mode != self.mode;
        let before = self.tracks;
        let destination = layout(mode);
        if motion == Motion::Off || mode == MeterIcon::Off {
            self.resize = None;
        } else if changed && self.mode != MeterIcon::Off {
            self.resize = Some((before, Transition::drawer(0., 1., motion)));
        }
        self.tracks = destination;
        if let Some((from, slide)) = &mut self.resize {
            let t = slide.tick();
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
                self.movement[i] = previous[i]
                    .zip(to)
                    .map(|(a, b)| Transition::new(a.into(), b.into(), motion));
            }
            self.shown[i] = match &mut self.movement[i] {
                Some(t) => Some(t.tick() as f32),
                None => to,
            };
        }
        self.target = next;
        self.mode = mode;
        (mode != MeterIcon::Off && (before != self.tracks || previous != self.shown))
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
        get: fn(Settings) -> MeterIcon,
        set: fn(&mut Settings, MeterIcon),
    ) -> View {
        use std::{cell::RefCell, rc::Rc};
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
        let frames = RefCell::new(Frames::default());
        let source = Rc::new(RefCell::new(None));
        let image = source.clone();
        let preview = Rebuilder::new(
            move || {
                let prefs = key.settings();
                let mode = get(prefs);
                let r = key.desktop_readings().selected(mode);
                if let Some(pixels) = frames.borrow_mut().advance(r, mode, prefs.motion) {
                    *image.borrow_mut() = Some((pixels, 56, 56));
                }
                let encode = |n: Option<u8>| n.map_or(0, |v| u64::from(v) + 1);
                (key.settings_version() << 24)
                    | (encode(r.gpu) << 16)
                    | (encode(r.cpu) << 8)
                    | encode(r.memory)
            },
            move || {
                let mode = get(view.settings());
                if mode == MeterIcon::Off {
                    return Box::new(SizedBox::new().with_width(28.).with_height(28.));
                }
                let readings = view.desktop_readings();

                Box::new(
                    agg_gui::widgets::ImageView::new(font.clone(), source.clone())
                        .with_min_height(28.)
                        .with_outline(false)
                        .with_fill_background(false)
                        .with_tooltip(readings.tooltip(mode, view.settings().language))
                        .with_name(format!("{id}-preview")),
                )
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
            let mut update = |n| frames.advance(reading(n), MeterIcon::Both, rate);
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
