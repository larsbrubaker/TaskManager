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
