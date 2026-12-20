//! Synthetic test images shared by the op tests.

use crate::image::{Image, to_f32};
use crate::rng::Rng;

/// Smooth value noise plus a left-to-right lighting ramp: textured like a photo, and far from
/// tileable, with a strong seam on both axes.
pub fn photo_like(width: usize, height: usize, seed: u64) -> Image {
    let lattice = 8;
    let mut rng = Rng::new(seed);
    let grid: Vec<f32> = (0..(lattice + 1) * (lattice + 1))
        .map(|_| rng.unit())
        .collect();
    let at = |gx: usize, gy: usize| grid[gy * (lattice + 1) + gx];
    let fine: Vec<f32> = (0..width * height).map(|_| rng.unit()).collect();

    Image::from_fn(width, height, |x, y| {
        let fx = to_f32(x) / to_f32(width) * to_f32(lattice);
        let fy = to_f32(y) / to_f32(height) * to_f32(lattice);
        let (gx, gy) = (fx.floor(), fy.floor());
        let (tx, ty) = (smooth(fx - gx), smooth(fy - gy));
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "floor of non-negative"
        )]
        let (ix, iy) = (gx as usize, gy as usize);
        let top = lerp(at(ix, iy), at(ix + 1, iy), tx);
        let bottom = lerp(at(ix, iy + 1), at(ix + 1, iy + 1), tx);
        let noise = lerp(top, bottom, ty);
        let ramp = 0.3 + 0.7 * to_f32(x) / to_f32(width);
        let v = (noise * 0.7 + fine[y * width + x] * 0.3) * ramp;
        [v, v * 0.8, v * 0.6, 1.0]
    })
}

/// Smoothstep on `0..=1`.
fn smooth(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

/// Linear interpolation from `a` to `b`.
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
