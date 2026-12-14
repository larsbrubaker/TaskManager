//! Lossless APNG updates. Keep the previous canvas between frames and
//! encode the smallest rectangle that covers every changed pixel.

#[derive(Default)]
pub(super) struct Frames {
    previous: Vec<u8>,
    patch: Vec<u8>,
}

impl Frames {
    pub(super) fn write<W: std::io::Write>(
        &mut self,
        writer: &mut png::Writer<W>,
        width: usize,
        pixels: Vec<u8>,
    ) -> Result<(), png::EncodingError> {
        if self.previous.is_empty() {
            writer.write_image_data(&pixels)?;
        } else {
            let (x, y, w, h) = changes(width, &self.previous, &pixels);
            writer.reset_frame_position()?;
            writer.set_frame_dimension(w as u32, h as u32)?;
            writer.set_frame_position(x as u32, y as u32)?;
            self.patch.clear();
            for row in y..y + h {
                let offset = (row * width + x) * 4;
                self.patch
                    .extend_from_slice(&pixels[offset..offset + w * 4]);
            }
            // In an opaque rectangle, transparent pixels can skip large
            // unchanged areas between moving controls. For translucent
            // artwork replace the rectangle verbatim to preserve alpha.
            let blend = if self.patch.as_chunks::<4>().0.iter().all(|p| p[3] == 255) {
                for (row, line) in self.patch.chunks_exact_mut(w * 4).enumerate() {
                    let offset = ((row + y) * width + x) * 4;
                    let old = &self.previous[offset..offset + w * 4];
                    for (a, b) in line
                        .as_chunks_mut::<4>()
                        .0
                        .iter_mut()
                        .zip(old.as_chunks::<4>().0.iter())
                    {
                        if a == b {
                            a.fill(0);
                        }
                    }
                }
                png::BlendOp::Over
            } else {
                png::BlendOp::Source
            };
            writer.set_blend_op(blend)?;
            writer.write_image_data(&self.patch)?;
        }
        self.previous = pixels;
        Ok(())
    }
}

fn changes(width: usize, before: &[u8], after: &[u8]) -> (usize, usize, usize, usize) {
    let height = after.len() / (width * 4);
    let (mut left, mut top, mut right, mut bottom) = (width, height, 0, 0);
    for (y, (a, b)) in before
        .chunks_exact(width * 4)
        .zip(after.chunks_exact(width * 4))
        .enumerate()
    {
        if a == b {
            continue;
        }
        top = top.min(y);
        bottom = y + 1;
        let mut pairs = a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0.iter());
        left = left.min(pairs.clone().position(|(p, q)| p != q).unwrap_or(0));
        right = right.max(pairs.rposition(|(p, q)| p != q).unwrap_or(width - 1) + 1);
    }
    if bottom == 0 {
        // Even a still frame owns time in the loop. APNG requires nonzero dimensions.
        (0, 0, 1, 1)
    } else {
        (left, top, right - left, bottom - top)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moving_rectangles_reconstruct_every_pixel_including_alpha_and_holds() {
        let mut images = vec![vec![255; 6 * 4 * 4]; 5];
        images[1][95] = 0;
        images[2] = images[1].clone();
        images[3][4] = 12;
        images[4][4] = 12;
        images[4][55] = 99;
        let mut bytes = Vec::new();
        let mut enc = png::Encoder::new(&mut bytes, 6, 4);
        enc.set_color(png::ColorType::Rgba);
        enc.set_animated(images.len() as u32, 0).unwrap();
        let mut writer = enc.write_header().unwrap();
        let mut frames = Frames::default();
        for (i, pixels) in images.iter().enumerate() {
            writer.set_frame_delay(1 + i as u16, 60).unwrap();
            frames.write(&mut writer, 6, pixels.clone()).unwrap();
        }
        writer.finish().unwrap();
        let mut reader = png::Decoder::new(bytes.as_slice()).read_info().unwrap();
        let mut canvas = vec![0; reader.output_buffer_size()];
        let mut patch = canvas.clone();
        for (i, expected) in images.iter().enumerate() {
            let frame = reader.next_frame(&mut patch).unwrap();
            let control = reader.info().frame_control.unwrap();
            let over = control.blend_op == png::BlendOp::Over;
            assert_eq!(over, i == 2 || i == 3);
            assert_eq!(control.dispose_op, png::DisposeOp::None);
            assert_eq!((control.delay_num, control.delay_den), (1 + i as u16, 60));
            if i == 1 || i == 2 || i == 4 {
                assert_eq!((frame.width, frame.height), (1, 1));
            }
            for y in 0..frame.height as usize {
                let at = ((control.y_offset as usize + y) * 6 + control.x_offset as usize) * 4;
                let n = frame.line_size;
                for (pixel, update) in canvas[at..at + n]
                    .as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .zip(patch[y * n..(y + 1) * n].as_chunks::<4>().0.iter())
                {
                    if !over || update[3] == 255 {
                        pixel.copy_from_slice(update);
                    } else {
                        assert_eq!(*update, [0; 4]);
                    }
                }
            }
            assert_eq!(&canvas, expected);
        }
    }
}
