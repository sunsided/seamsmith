//! How visible the wrap seam of an image is when it tiles.

use crate::image::{Image, Rgba};

/// Mean neighbour differences across the wrap seams and inside the image.
///
/// A seamless texture has [`SeamScore::ratio`] near 1: crossing a tile edge changes pixels no
/// more than stepping anywhere else does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SeamScore {
    /// Mean absolute RGB difference between the last and first column and the last and first row.
    pub seam: f32,
    /// Mean absolute RGB difference between all other horizontal and vertical neighbours.
    pub interior: f32,
}

impl SeamScore {
    /// `seam / interior`; 1 means the seam is as smooth as the image itself. Flat images give 1.
    #[must_use]
    pub fn ratio(&self) -> f32 {
        if self.interior <= f32::EPSILON {
            if self.seam <= f32::EPSILON {
                1.0
            } else {
                f32::INFINITY
            }
        } else {
            self.seam / self.interior
        }
    }
}

/// Score how visible the wrap seams of `img` are.
#[must_use]
pub fn seam_score(img: &Image) -> SeamScore {
    let (w, h) = (img.width(), img.height());
    let mut seam = Mean::default();
    let mut interior = Mean::default();
    for y in 0..h {
        for x in 0..w {
            let p = img.get(x, y);
            let right = img.get((x + 1) % w, y);
            let down = img.get(x, (y + 1) % h);
            (if x + 1 == w { &mut seam } else { &mut interior }).add(rgb_distance(p, right));
            (if y + 1 == h { &mut seam } else { &mut interior }).add(rgb_distance(p, down));
        }
    }

    SeamScore {
        seam: seam.value(),
        interior: interior.value(),
    }
}

/// Sum of absolute differences of the colour channels; alpha is ignored.
#[must_use]
pub fn rgb_distance(a: Rgba, b: Rgba) -> f32 {
    (a[0] - b[0]).abs() + (a[1] - b[1]).abs() + (a[2] - b[2]).abs()
}

/// Running mean of `f32` samples in `f64`.
#[derive(Default)]
struct Mean {
    /// Sum of all samples so far.
    sum: f64,
    /// Number of samples so far.
    count: u64,
}

impl Mean {
    /// Add one sample.
    fn add(&mut self, v: f32) {
        self.sum += f64::from(v);
        self.count += 1;
    }

    /// The mean, 0 without samples.
    fn value(&self) -> f32 {
        if self.count == 0 {
            return 0.0;
        }

        #[expect(
            clippy::cast_precision_loss,
            clippy::cast_possible_truncation,
            reason = "a mean of f32 samples over at most 2^52 of them"
        )]
        let m = (self.sum / self.count as f64) as f32;
        m
    }
}

#[cfg(test)]
mod tests {
    //! Seam scores of obviously seamless and obviously seamed images.

    use super::*;
    use crate::image::to_f32;

    /// A sine with an integer number of periods tiles perfectly.
    #[test]
    fn periodic_image_scores_near_one() {
        let img = Image::from_fn(64, 64, |x, y| {
            let v = 0.5 + 0.5 * (to_f32(x + y) * std::f32::consts::TAU / 16.0).sin();
            [v, v, v, 1.0]
        });
        let ratio = seam_score(&img).ratio();
        assert!((ratio - 1.0).abs() < 0.05, "ratio {ratio}");
    }

    /// A ramp jumps from 1 back to 0 at the seam.
    #[test]
    fn ramp_scores_high() {
        let img = Image::from_fn(64, 64, |x, _| {
            let v = to_f32(x) / 63.0;
            [v, v, v, 1.0]
        });
        assert!(seam_score(&img).ratio() > 10.0);
    }
}
