//! Ease between actual samples. Schedule deadlines relative to the original
//! sample so a late frame never accumulates drift or queues catch-up frames.
use crate::settings::Motion;
use agg_gui::{animation, clock};
use std::time::Duration;
use web_time::Instant;

/// Keep child deadlines visible when a container animates its own geometry.
pub(in crate::ui) fn earliest_frame(
    own: Option<Instant>,
    children: &[Box<dyn agg_gui::Widget>],
) -> Option<Instant> {
    own.into_iter()
        .chain(
            children
                .iter()
                .filter_map(|child| child.next_draw_deadline()),
        )
        .min()
}

enum Curve {
    EaseOut,
    Smooth,
    Linear,
}

pub(in crate::ui) struct Transition {
    start: Instant,
    next: Option<Instant>,
    from: f64,
    to: f64,
    last: f64,
    fps: u32,
    cadence_start: f64,
    active: bool,
    duration: f64,
    curve: Curve,
}
impl Transition {
    pub fn new(from: f64, to: f64, mode: Motion) -> Self {
        Self::at(from, to, mode, clock::now().into())
    }
    pub fn at(from: f64, to: f64, mode: Motion, time: crate::telemetry::state::SampleTime) -> Self {
        let start = time.start;
        // Leave one frame for the settled reading before the next slide.
        // At sub-frame intervals the exact sample takes precedence.
        let duration = time.next.map_or(0.36, |next| {
            let window = next.saturating_duration_since(start).as_secs_f64();
            (window - 1. / f64::from(mode.fps().max(1))).clamp(0., 0.36)
        });
        let active = from != to && mode != Motion::Off && duration > 0.;
        Self {
            start,
            next: None,
            duration,
            curve: Curve::EaseOut,
            from,
            to,
            fps: mode.fps(),
            cadence_start: 0.,
            active,
            last: if active { from } else { to },
        }
    }
    /// Scroll one column per live interval. Recorded samples have their
    /// own playback deadlines and can be separated by arbitrarily long gaps.
    pub fn history(
        mode: Motion,
        time: crate::telemetry::state::SampleTime,
        interval: Duration,
    ) -> Self {
        let mut slide = Self::at(0., 1., mode, time);
        if time.next.is_none() {
            // The producer keeps its original cadence when a reading is
            // late. Spread that small delay across the incoming slide so
            // the next on-time sample doesn't skip its last few frames.
            // Treat a longer stall as a fresh start and cap speed at 1.2×.
            let late = time
                .delivery_gap
                .and_then(|gap| gap.checked_sub(interval))
                .filter(|delay| *delay <= interval / 6)
                .unwrap_or_default();
            slide.duration = (interval - late).as_secs_f64();
            slide.curve = Curve::Linear;
        }
        slide
    }
    /// Long viewport moves start gently and slow down at the destination.
    /// Short hops take less time without changing telemetry interpolation.
    pub fn scroll_progress(distance: f64, mode: Motion, start: Instant) -> Self {
        Self {
            start,
            duration: (0.21 + distance.abs() * 0.00011).min(0.38),
            curve: Curve::Smooth,
            ..Self::new(0., 1., mode)
        }
    }
    /// The destination card's missing highlight measures how much of the
    /// jump remains, even when two sections share the same scroll limit.
    pub fn section(distance: f64, remaining: f64, mode: Motion, start: Instant) -> Self {
        let mut slide = if distance.abs() > 0.5 {
            Self::scroll_progress(distance, mode, start)
        } else {
            Self::navigation(0., 1., mode)
        };
        // Keep at least three frames at 30 Hz and allow for a long scroll
        // when the user has dragged the viewport away from the highlight.
        let minimum = 0.1 + (distance.abs() * 0.00011).min(0.17);
        slide.start = start;
        slide.duration = (slide.duration * remaining.clamp(0., 1.).sqrt()).max(minimum);
        slide
    }

    /// A reversal travels only the remaining distance. Shorten the ease
    /// without making the final few pixels disappear in a single frame.
    pub fn sidebar(from: f64, to: f64, mode: Motion, start: Instant) -> Self {
        let fraction = (to - from).abs() / crate::ui::chrome::SIDEBAR_WIDTH;
        Self {
            start,
            duration: 0.24 * fraction.sqrt(),
            curve: Curve::Smooth,
            ..Self::new(from, to, mode)
        }
    }
    /// Keep controls legible at both ends of a drawer's travel.
    pub fn drawer(from: f64, to: f64, mode: Motion) -> Self {
        Self {
            curve: Curve::Smooth,
            ..Self::navigation(from, to, mode)
        }
    }
    /// A short reversal should stop promptly while still showing at least
    /// three frames at 30 Hz. Inputs are fractions of the available height.
    pub fn drawer_fraction(from: f64, to: f64, mode: Motion) -> Self {
        let mut slide = Self::drawer(from, to, mode);
        slide.duration = (slide.duration * (to - from).abs().sqrt()).max(0.1);
        slide
    }
    pub fn drawer_at(from: f64, to: f64, mode: Motion, start: Instant) -> Self {
        Self {
            start,
            ..Self::drawer(from, to, mode)
        }
    }
    pub fn share_reveal(start: Instant, mode: Motion) -> Self {
        Self::navigation_at(0., 1., mode, start)
    }
    pub fn page_reveal(mode: Motion, start: Instant) -> Self {
        Self::navigation_at(0.36, 0., mode, start)
    }
    pub fn navigation(from: f64, to: f64, mode: Motion) -> Self {
        Self::navigation_at(from, to, mode, clock::now())
    }
    pub fn navigation_at(from: f64, to: f64, mode: Motion, start: Instant) -> Self {
        Self {
            duration: 0.21,
            ..Self::at(from, to, mode, start.into())
        }
    }
    /// Travel through zero at constant speed. Each side can ease its own
    /// opacity independently and reversing retraces only the distance covered.
    pub fn fade_phase(from: f64, mode: Motion) -> Self {
        Self {
            duration: 0.105 * (1. - from),
            curve: Curve::Linear,
            ..Self::new(from, 1., mode)
        }
    }
    /// Retarget an interrupted control from its last frame. Sampling the
    /// clock during input would skip ahead through any missed frames.
    pub fn last_value(&self) -> f64 {
        self.last
    }
    /// Settle a mounted control immediately when reduced motion takes effect.
    pub fn finish(&mut self) -> f64 {
        self.active = false;
        self.last = self.to;
        self.next = None;
        self.to
    }
    /// A paused window may still hold an unticked transition when the
    /// next input arrives. Compare the event time, not the next paint.
    pub fn ended_by(&self, event: Instant) -> bool {
        event.saturating_duration_since(self.start).as_secs_f64() >= self.duration
    }
    pub fn is_animating(&self) -> bool {
        self.active
    }
    // A retained layer needs repainting when the next frame is due. Reporting
    // continuous demand between ticks would force the reactive shell to poll.
    pub fn deadline(&self) -> Option<Instant> {
        self.next
    }
    /// Start the new frame grid here, keeping the original easing curve and
    /// end time. Rounding to a slower grid from time zero would move backwards.
    fn set_motion(&mut self, mode: Motion) {
        if mode == Motion::Off {
            self.finish();
            return;
        }
        if self.active && self.fps != mode.fps() {
            self.cadence_start = clock::since(self.start).as_secs_f64();
            self.fps = mode.fps();
        }
    }
    pub fn tick_with_motion(&mut self, mode: Motion) -> f64 {
        self.set_motion(mode);
        self.tick()
    }
    /// Widgets that report their own deadline and draw demand can withdraw
    /// a frame by dropping the transition or changing its rate. Don't leave
    /// a duplicate wake in the global scheduler.
    pub fn tick_for_widget(&mut self, mode: Motion) -> f64 {
        self.set_motion(mode);
        self.advance(false)
    }
    pub fn tick(&mut self) -> f64 {
        self.advance(true)
    }
    fn advance(&mut self, schedule: bool) -> f64 {
        self.next = None;
        if !self.active {
            return self.to;
        }
        let elapsed = clock::since(self.start).as_secs_f64();
        let duration = self.duration;
        if elapsed >= duration {
            return self.finish();
        }
        let rate = f64::from(self.fps);
        let origin = self.cadence_start;
        let frame = ((elapsed - origin) * rate + 1e-6).floor();
        let next = (origin + (frame + 1.) / rate).min(duration);
        self.next = Some(self.start + Duration::from_secs_f64(next));
        if schedule {
            animation::request_draw_after(Duration::from_secs_f64((next - elapsed).max(0.)));
        }
        let t = ((origin + frame / rate) / duration).min(1.);
        self.last = match self.curve {
            Curve::Smooth => self.from + (self.to - self.from) * t * t * (3. - 2. * t),
            Curve::EaseOut => self.to + (self.from - self.to) * (1. - t).powi(3),
            Curve::Linear => self.from + (self.to - self.from) * t,
        };
        self.last
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn late_live_reading_leaves_at_most_two_frames_at_the_next_sample() {
        use crate::{AppState, Snapshot};
        let _clock = clock::scoped_virtual(None);
        for mode in [Motion::Fps30, Motion::Fps60, Motion::Fps120] {
            let state = AppState::new();
            state.start_native(Default::default());
            let deliver = |generation, delay| {
                let mut sample = Snapshot::new(clock::now());
                sample.generation = generation;
                clock::advance(Duration::from_millis(delay));
                state.ingest(sample.into());
                let at = state.telemetry().unwrap().sampled_at.unwrap();
                Transition::history(mode, at, Duration::from_secs(1))
            };
            deliver(1, 0);
            clock::advance(Duration::from_secs(1));
            let mut graph = deliver(2, 80);
            assert_eq!(graph.tick(), 0.);
            let frame = Duration::from_secs_f64(1. / f64::from(mode.fps()));
            clock::advance(Duration::from_millis(920) - frame);
            let remaining = (1. - graph.tick()) * f64::from(mode.fps());
            eprintln!("{mode:?} remaining frames {remaining:.2}");
            assert!((0.5..=2.).contains(&remaining));
            clock::advance(frame);
            assert_eq!(deliver(3, 0).tick(), 0.);
        }
    }

    #[test]
    fn late_live_correction_excludes_pauses_replay_and_meter_easing() {
        use crate::telemetry::state::SampleTime;
        let _clock = clock::scoped_virtual(None);
        let mode = Motion::Fps60;
        let interval = Duration::from_secs(1);
        let start = clock::now();
        let timing = |ms| SampleTime {
            start,
            delivery_gap: Some(Duration::from_millis(ms)),
            next: None,
        };
        for gap in [0, 920, 1000, 2000, 60000] {
            assert_eq!(
                Transition::history(mode, timing(gap), interval).duration,
                1.
            );
        }
        let late = timing(1080);
        assert_eq!(Transition::at(0., 1., mode, late).duration, 0.36);
        assert_eq!(Transition::history(Motion::Off, late, interval).tick(), 1.);
        let replay = SampleTime {
            next: Some(start + interval),
            ..late
        };
        assert_eq!(Transition::history(mode, replay, interval).duration, 0.36);
    }

    #[test]
    fn playback_settles_before_the_deadline_at_each_rate() {
        use crate::telemetry::state::SampleTime;
        let _clock = clock::scoped_virtual(None);
        for mode in [Motion::Fps30, Motion::Fps60, Motion::Fps120] {
            let start = clock::now();
            let window = |ms| SampleTime {
                start,
                next: Some(start + Duration::from_millis(ms)),
                delivery_gap: None,
            };
            let mut slide = Transition::at(0., 1., mode, window(125));
            let mut gap = Transition::at(0., 1., mode, window(3000));
            assert_eq!(Transition::at(0., 1., mode, window(5)).tick(), 1.);
            assert_eq!(Transition::at(0., 1., Motion::Off, window(125)).tick(), 1.);
            assert_eq!(slide.tick(), 0.);
            clock::advance(Duration::from_millis(50));
            let middle = slide.tick();
            assert!(middle > 0. && middle < 1.);
            assert_eq!(middle, Transition::at(0., 1., mode, window(125)).tick());
            clock::advance(Duration::from_millis(70));
            assert_eq!(slide.tick(), 1.);
            assert!(!slide.is_animating());
            assert!(gap.tick() < 1.);
            clock::advance(Duration::from_millis(240));
            assert_eq!(gap.tick(), 1.);
        }
    }

    #[test]
    fn reduced_motion_and_frame_deadlines() {
        let _clock = clock::scoped_virtual(None);
        let mut off = Transition::new(0., 1., Motion::Off);
        assert_eq!(off.tick(), 1.);
        assert!(!off.is_animating());
        let mut slow = Transition::new(0., 1., Motion::Fps30);
        let mut fast = Transition::new(0., 1., Motion::Fps120);
        clock::advance(Duration::from_millis(10));
        assert_eq!(slow.tick(), 0.);
        assert!(fast.tick() > 0.);
        clock::advance(Duration::from_millis(400));
        assert_eq!(fast.tick(), 1.);
        assert!(!fast.is_animating());
    }
}
