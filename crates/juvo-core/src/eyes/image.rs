//! Turning a (masked) frame into a model image: BGRA → RGB with the long
//! edge capped, using box filtering so small text stays legible.

use crate::brain::model::ImageInput;
use crate::platform::Frame;

/// Downscales so the longer edge is at most `max_edge` pixels (never upscales).
pub fn frame_to_image(frame: &Frame, max_edge: u32) -> ImageInput {
    let (w, h) = (frame.width.max(1), frame.height.max(1));
    let scale = (max_edge as f64 / w.max(h) as f64).min(1.0);
    let (nw, nh) = (
        ((w as f64 * scale).round() as u32).max(1),
        ((h as f64 * scale).round() as u32).max(1),
    );
    let mut rgb = vec![0u8; (nw * nh * 3) as usize];
    if !frame.is_well_formed() || frame.width == 0 || frame.height == 0 {
        return ImageInput {
            width: nw,
            height: nh,
            rgb,
        };
    }
    let px = &frame.pixels;
    for y in 0..nh {
        let y0 = (y as u64 * h as u64 / nh as u64) as u32;
        let y1 = (((y + 1) as u64 * h as u64 / nh as u64) as u32)
            .max(y0 + 1)
            .min(h);
        for x in 0..nw {
            let x0 = (x as u64 * w as u64 / nw as u64) as u32;
            let x1 = (((x + 1) as u64 * w as u64 / nw as u64) as u32)
                .max(x0 + 1)
                .min(w);
            let (mut r, mut g, mut b, mut n) = (0u32, 0u32, 0u32, 0u32);
            for sy in y0..y1 {
                let row = (sy * w) as usize * 4;
                for sx in x0..x1 {
                    let i = row + sx as usize * 4;
                    b += u32::from(px[i]);
                    g += u32::from(px[i + 1]);
                    r += u32::from(px[i + 2]);
                    n += 1;
                }
            }
            let o = ((y * nw + x) * 3) as usize;
            rgb[o] = (r / n) as u8;
            rgb[o + 1] = (g / n) as u8;
            rgb[o + 2] = (b / n) as u8;
        }
    }
    ImageInput {
        width: nw,
        height: nh,
        rgb,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::{CaptureTarget, DisplayId, Rect};
    use std::time::Instant;

    fn frame(w: u32, h: u32, bgra: [u8; 4]) -> Frame {
        Frame {
            target: CaptureTarget::Display(DisplayId(1)),
            width: w,
            height: h,
            bounds: Rect::new(0.0, 0.0, w as f64, h as f64),
            pixels: bgra.repeat((w * h) as usize).into(),
            captured_at: Instant::now(),
        }
    }

    #[test]
    fn caps_long_edge_and_converts_to_rgb() {
        let img = frame_to_image(&frame(2880, 1800, [10, 20, 30, 255]), 1280);
        assert_eq!((img.width, img.height), (1280, 800));
        assert_eq!(&img.rgb[..3], &[30, 20, 10]);
        assert_eq!(img.rgb.len(), (1280 * 800 * 3) as usize);
    }

    #[test]
    fn portrait_and_small_frames() {
        let img = frame_to_image(&frame(1080, 1920, [0; 4]), 960);
        assert_eq!((img.width, img.height), (540, 960));
        let img = frame_to_image(&frame(100, 50, [0; 4]), 1280);
        assert_eq!((img.width, img.height), (100, 50), "never upscales");
    }
}
