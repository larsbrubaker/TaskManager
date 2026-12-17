//! Small solid CPU traces form a strip along a monotone time axis. Submit
//! the stroke, glow and antialiased edges together without polygon clipping.
use super::path::needs_curve;
use agg_gui::{Color, DrawCtx};

type Point = (f64, f64);

pub(super) fn supported(ctx: &dyn DrawCtx) -> bool {
    let t = ctx.transform();
    ctx.supports_retained_layers() && t.sx >= 1. && t.sx == t.sy && t.shx == 0. && t.shy == 0.
}

pub(super) fn paint(
    ctx: &mut dyn DrawCtx,
    points: impl Iterator<Item = Option<Point>>,
    smooth: bool,
    color: Color,
) {
    let mesh = build(points, smooth, ctx.transform().sx);
    if !mesh.indices.is_empty() {
        ctx.draw_triangles_aa(&mesh.vertices, &mesh.indices, color);
    }
}

fn build(points: impl Iterator<Item = Option<Point>>, smooth: bool, scale: f64) -> Mesh {
    let mut mesh = Mesh::default();
    let mut line: Vec<Point> = Vec::new();
    for sample in points.chain([None]) {
        if let Some(p) = sample {
            if let Some(&(x, y)) = line.last() {
                let (dx, dy) = (p.0 - x, p.1 - y);
                if dx == 0. && dy == 0. {
                    continue;
                }
                if smooth && needs_curve(dx.abs() * scale, dy.abs() * scale) {
                    // Same horizontal tangents and midpoint controls as the chart path.
                    let steps = (dx.abs().min(dy.abs()) * scale * 3.)
                        .sqrt()
                        .ceil()
                        .clamp(4., 32.) as usize;
                    for j in 1..steps {
                        let t = j as f64 / steps as f64;
                        line.push((
                            x + dx * (1.5 * t * (1. - t) + t * t * t),
                            y + dy * t * t * (3. - 2. * t),
                        ));
                    }
                }
            }
            line.push(p);
        } else {
            mesh.append(&line, scale);
            line.clear();
        }
    }
    mesh
}

#[derive(Default)]
struct Mesh {
    vertices: Vec<[f32; 3]>,
    indices: Vec<u32>,
}

fn normal(a: Point, b: Point) -> Point {
    let (x, y) = (a.1 - b.1, b.0 - a.0);
    let length = x.hypot(y);
    (x / length, y / length)
}

impl Mesh {
    fn append(&mut self, line: &[Point], scale: f64) {
        if line.len() < 2 {
            return;
        }
        // A one-device-pixel fade at both edges of each stroke. Keep the
        // centre vertex so a round join can pivot at the measured value.
        let aa = 0.5 / scale;
        let profile = [
            (-2.5 - aa, 0.),
            (-2.5 + aa, 0.13),
            (-0.9 - aa, 0.13),
            (-0.9 + aa, 1.),
            (0., 1.),
            (0.9 - aa, 1.),
            (0.9 + aa, 0.13),
            (2.5 - aa, 0.13),
            (2.5 + aa, 0.),
        ];
        let n = profile.len() as u32;
        self.vertices.reserve(line.len() * profile.len());
        self.indices
            .reserve((line.len() - 1) * 6 * (profile.len() - 1));
        let mut prior = normal(line[0], line[1]);
        for (i, &(x, y)) in line.iter().enumerate() {
            let next = line.get(i + 1).map_or(prior, |&p| normal((x, y), p));
            let sum = (prior.0 + next.0, prior.1 + next.1);
            let mut cross_section = |nx: f64, ny: f64, connect: bool| {
                let start = self.vertices.len() as u32;
                for (d, a) in profile {
                    self.vertices
                        .push([(x + d * nx) as f32, (y + d * ny) as f32, a]);
                }
                if connect {
                    for j in start..start + n - 1 {
                        self.indices
                            .extend_from_slice(&[j - n, j - n + 1, j, j, j - n + 1, j + 1]);
                    }
                }
            };
            let dot = prior.0 * next.0 + prior.1 * next.1;
            if dot > 0.5 {
                cross_section(sum.0 / (1. + dot), sum.1 / (1. + dot), i > 0);
            } else {
                // Round a tight reversal around the measured point. A long
                // miter would project a false spike beyond the sample.
                cross_section(prior.0, prior.1, true);
                let turn = (prior.0 * next.1 - prior.1 * next.0).atan2(dot);
                let steps = (turn.abs() / std::f64::consts::FRAC_PI_4).ceil() as usize;
                for step in 1..steps {
                    let (sin, cos) = (turn * step as f64 / steps as f64).sin_cos();
                    cross_section(
                        prior.0 * cos - prior.1 * sin,
                        prior.0 * sin + prior.1 * cos,
                        true,
                    );
                }
                cross_section(next.0, next.1, true);
            }
            prior = next;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gaps_split_the_mesh_and_singletons_stay_with_the_dot_renderer() {
        let points = [
            Some((90., 5.)),
            Some((80., 22.)),
            None,
            Some((60., 15.)),
            None,
            Some((40., 1.)),
            Some((25., 10.)),
        ];
        for smooth in [true, false] {
            let mesh = build(points.into_iter(), smooth, 2.);
            assert!(mesh.vertices.iter().any(|p| p[0] > 75.));
            assert!(mesh.vertices.iter().any(|p| p[0] < 45.));
            for triangle in mesh.indices.as_chunks::<3>().0 {
                let x = triangle.map(|i| mesh.vertices[i as usize][0]);
                assert!(x.iter().all(|v| *v > 75.) || x.iter().all(|v| *v < 45.));
            }
        }
        assert!(build([Some((1., 1.))].into_iter(), true, 2.)
            .vertices
            .is_empty());
    }

    #[test]
    fn spikes_keep_the_measured_peak_without_an_extended_miter() {
        let points = [(50., 3.), (50., 3.), (49., 103.), (48., 3.)];
        for scale in [1., 1.5, 2.] {
            for smooth in [true, false] {
                let mesh = build(points.into_iter().map(Some), smooth, scale);
                for p in points {
                    assert!(mesh.vertices.contains(&[p.0 as f32, p.1 as f32, 1.]));
                }
                for [x, y, a] in mesh.vertices {
                    assert!(x.is_finite() && (0. ..=106.).contains(&y));
                    assert!((0. ..=1.).contains(&a));
                }
            }
        }
    }

    #[test]
    fn smoothing_follows_the_same_cubic_as_the_area() {
        let points = [Some((100., 10.)), Some((90., 40.))];
        let line = build(points.into_iter(), false, 1.);
        let curve = build(points.into_iter(), true, 1.);
        assert!(curve.vertices.len() > line.vertices.len());
        for [x, y, a] in curve.vertices {
            assert!(x.is_finite() && y.is_finite() && a.is_finite());
        }
        let curve = build(points.into_iter(), true, 2.);
        // Eight steps include the midpoint of this symmetric cubic.
        assert!(curve.vertices.contains(&[95., 25., 1.]));
    }
}
