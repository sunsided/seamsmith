//! Blend two images: the first input's size wins, the second is stretched to fit.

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
}

impl Default for Mix {
    fn default() -> Self {
        Self {
            factor: 0.5,
            preserve_variance: true,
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
}
