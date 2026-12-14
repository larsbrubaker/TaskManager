//! Store only dashboard changes while measuring. Do PNG compression and
//! file I/O after the worker finishes so neither competes with the benchmark.
use super::*;

#[path = "../../../taskmanager-core/examples/motion/frames.rs"]
mod frames;

const WIDTH: usize = 860;
const HEIGHT: usize = 610;
const BUDGET: usize = 150 * 1024 * 1024;

// Each frame is relative to the same first image. A long recording can
// discard intermediate frames without breaking later ones.
#[derive(PartialEq)]
struct Patch {
    offset: u32,
    bytes: [u8; 32],
}
struct Frame {
    time: Instant,
    changes: Box<[Patch]>,
}

#[derive(Default)]
pub(super) struct Capture {
    base: Vec<u8>,
    frames: Vec<Frame>,
    bytes: usize,
    spacing: Duration,
}

impl Capture {
    pub(super) fn sample(&mut self, fb: &Framebuffer) {
        let time = Instant::now();
        let lines = fb
            .pixels()
            .rchunks_exact(1100 * 4)
            .skip(54)
            .take(HEIGHT)
            .map(|line| &line[240 * 4..]);
        if self.base.is_empty() {
            self.base.reserve(WIDTH * HEIGHT * 4);
            for line in lines.clone() {
                self.base.extend_from_slice(line);
            }
            self.bytes = self.base.len();
        }
        let mut changes = Vec::new();
        for (y, (line, initial)) in lines
            .zip(self.base.as_chunks::<{ WIDTH * 4 }>().0.iter())
            .enumerate()
        {
            if line == initial {
                continue;
            }
            // One row ends in a half block. Overlap the final block with its
            // neighbour so even the last pixel is represented losslessly.
            for x in (0..line.len()).step_by(32) {
                let x = x.min(line.len() - 32);
                if line[x..x + 32] != initial[x..x + 32] {
                    let mut bytes = [0; 32];
                    bytes.copy_from_slice(&line[x..x + 32]);
                    changes.push(Patch {
                        offset: (y * WIDTH * 4 + x) as u32,
                        bytes,
                    });
                }
            }
        }
        if self
            .frames
            .last()
            .is_some_and(|f| f.changes.as_ref() == changes)
        {
            return;
        }
        // On long runs coarsen the cadence uniformly. Keep the last
        // sample provisional so we always capture the final reading.
        if self.frames.len() >= 2 {
            let n = self.frames.len();
            if self.frames[n - 1].time - self.frames[n - 2].time < self.spacing {
                if let Some(last) = self.frames.pop() {
                    self.bytes -= size_of_val(&*last.changes);
                }
            }
        }
        self.bytes += size_of_val(changes.as_slice());
        self.frames.push(Frame {
            time,
            changes: changes.into_boxed_slice(),
        });
        if self.bytes > BUDGET {
            self.spacing = (self.spacing * 2).max(Duration::from_millis(32));
            let last = self.frames.len() - 1;
            let mut i = 0;
            self.frames.retain(|frame| {
                let keep = i % 2 == 0 || i == last;
                i += 1;
                if !keep {
                    self.bytes -= size_of_val(&*frame.changes);
                }
                keep
            });
        }
    }

    fn pixels(&self, frame: &Frame) -> Vec<u8> {
        let mut pixels = self.base.clone();
        for patch in &frame.changes {
            let start = patch.offset as usize;
            pixels[start..start + 32].copy_from_slice(&patch.bytes);
        }
        pixels
    }

    pub(super) fn save(self, output: &str) -> Result<()> {
        let file = std::fs::File::create(format!("target/{output}-benchmark.png"))?;
        let mut encoder =
            png::Encoder::new(std::io::BufWriter::new(file), WIDTH as u32, HEIGHT as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_animated(self.frames.len() as u32, 0)?;
        let mut writer = encoder.write_header()?;
        let mut updates = frames::Frames::default();
        let mut elapsed = 0;
        for (i, frame) in self.frames.iter().enumerate() {
            let delay = self.frames.get(i + 1).map_or(1000, |next| {
                let end = (next.time - self.frames[0].time).as_millis();
                let delay = end.saturating_sub(elapsed).clamp(1, 60000);
                elapsed += delay;
                delay as u16
            });
            writer.set_frame_delay(delay, 1000)?;
            updates.write(&mut writer, WIDTH, self.pixels(frame))?;
        }
        writer.finish()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sparse_motion_keeps_earlier_frames() {
        let mut capture = Capture::default();
        let mut fb = Framebuffer::new(1100, 700);
        for i in 0..90 {
            fb.pixels_mut()[1100 * 100 * 4 + (250 + i) * 4] = 255;
            fb.pixels_mut()[1100 * 101 * 4 - 1] = i as u8;
            capture.sample(&fb);
            let expected = fb
                .pixels()
                .rchunks_exact(1100 * 4)
                .skip(54)
                .take(610)
                .flat_map(|line| line[240 * 4..].iter().copied())
                .collect::<Vec<_>>();
            assert!(capture.pixels(&capture.frames[i]) == expected);
            capture.sample(&fb);
        }
        assert_eq!(capture.frames.len(), 90);
        assert!(capture.bytes < 3 * 1024 * 1024);
    }
}
