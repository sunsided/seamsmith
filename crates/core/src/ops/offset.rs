//! Wrap-around shift: the classic first step of making a photo tile.
//!
//! Shifting by half the size moves the original edges into a cross through the middle, where
//! later ops can repair them; the new edges were neighbours in the photo, so they already match.

use serde::{Deserialize, Serialize};

use crate::image::{Image, to_f32, to_isize};

/// Shift the image on the torus by a fraction of its size.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, novafile::NovaSchema)]
#[serde(default)]
pub struct Offset {
    /// Horizontal shift as a fraction of the width; `0.5` moves the vertical seam to the middle.
    #[nova(default = "0.5")]
    pub x: f32,
    /// Vertical shift as a fraction of the height.
    #[nova(default = "0.5")]
    pub y: f32,
}

impl Default for Offset {
    fn default() -> Self {
        Self { x: 0.5, y: 0.5 }
    }
}

impl Offset {
    /// The shifted copy of `input`.
    #[must_use]
    pub fn apply(&self, input: &Image) -> Image {
        shift(
            input,
            fraction_to_pixels(self.x, input.width()),
            fraction_to_pixels(self.y, input.height()),
        )
    }
}

/// `input` shifted by `(dx, dy)` pixels on the torus: the output pixel at `(x, y)` is the input
/// pixel at `(x - dx, y - dy)`.
#[must_use]
pub fn shift(input: &Image, dx: isize, dy: isize) -> Image {
    Image::from_fn(input.width(), input.height(), |x, y| {
        input.get_wrapped(to_isize(x) - dx, to_isize(y) - dy)
    })
}

/// `fraction` of `size`, rounded to whole pixels.
fn fraction_to_pixels(fraction: f32, size: usize) -> isize {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "fractions of an image size fit isize"
    )]
    let px = (fraction * to_f32(size)).round() as isize;
    px
}

#[cfg(test)]
mod tests {
    //! Periodicity of the half offset.

    use super::*;
    use crate::metrics::seam_score;
    use crate::testing::photo_like;

    /// Two half offsets of an even-sized image give the original back.
    #[test]
    fn double_half_offset_is_identity() {
        let img = photo_like(64, 48, 1);
        let op = Offset::default();
        assert_eq!(op.apply(&op.apply(&img)), img);
    }

    /// The new edges were neighbours in the photo, so the wrap seam disappears.
    #[test]
    fn half_offset_moves_the_seam_inside() {
        let img = photo_like(64, 64, 2);
        assert!(seam_score(&img).ratio() > 1.5);
        assert!(seam_score(&Offset::default().apply(&img)).ratio() < 1.2);
    }
}
