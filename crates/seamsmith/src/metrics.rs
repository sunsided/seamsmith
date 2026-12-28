//! How visible the wrap seam of an image is when it tiles.

use rayon::prelude::*;

use crate::image::{Image, Rgba};
use crate::texture::{Channel, Texture};

/// A pair of opposite edges that meet when the image tiles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edges {
    /// The last column meets the first.
    LeftRight,
    /// The last row meets the first.
    TopBottom,
}

impl Edges {
    /// Short human-readable name.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::LeftRight => "left/right",
            Self::TopBottom => "top/bottom",
        }
    }
}

/// Mean neighbour differences across one wrap seam and, in the same direction, inside the
/// image.
///
/// A seamless texture has [`SeamScore::ratio`] near 1: crossing a tile edge changes pixels no
/// more than stepping anywhere else does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SeamScore {
    /// The edges scored.
    pub edges: Edges,
    /// Mean absolute RGB difference across the wrap seam.
    pub seam: f32,
    /// Mean absolute RGB difference between all other neighbours in the same direction.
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

/// RGB difference that counts as noise in a material map: five 8-bit levels per channel.
///
/// Shipped maps are often smooth JPEGs whose wrap edge steps by a few levels, which is a large
/// ratio but not a visible seam.
const MAP_NOISE: f32 = 3.0 * 5.0 / 255.0;

/// The seams of a texture: its colour's, and the worst among its maps.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextureSeams {
    /// Score of the colour.
    pub color: SeamScore,
    /// The map with the most visible seam; `None` if the texture has no maps.
    pub worst_map: Option<MapSeam>,
}

/// The seam of one material map.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MapSeam {
    /// The map.
    pub channel: Channel,
    /// Its score.
    pub score: SeamScore,
}

impl MapSeam {
    /// Like [`SeamScore::ratio`], but differences within a few 8-bit levels count as noise.
    #[must_use]
    pub fn ratio(&self) -> f32 {
        (self.score.seam + MAP_NOISE) / (self.score.interior + MAP_NOISE)
    }
}

/// Score the more visible of the two wrap seams of `img`.
///
/// The directions are kept apart so a clean seam cannot hide a bad one, and so a directional
/// texture (bark, planks) is compared with its own steps across the seam.
#[must_use]
pub fn seam_score(img: &Image) -> SeamScore {
    let (w, h) = (img.width(), img.height());
    let mut across = [Mean::default(), Mean::default()];
    let mut down = [Mean::default(), Mean::default()];
    for y in 0..h {
        for x in 0..w {
            let p = img.get(x, y);
            let right = img.get((x + 1) % w, y);
            let below = img.get(x, (y + 1) % h);
            across[usize::from(x + 1 == w)].add(rgb_distance(p, right));
            down[usize::from(y + 1 == h)].add(rgb_distance(p, below));
        }
    }

    let score = |edges, [interior, seam]: [Mean; 2]| SeamScore {
        edges,
        seam: seam.value(),
        interior: interior.value(),
    };
    let left_right = score(Edges::LeftRight, across);
    let top_bottom = score(Edges::TopBottom, down);
    if top_bottom.ratio() > left_right.ratio() {
        top_bottom
    } else {
        left_right
    }
}

/// Score `texture`'s colour and find its worst map: a clean colour can still come with a normal
/// or height map that breaks at the edge.
#[must_use]
pub fn texture_seams(texture: &Texture) -> TextureSeams {
    let worst_map = texture
        .maps
        .par_iter()
        .map(|(&channel, map)| MapSeam {
            channel,
            score: seam_score(map),
        })
        .max_by(|a, b| a.ratio().total_cmp(&b.ratio()));

    TextureSeams {
        color: seam_score(&texture.color),
        worst_map,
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

    /// A seam on one pair of edges is reported in full, not averaged with the clean pair.
    #[test]
    fn one_bad_axis_is_not_diluted() {
        let img = Image::from_fn(64, 64, |x, y| {
            let wave = (to_f32(x) * std::f32::consts::TAU / 16.0).sin();
            let v = 0.3 + 0.2 * wave + 0.4 * to_f32(y) / 63.0;
            [v, v, v, 1.0]
        });
        let score = seam_score(&img);
        assert_eq!(score.edges, Edges::TopBottom);
        assert!((score.ratio() - 63.0).abs() < 0.5, "{}", score.ratio());
    }

    /// A seam in a map is found although the colour tiles.
    #[test]
    fn seam_in_a_map_is_found() {
        let mut texture = Texture::new(Image::new(32, 32, [0.5; 4]));
        assert_eq!(texture_seams(&texture).worst_map, None);

        let ramp = Image::from_fn(32, 32, |x, _| [to_f32(x) / 31.0; 4]);
        texture.maps.insert(Channel::Height, ramp);
        texture
            .maps
            .insert(Channel::Roughness, Image::new(32, 32, [0.5; 4]));
        let seams = texture_seams(&texture);
        assert!((seams.color.ratio() - 1.0).abs() < 1e-6);

        let worst = seams.worst_map.expect("has maps");
        assert_eq!(worst.channel, Channel::Height);
        assert_eq!(worst.score.edges, Edges::LeftRight);
        assert!(worst.ratio() > 5.0, "{}", worst.ratio());
    }

    /// A step of one 8-bit level in an otherwise flat map is noise, not a seam.
    #[test]
    fn faint_map_step_is_noise() {
        let mut texture = Texture::new(Image::new(32, 32, [0.5; 4]));
        let step = Image::from_fn(32, 32, |x, _| {
            [if x == 0 { 0.5 } else { 0.5 + 1.0 / 255.0 }; 4]
        });
        texture.maps.insert(Channel::Metallic, step);
        let worst = texture_seams(&texture).worst_map.expect("has maps");
        assert!(worst.ratio() < 1.25, "{}", worst.ratio());
    }
}
