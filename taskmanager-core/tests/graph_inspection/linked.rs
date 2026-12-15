//! Check the cursor and readout pixels across all graphs in a comparison.
use super::Harness;

pub(super) fn assert_linked<const N: usize>(h: &mut Harness, names: [&str; N]) {
    let height = h.size.height;
    let plots = names.map(|name| h.rect(name));
    assert!(plots.iter().all(|r| r.height > 60. && r.y > 70.));
    let mut render = |pos: Option<usize>| {
        let (x, y) = pos
            .map(|i| {
                let r = plots[i];
                (r.x + r.width * 0.69, height - r.y - r.height / 2.)
            })
            .unwrap_or((20., 20.));
        h.app.on_mouse_move(x, y);
        h.frame();
        let mut fb = agg_gui::Framebuffer::new(1100, height as u32);
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        let pixels = fb.pixels_flipped();
        plots.map(|r| {
            let x = r.x as usize;
            pixels
                .as_chunks::<4400>()
                .0
                .iter()
                .skip((height - r.y - r.height) as usize)
                .take(r.height as usize)
                .flat_map(|line| line[x * 4..(x + r.width as usize) * 4].iter().copied())
                .collect::<Vec<_>>()
        })
    };
    let plain = render(None);
    for i in 0..N {
        let linked = render(Some(i));
        for j in 0..N {
            assert!(
                plain[j]
                    .iter()
                    .zip(&linked[j])
                    .filter(|(a, b)| a != b)
                    .count()
                    > 600,
                "missing readout on panel {j} from {i}"
            );
        }
        assert!(render(None) == plain);
    }
}
