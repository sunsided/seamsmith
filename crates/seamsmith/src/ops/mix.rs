//! Blend two images: the first input's size wins, the second is stretched to fit.
//!
//! Either uniformly, or by height: the second input shows where its surface, raised by the
//! factor, stands above the first's, so moss fills the gaps between cobbles and sand pools
//! between pebbles instead of veiling them.

use serde::{Deserialize, Serialize};

use crate::image::{Image, Rgba};

/// Weighted blend of two inputs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, novafile::NovaSchema)]
#[serde(default)]
pub struct Mix {
    /// Weight of the second input, `0..=1`.
    #[nova(default = "0.5")]
    pub factor: f32,
    /// Keep contrast instead of averaging it away (renormalise around the means).
    #[nova(default = "true")]
    pub preserve_variance: bool,
    /// Blend by height instead of uniformly: see [`Mix::height_weights`].
    #[nova(default = "false")]
    pub by_height: bool,
    /// Height range over which a height blend fades from one input to the other; `0` is a
    /// hard edge.
    #[nova(default = "0.1")]
    pub softness: f32,
}

impl Default for Mix {
    fn default() -> Self {
        Self {
            factor: 0.5,
            preserve_variance: true,
            by_height: false,
            softness: 0.1,
        }
    }
}

impl Mix {
    /// `a` blended with `b`; `b` is sampled nearest-neighbour at `a`'s size.
    #[must_use]
    pub fn apply(&self, a: &Image, b: &Image) -> Image {
        let wb = self.factor.clamp(0.0, 1.0);
        let wa = 1.0 - wb;
        let norm = if self.preserve_variance {
            (wa * wa + wb * wb).sqrt()
        } else {
            1.0
        };
        let (ma, mb) = (a.mean(), b.mean());

        Image::from_fn(a.width(), a.height(), |x, y| {
            let pb = b.get(x * b.width() / a.width(), y * b.height() / a.height());
            let pa = a.get(x, y);
            let mix = |c: usize| {
                let mean = ma[c] * wa + mb[c] * wb;
                mean + ((pa[c] - ma[c]) * wa + (pb[c] - mb[c]) * wb) / norm
            };
            let rgba: Rgba = [mix(0), mix(1), mix(2), pa[3] * wa + pb[3] * wb];
            rgba
        })
    }

    /// Per-texel weight of the second input for a height blend, row-major at the size of
    /// `a` (`width` × `height`): `1` where `b`'s height, raised by the factor, stands above
    /// `a`'s by more than [`Mix::softness`], `0` where it sits below by as much, smooth in
    /// between. Heights are about `0..=1`; factor `0` and `1` give exactly `a` and `b`.
    ///
    /// # Panics
    ///
    /// Panics if `ha` does not hold `width * height` values.
    #[must_use]
    pub fn height_weights(&self, ha: &[f32], hb: &Image, width: usize, height: usize) -> Vec<f32> {
        assert_eq!(ha.len(), width * height, "one height per texel of a");
        let soft = self.softness.max(1e-4);
        let bias = (2.0 * self.factor.clamp(0.0, 1.0) - 1.0) * (1.0 + soft);
        (0..width * height)
            .map(|i| {
                let (x, y) = (i % width, i / width);
                let b = hb.get(x * hb.width() / width, y * hb.height() / height)[0];
                smoothstep(-soft, soft, b + bias - ha[i])
            })
            .collect()
    }

    /// `a` and `b` blended texel by texel with `weights` (of `b`, row-major at `a`'s size);
    /// `b` is sampled nearest-neighbour at `a`'s size.
    #[must_use]
    pub fn blend(a: &Image, b: &Image, weights: &[f32]) -> Image {
        Image::from_fn(a.width(), a.height(), |x, y| {
            let w = weights[y * a.width() + x];
            let (pa, pb) = (
                a.get(x, y),
                b.get(x * b.width() / a.width(), y * b.height() / a.height()),
            );
            std::array::from_fn(|c| pa[c] + (pb[c] - pa[c]) * w)
        })
    }
}

/// Hermite step from `0` at `edge0` to `1` at `edge1`.
fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    //! Endpoints of the blend.

    use super::*;
    use crate::testing::photo_like;

    /// Factor 0 returns the first input, factor 1 the (resized) second.
    #[test]
    fn endpoints() {
        let (a, b) = (photo_like(16, 16, 1), photo_like(16, 16, 2));
        let close = |x: &Image, y: &Image| {
            x.pixels()
                .iter()
                .zip(y.pixels())
                .all(|(p, q)| (0..4).all(|c| (p[c] - q[c]).abs() < 1e-5))
        };
        let mix = |factor| {
            Mix {
                factor,
                ..Mix::default()
            }
            .apply(&a, &b)
        };
        assert!(close(&mix(0.0), &a));
        assert!(close(&mix(1.0), &b));
    }

    /// A height blend takes the higher surface at factor 0.5, and exactly one input at the
    /// ends.
    #[test]
    fn height_blend_takes_the_higher_surface() {
        let ha = [0.2, 0.8];
        let hb = Image::from_fn(2, 1, |_, _| [0.5, 0.5, 0.5, 1.0]);
        let weights = |factor| {
            Mix {
                factor,
                softness: 0.05,
                ..Mix::default()
            }
            .height_weights(&ha, &hb, 2, 1)
        };
        assert_eq!(weights(0.5), vec![1.0, 0.0]);
        assert_eq!(weights(0.0), vec![0.0, 0.0]);
        assert_eq!(weights(1.0), vec![1.0, 1.0]);
    }
}
