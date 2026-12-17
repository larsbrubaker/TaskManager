use super::*;
use crate::settings::Spacing;
use agg_gui::{Framebuffer, GfxCtx};

#[test]
fn isolated_dots_keep_their_pitch_on_resize_and_stay_inside_the_card() {
    for width in [64, 82] {
        let render = |show: bool| {
            let mut fb = Framebuffer::new(120, 60);
            let mut ctx = GfxCtx::new(&mut fb);
            ctx.translate(24., 0.);
            let mut history = History::new(20);
            for i in 0..20 {
                history.push(if show && i % 2 == 1 {
                    Reading::Value(50.)
                } else {
                    Reading::Unavailable
                });
            }
            let mut graph = TraceGraph::new(Channel::Cpu)
                .styled(Settings {
                    spacing: Spacing::Px8,
                    ..Settings::default()
                })
                .with_trace(Channel::Cpu, Some(&history), 100.)
                .still();
            graph.set_bounds(Rect::new(0., 0., width as f64, 60.));
            graph.paint(&mut ctx);
            fb.pixels_flipped()
        };
        let empty = render(false);
        let dots = render(true);
        let changed = |x: usize| {
            (0..60).any(|y| {
                let i = 4 * (120 * y + x);
                empty[i..i + 4] != dots[i..i + 4]
            })
        };
        assert!(!(0..24).any(changed));
        let right = 24 + width - 3;
        for i in 0..4 {
            assert!(changed(right - i * 16));
            assert!(!changed(right - i * 16 - 8));
        }
    }
}

#[test]
fn shaded_area_breaks_at_a_missing_reading_even_in_motion() {
    use agg_gui::clock;
    let _time = clock::scoped_virtual(None);
    let fonts = crate::install_theme_and_fonts(1.).unwrap();
    let mut h = History::default();
    for i in 0..60 {
        h.push(if (27..=32).contains(&i) {
            Reading::Unavailable
        } else {
            Reading::Value(80.)
        });
    }
    let mut graph = TraceGraph::new(Channel::Cpu)
        .percent_axes(&fonts, false)
        .with_trace(Channel::Cpu, Some(&h), 100.);
    let empty =
        super::motion::paint(&mut TraceGraph::new(Channel::Cpu).percent_axes(&fonts, false));
    for delay in [0, 65, 400] {
        clock::advance(std::time::Duration::from_millis(delay));
        let frame = super::motion::paint(&mut graph);
        let pixel = |x: usize| {
            let i = (596 * 80 + x) * 4;
            frame[i..i + 4] != empty[i..i + 4]
        };
        assert!(pixel(160) && pixel(490));
        let rect = graph.plot_area();
        assert!(!pixel(
            (rect.x + TimeAxis::new(graph.style, rect.width).x(29.)).round() as usize
        ));
    }
}

#[test]
fn late_live_sample_finishes_on_the_original_boundary_in_every_spacing() {
    use super::motion::paint;
    use crate::telemetry::state::SampleTime;
    use agg_gui::clock;
    use std::time::Duration;
    let _time = clock::scoped_virtual(None);
    let mut history = History::default();
    for i in 0..245 {
        history.push(Reading::Value((i * 17 % 100) as f32));
    }
    for (spacing, compress) in [
        (Spacing::Fit, false),
        (Spacing::Px8, false),
        (Spacing::Fit, true),
    ] {
        let timing = SampleTime {
            delivery_gap: Some(Duration::from_millis(1080)),
            ..clock::now().into()
        };
        let build = || {
            TraceGraph::new(Channel::Cpu)
                .styled(Settings {
                    spacing,
                    compress,
                    ..Settings::default()
                })
                .with_trace(Channel::Cpu, Some(&history), 100.)
        };
        let mut live = build().sampled(Some(timing));
        let settled = paint(&mut build().still());
        let start = paint(&mut live);
        clock::advance(Duration::from_millis(900));
        let penultimate = paint(&mut live);
        assert!(penultimate != start && penultimate != settled);
        clock::advance(Duration::from_millis(20));
        assert!(paint(&mut live) == settled);
        assert!(live.next_draw_deadline().is_none());
    }
}
