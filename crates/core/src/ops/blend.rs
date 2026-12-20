//! Edge blending: cross-fade the image with its half-offset copy near the borders.
//!
//! Done one axis at a time. For the horizontal pass, the half-offset copy is continuous across
//! the left/right wrap but has a seam in the middle; the original is the other way round. A
//! weight that favours the copy near the border and the original in the middle gives an image
//! that is continuous everywhere. The vertical pass repeats that on the result.
//!
//! A plain linear blend averages two uncorrelated textures and loses contrast. With
//! [`EdgeBlend::preserve_variance`], the blend is renormalised around the mean so the result
//! keeps the source's variance (Heitz & Neyret 2018).

use serde::{Deserialize, Serialize};

use crate::image::{Image, Rgba, to_f32};
use crate::ops::offset::shift;

/// Make the image tile by blending its borders with its half-offset copy.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, novafile::NovaSchema)]
#[serde(default)]
pub struct EdgeBlend {
    /// Width of the fade per side as a fraction of the size, `0.01..=0.5`.
    #[nova(default = "0.25")]
    pub width: f32,
    /// Keep contrast in the faded band instead of washing it out.
    #[nova(default = "true")]
    pub preserve_variance: bool,
}

impl Default for EdgeBlend {
    fn default() -> Self {
        Self {
            width: 0.25,
            preserve_variance: true,
        }
    }
}

/// The axis an [`EdgeBlend`] pass works on.
#[derive(Clone, Copy)]
enum Axis {
    /// Fix the left/right seam.
    Horizontal,
    /// Fix the top/bottom seam.
    Vertical,
}

impl EdgeBlend {
    /// The tileable version of `input`.
    #[must_use]
    pub fn apply(&self, input: &Image) -> Image {
        let horizontal = self.pass(input, Axis::Horizontal);
        self.pass(&horizontal, Axis::Vertical)
    }

    /// One blend pass removing the wrap seam along `axis`.
    fn pass(&self, input: &Image, axis: Axis) -> Image {
        let (w, h) = (input.width(), input.height());
        let copy = match axis {
            Axis::Horizontal => shift(input, crate::image::to_isize(w / 2), 0),
            Axis::Vertical => shift(input, 0, crate::image::to_isize(h / 2)),
        };
        let mean = input.mean();
        let width = self.width.clamp(0.01, 0.5);

        Image::from_fn(w, h, |x, y| {
            let (pos, size) = match axis {
                Axis::Horizontal => (x, w),
                Axis::Vertical => (y, h),
            };
            let weight = border_weight(pos, size, width);
            self.mix(input.get(x, y), copy.get(x, y), weight, mean)
        })
    }

    /// Blend `a` (weight `wa`) with `b` (weight `1 - wa`).
    fn mix(&self, a: Rgba, b: Rgba, wa: f32, mean: Rgba) -> Rgba {
        let wb = 1.0 - wa;
        let norm = if self.preserve_variance {
            (wa * wa + wb * wb).sqrt()
        } else {
            1.0
        };

        std::array::from_fn(|c| {
            if c == 3 {
                return a[3] * wa + b[3] * wb;
            }

            mean[c] + ((a[c] - mean[c]) * wa + (b[c] - mean[c]) * wb) / norm
        })
    }
}

/// Weight of the original at `pos` along an axis of `size`: 0 at the border, rising smoothly to
/// 1 at `width * size` from it.
fn border_weight(pos: usize, size: usize, width: f32) -> f32 {
    let centre = to_f32(pos) + 0.5;
    let from_border = centre.min(to_f32(size) - centre) / to_f32(size);
    let t = (from_border / width).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    //! Seam removal and contrast preservation.

    use super::*;
    use crate::metrics::seam_score;
    use crate::testing::photo_like;

    /// Standard deviation of the red channel.
    fn std_dev(img: &Image) -> f32 {
        let mean = img.mean()[0];
        let var: f32 = img
            .pixels()
            .iter()
            .map(|p| (p[0] - mean).powi(2))
            .sum::<f32>()
            / to_f32(img.pixels().len());
        var.sqrt()
    }

    /// The blended image tiles.
    #[test]
    fn removes_the_seam() {
        let img = photo_like(96, 96, 4);
        let ratio = seam_score(&EdgeBlend::default().apply(&img)).ratio();
        assert!(ratio < 1.2, "ratio {ratio}");
    }

    /// Variance-preserving blending keeps the standard deviation of stationary texture within
    /// 5 %. (A lighting ramp is not stationary; blending rightly flattens it.)
    #[test]
    fn keeps_contrast() {
        let mut rng = crate::rng::Rng::new(5);
        let img = Image::from_fn(96, 96, |_, _| {
            let v = rng.unit();
            [v, v, v, 1.0]
        });
        let out = EdgeBlend::default().apply(&img);
        let (before, after) = (std_dev(&img), std_dev(&out));
        assert!((after / before - 1.0).abs() < 0.05, "{before} -> {after}");
    }
}
