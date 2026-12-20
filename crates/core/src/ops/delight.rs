//! Remove large-scale lighting: divide the image by a heavy blur of itself.
//!
//! A brightness gradient tiles as an obvious grid even when every seam is perfect. Dividing by
//! the low-frequency illumination (in linear light) approximates the surface's albedo.

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::image::{Image, Rgba, to_f32};

/// Flatten low-frequency lighting.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, novafile::NovaSchema)]
#[serde(default)]
pub struct Delight {
    /// Blur radius as a fraction of the shorter side; structure larger than this counts as light.
    #[nova(default = "0.15")]
    pub radius: f32,
    /// How much of the lighting to remove, `0..=1`.
    #[nova(default = "1.0")]
    pub strength: f32,
}

impl Default for Delight {
    fn default() -> Self {
        Self {
            radius: 0.15,
            strength: 1.0,
        }
    }
}

/// Keeps the division finite on black pixels.
const EPSILON: f32 = 1e-4;

impl Delight {
    /// `input` with its large-scale lighting divided out, keeping the overall mean.
    #[must_use]
    pub fn apply(&self, input: &Image) -> Image {
        let shorter = to_f32(input.width().min(input.height()));
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "clamped non-negative"
        )]
        let radius = (self.radius.max(0.0) * shorter * 0.5).round() as usize;
        let light = gaussian_ish(input, radius.max(1));
        let mean = input.mean();
        let strength = self.strength.clamp(0.0, 1.0);

        let mut out = input.clone();
        for (p, l) in out.pixels_mut().iter_mut().zip(light.pixels()) {
            for c in 0..3 {
                p[c] *= (mean[c] / (l[c] + EPSILON)).powf(strength);
            }
        }

        out
    }
}

/// Three box blurs of `radius` (edge-clamped): a cheap, close Gaussian approximation whose
/// cost does not depend on the radius.
#[must_use]
pub fn gaussian_ish(input: &Image, radius: usize) -> Image {
    let mut img = input.clone();
    for _ in 0..3 {
        img = box_blur_rows(&img, radius);
        img = transpose(&box_blur_rows(&transpose(&img), radius));
    }

    img
}

/// Horizontal box blur of width `2 * radius + 1` with clamped edges, one row per thread task.
fn box_blur_rows(input: &Image, radius: usize) -> Image {
    let w = input.width();
    let mut out = input.clone();
    out.pixels_mut()
        .par_chunks_mut(w)
        .zip(input.pixels().par_chunks(w))
        .for_each(|(dst, src)| blur_row(src, dst, radius));

    out
}

/// Sliding-window mean of `src` into `dst`, repeating the edge pixels outside the row.
fn blur_row(src: &[Rgba], dst: &mut [Rgba], radius: usize) {
    let w = src.len();
    let at = |i: isize| src[i.clamp(0, crate::image::to_isize(w) - 1).unsigned_abs()];
    let r = crate::image::to_isize(radius);
    let norm = 1.0 / to_f32(2 * radius + 1);

    let mut sum = [0.0f32; 4];
    for i in -r..=r {
        add(&mut sum, at(i), 1.0);
    }

    for (x, d) in dst.iter_mut().enumerate() {
        *d = sum.map(|s| s * norm);
        let x = crate::image::to_isize(x);
        add(&mut sum, at(x + r + 1), 1.0);
        add(&mut sum, at(x - r), -1.0);
    }
}

/// `sum += sign * p`, per channel.
fn add(sum: &mut Rgba, p: Rgba, sign: f32) {
    for (s, v) in sum.iter_mut().zip(p) {
        *s += sign * v;
    }
}

/// The image mirrored about its main diagonal.
#[must_use]
pub fn transpose(input: &Image) -> Image {
    Image::from_fn(input.height(), input.width(), |x, y| input.get(y, x))
}

#[cfg(test)]
mod tests {
    //! The lighting ramp of the synthetic photo goes away.

    use super::*;
    use crate::testing::photo_like;

    /// Mean of the red channel over a band of columns.
    fn column_band_mean(img: &Image, cols: std::ops::Range<usize>) -> f32 {
        let mut sum = 0.0;
        for y in 0..img.height() {
            for x in cols.clone() {
                sum += img.get(x, y)[0];
            }
        }

        sum / to_f32(img.height() * cols.len())
    }

    /// The left and right thirds end up about equally bright.
    #[test]
    fn removes_horizontal_ramp() {
        let img = photo_like(96, 96, 3);
        let before = column_band_mean(&img, 64..96) / column_band_mean(&img, 0..32);
        let flat = Delight::default().apply(&img);
        let after = column_band_mean(&flat, 64..96) / column_band_mean(&flat, 0..32);
        assert!(before > 1.8, "ramp {before}");
        assert!((after - 1.0).abs() < 0.2, "after {after}");
    }
}
