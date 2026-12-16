//! Give recent measurements more horizontal space without changing sample
//! times or averaging readings. The same map drives the grid and cursors.
use super::{pitch, Settings};
use crate::settings::Spacing;

#[derive(Clone, Copy)]
pub(super) struct TimeAxis {
    width: f64,
    intervals: f64,
    step: f64,
    eased: bool,
}

// With an exponential scale, advancing every point by the same age
// amounts to a horizontal scale and translation. The GPU can reuse a
// retained trace while the newest segment rolls in at full resolution.
const RATIO: f64 = 6.;

impl TimeAxis {
    pub(super) fn new(style: Settings, width: f64) -> Self {
        Self {
            width,
            intervals: (style.columns() - 1) as f64,
            step: pitch(style, width),
            eased: style.spacing == Spacing::Fit && !style.compress,
        }
    }

    pub(super) fn x(self, age: f64) -> f64 {
        if !self.eased {
            return self.width - age * self.step;
        }
        if age == 0. {
            return self.width;
        }
        self.width * (RATIO.ln() * (1. - age / self.intervals)).exp_m1() / (RATIO - 1.)
    }

    pub(super) fn grid(self, fraction: f64) -> f64 {
        if !self.eased {
            return self.width * fraction;
        }
        self.x((1. - fraction) * self.intervals)
    }

    fn age(self, x: f64) -> f64 {
        if !self.eased {
            return (self.width - x) / self.step;
        }
        self.intervals * (1. - ((RATIO - 1.) * x / self.width).ln_1p() / RATIO.ln())
    }

    // The incoming endpoint stays on the right while its first
    // interval grows. All older samples advance together.
    pub(super) fn position(self, slot: usize, progress: f64) -> f64 {
        if slot == 0 {
            self.width
        } else {
            self.x((slot - 1) as f64 + progress)
        }
    }

    pub(super) fn nearest(self, x: f64, progress: f64) -> usize {
        if x == self.width {
            return 0;
        }
        let newer = (self.age(x) + (1. - progress)).floor().max(0.) as usize;
        let mid = (self.position(newer, progress) + self.position(newer + 1, progress)) * 0.5;
        newer + usize::from(x <= mid)
    }

    pub(super) fn transform(self, elapsed: f64) -> (f64, f64) {
        if !self.eased {
            return (1., -elapsed * self.step);
        }
        let scale = (-RATIO.ln() * elapsed / self.intervals).exp();
        (scale, (scale - 1.) * (self.width / (RATIO - 1.) - 3.))
    }

    // Overdraw the halo and curve joins past both clips. The left side
    // can contain many more samples than an equally wide strip on the right.
    pub(super) fn edges(self, steps: usize) -> [(f64, usize); 2] {
        let left = 7. + self.x(self.intervals - 1.);
        let right = 8. + self.width - self.x(steps as f64);
        // Insets already provide three points. Allow for the 2.5 point
        // glow and antialiasing, then keep three vertices for the joins.
        let old = self.intervals - self.age((left + 1.).min(self.width));
        let new = self.age((self.width - right - 1.).max(0.));
        [
            (left, old.ceil() as usize + 3),
            (right, new.ceil() as usize + 3),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Span;

    #[test]
    fn recent_samples_are_wider_and_inspection_round_trips() {
        for span in [Span::Normal, Span::Double, Span::Quad] {
            let style = Settings {
                span,
                ..Default::default()
            };
            for width in [71., 331.25, 963.] {
                let axis = TimeAxis::new(style, width);
                let last = style.columns() - 1;
                assert_eq!(axis.x(last as f64), 0.);
                assert_eq!(axis.x(0.), width);
                assert!(width - axis.x(1.) > 5. * axis.x(last as f64 - 1.));
                assert!(axis.x(last as f64 / 2.) < width * 0.30);
                for i in 0..last {
                    let x = axis.x(i as f64);
                    let next = axis.x(i as f64 + 1.);
                    let mid = (x + next) * 0.5;
                    assert!(x > next);
                    assert_eq!(axis.nearest(x, 1.), i);
                    assert_eq!(axis.nearest(mid + 0.001, 1.), i);
                    assert_eq!(axis.nearest(mid - 0.001, 1.), i + 1);
                }
            }
        }
    }

    #[test]
    fn moving_column_selects_the_visible_reading_including_the_incoming_segment() {
        for spacing in [Spacing::Fit, Spacing::Uniform, Spacing::Px8] {
            let axis = TimeAxis::new(
                Settings {
                    spacing,
                    ..Default::default()
                },
                590.,
            );
            for progress in [0.01, 0.25, 0.7, 1.] {
                let x = |i: usize| {
                    axis.x(if i == 0 {
                        0.
                    } else {
                        (i - 1) as f64 + progress
                    })
                };
                for i in 0..59 {
                    let mid = (x(i) + x(i + 1)) * 0.5;
                    assert_eq!(axis.nearest(mid + 0.001, progress), i);
                    assert_eq!(axis.nearest(mid - 0.001, progress), i + 1);
                }
            }
        }
    }

    #[test]
    fn cached_positions_follow_fractional_time_at_every_age() {
        for spacing in [Spacing::Fit, Spacing::Uniform] {
            let axis = TimeAxis::new(
                Settings {
                    spacing,
                    ..Default::default()
                },
                327.,
            );
            for elapsed in [0., 0.25, 0.95, 1.5, 4.71, 7.99] {
                let (scale, dx) = axis.transform(elapsed);
                for i in 0..51 {
                    let old = axis.x(i as f64) + 3.;
                    let new = axis.x(i as f64 + elapsed) + 3.;
                    assert!((old * scale + dx - new).abs() < 1e-9);
                }
            }
        }
    }

    #[test]
    fn fixed_pitch_uniform_and_bucket_modes_keep_their_scales() {
        for (spacing, compress, step) in [
            (Spacing::Uniform, false, 10.),
            (Spacing::Fit, true, 10.),
            (Spacing::Px8, false, 8.),
        ] {
            let axis = TimeAxis::new(
                Settings {
                    spacing,
                    compress,
                    ..Default::default()
                },
                590.,
            );
            for age in 0..60 {
                assert_eq!(axis.x(age as f64), 590. - age as f64 * step);
            }
        }
    }
}
