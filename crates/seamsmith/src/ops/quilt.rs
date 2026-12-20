//! Toroidal image quilting (after Efros & Freeman 2001).
//!
//! The output is a torus of `tiles × tiles` overlapping blocks copied from the source. Blocks
//! are placed in raster order. Each one is the source window that best matches the pixels
//! already placed under its footprint (randomly among the near-best), and a minimum-error
//! boundary cut through each overlap decides where the old pixels end and the new ones start.
//! Because the footprint wraps, the last column and row also match the first: the result tiles.
//!
//! ```mermaid
//! flowchart LR
//!     A[next block slot] --> B[gather placed pixels under footprint]
//!     B --> C[score source windows]
//!     C --> D[pick among near-best]
//!     D --> E[min-error cuts in each overlap]
//!     E --> F[paste]
//!     F --> A
//! ```

mod cut;

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::image::{Image, Rgba, to_f32, to_isize};
use crate::rng::Rng;
use crate::texture::Texture;

/// Re-synthesise the source as a tileable quilt of its own blocks.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, novafile::NovaSchema)]
#[serde(default)]
pub struct Quilt {
    /// Block side in pixels; should cover the texture's largest recognisable feature.
    #[nova(default = "64")]
    pub block: u32,
    /// Overlap between neighbouring blocks in pixels, at most half a block.
    #[nova(default = "16")]
    pub overlap: u32,
    /// Blocks per axis; 0 picks as many as reproduce about the source's size.
    #[nova(default = "0")]
    pub tiles: u32,
    /// Accept candidates within this relative error of the best, for variety.
    #[nova(default = "0.1")]
    pub tolerance: f32,
    /// Source positions tried per block; more is slower and matches better.
    #[nova(default = "2000")]
    pub candidates: u32,
    /// Seed of the candidate sampling and choice.
    #[nova(default = "0")]
    pub seed: u64,
}

impl Default for Quilt {
    fn default() -> Self {
        Self {
            block: 64,
            overlap: 16,
            tiles: 0,
            tolerance: 0.1,
            candidates: 2000,
            seed: 0,
        }
    }
}

/// Clamped geometry of one quilting run.
#[derive(Clone, Copy, Debug)]
struct Layout {
    /// Block side; at most the source's shorter side.
    block: usize,
    /// Overlap; `1..=block / 2`.
    overlap: usize,
    /// Distance between block origins, `block - overlap`.
    step: usize,
    /// Blocks along x.
    tiles_x: usize,
    /// Blocks along y.
    tiles_y: usize,
}

/// One placed block: where it went, where it came from, and which of its pixels it wrote.
struct Placement {
    /// Top-left corner on the canvas.
    origin: (usize, usize),
    /// Top-left corner of the source window.
    window: (usize, usize),
    /// Per block pixel, row-major: whether the block's pixel replaced the canvas's.
    take_new: Vec<bool>,
}

/// The output under construction: pixels plus which of them a block has covered yet.
struct Canvas {
    /// The quilt so far.
    image: Image,
    /// `true` for pixels some block has written.
    filled: Vec<bool>,
}

impl Quilt {
    /// The tileable quilt of `input`, `tiles × (block - overlap)` pixels per axis.
    #[must_use]
    pub fn apply(&self, input: &Image) -> Image {
        self.quilt(input).0
    }

    /// The quilt of a whole texture: blocks and cuts are chosen on the colour, and every map
    /// gets the same blocks and cuts.
    #[must_use]
    pub fn apply_texture(&self, input: &Texture) -> Texture {
        let (color, placements) = self.quilt(&input.color);
        let size = (color.width(), color.height());
        Texture {
            maps: input
                .maps
                .iter()
                .map(|(&c, map)| (c, replay(map, &placements, size)))
                .collect(),
            color,
        }
    }

    /// Quilt `input`, returning the quilt and the placements that made it.
    fn quilt(&self, input: &Image) -> (Image, Vec<Placement>) {
        let layout = self.layout(input);
        let size = (layout.tiles_x * layout.step, layout.tiles_y * layout.step);
        let mut canvas = Canvas {
            image: Image::new(size.0, size.1, [0.0; 4]),
            filled: vec![false; size.0 * size.1],
        };
        let mut rng = Rng::new(self.seed);
        let mut placements = Vec::with_capacity(layout.tiles_x * layout.tiles_y);

        for by in 0..layout.tiles_y {
            for bx in 0..layout.tiles_x {
                let origin = (bx * layout.step, by * layout.step);
                placements.push(self.place_block(&mut canvas, input, origin, layout, &mut rng));
            }
        }

        (canvas.image, placements)
    }

    /// The clamped block geometry for `input`.
    fn layout(&self, input: &Image) -> Layout {
        let shorter = input.width().min(input.height());
        let block = (self.block as usize).clamp(4, shorter.max(4)).min(shorter);
        let overlap = (self.overlap as usize).clamp(1, (block / 2).max(1));
        let step = (block - overlap).max(1);
        let auto = |side: usize| (to_f32(side) / to_f32(step)).round().max(2.0);
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "small positive counts"
        )]
        let (tiles_x, tiles_y) = if self.tiles == 0 {
            (auto(input.width()) as usize, auto(input.height()) as usize)
        } else {
            (self.tiles as usize, self.tiles as usize)
        };

        Layout {
            block,
            overlap,
            step,
            tiles_x,
            tiles_y,
        }
    }

    /// Choose, cut and paste the block whose top-left corner goes at `origin`.
    fn place_block(
        &self,
        canvas: &mut Canvas,
        source: &Image,
        origin: (usize, usize),
        layout: Layout,
        rng: &mut Rng,
    ) -> Placement {
        let b = layout.block;
        let placed = gather_placed(canvas, origin, b);
        let (sx, sy) = self.choose_window(source, &placed, b, rng);
        let new = Image::from_fn(b, b, |i, j| source.get(sx + i, sy + j));
        let old = Image::from_fn(b, b, |i, j| canvas_pixel(canvas, origin, i, j).0);
        let was_filled: Vec<bool> = (0..b * b)
            .map(|k| canvas_pixel(canvas, origin, k % b, k / b).1)
            .collect();
        let take_new = cut::take_new(&old, &new, &was_filled, layout.overlap, layout.step);
        paste(canvas, &new, &take_new, origin);
        Placement {
            origin,
            window: (sx, sy),
            take_new,
        }
    }

    /// Top-left corner of the source window to copy: random among those within
    /// [`Quilt::tolerance`] of the best match to `placed`.
    fn choose_window(
        &self,
        source: &Image,
        placed: &[(usize, usize, Rgba)],
        b: usize,
        rng: &mut Rng,
    ) -> (usize, usize) {
        let (max_x, max_y) = (source.width() - b + 1, source.height() - b + 1);
        let positions: Vec<(usize, usize)> = (0..(self.candidates as usize).max(1))
            .map(|_| (rng.below(max_x), rng.below(max_y)))
            .collect();
        if placed.is_empty() {
            return positions[0];
        }

        let errors: Vec<f32> = positions
            .par_iter()
            .map(|&(sx, sy)| window_error(source, sx, sy, placed))
            .collect();
        let best = errors.iter().copied().fold(f32::INFINITY, f32::min);
        let limit = best * (1.0 + self.tolerance.max(0.0)) + f32::EPSILON;
        let pool: Vec<usize> = (0..errors.len()).filter(|&k| errors[k] <= limit).collect();

        positions[pool[rng.below(pool.len())]]
    }
}

/// The canvas pixel under block offset `(i, j)` from `origin`, wrapped, and whether it is filled.
fn canvas_pixel(canvas: &Canvas, origin: (usize, usize), i: usize, j: usize) -> (Rgba, bool) {
    let (x, y) = canvas
        .image
        .wrap(to_isize(origin.0 + i), to_isize(origin.1 + j));
    (
        canvas.image.get(x, y),
        canvas.filled[y * canvas.image.width() + x],
    )
}

/// The already placed pixels under a `b × b` footprint at `origin`, as block offsets and colours.
fn gather_placed(canvas: &Canvas, origin: (usize, usize), b: usize) -> Vec<(usize, usize, Rgba)> {
    (0..b * b)
        .map(|k| (k % b, k / b))
        .filter_map(|(i, j)| {
            let (colour, filled) = canvas_pixel(canvas, origin, i, j);
            filled.then_some((i, j, colour))
        })
        .collect()
}

/// Squared colour error of the source window at `(sx, sy)` against the `placed` pixels.
fn window_error(source: &Image, sx: usize, sy: usize, placed: &[(usize, usize, Rgba)]) -> f32 {
    placed
        .iter()
        .map(|&(i, j, o)| {
            let s = source.get(sx + i, sy + j);
            (0..3).map(|c| (s[c] - o[c]).powi(2)).sum::<f32>()
        })
        .sum()
}

/// Build a quilt of `size` from `source` by repeating `placements` made on another image of
/// the same size.
fn replay(source: &Image, placements: &[Placement], size: (usize, usize)) -> Image {
    let mut canvas = Canvas {
        image: Image::new(size.0, size.1, [0.0; 4]),
        filled: vec![false; size.0 * size.1],
    };
    for placement in placements {
        let b = placement.take_new.len().isqrt();
        let (sx, sy) = placement.window;
        let new = Image::from_fn(b, b, |i, j| source.get(sx + i, sy + j));
        paste(&mut canvas, &new, &placement.take_new, placement.origin);
    }

    canvas.image
}

/// Write the pixels of `new` marked in `take_new` into the canvas at `origin`, wrapped.
fn paste(canvas: &mut Canvas, new: &Image, take_new: &[bool], origin: (usize, usize)) {
    let b = new.width();
    for j in 0..b {
        for i in 0..b {
            if !take_new[j * b + i] {
                continue;
            }

            let (x, y) = canvas
                .image
                .wrap(to_isize(origin.0 + i), to_isize(origin.1 + j));
            canvas.image.set(x, y, new.get(i, j));
            let w = canvas.image.width();
            canvas.filled[y * w + x] = true;
        }
    }
}

#[cfg(test)]
mod tests {
    //! Quilts tile and reproduce for a fixed seed.

    use super::*;
    use crate::metrics::seam_score;
    use crate::testing::photo_like;

    /// Small, fast settings for tests.
    fn small() -> Quilt {
        Quilt {
            block: 24,
            overlap: 6,
            tiles: 4,
            candidates: 300,
            ..Quilt::default()
        }
    }

    /// The quilt has the requested size and tiles.
    #[test]
    fn quilt_tiles() {
        let img = photo_like(96, 96, 8);
        let out = small().apply(&img);
        assert_eq!((out.width(), out.height()), (72, 72));
        let ratio = seam_score(&out).ratio();
        assert!(ratio < 1.5, "ratio {ratio}");
    }

    /// Maps get the colour's blocks and cuts: a map equal to the colour quilts identically.
    #[test]
    fn maps_follow_the_colour() {
        let img = photo_like(64, 64, 10);
        let mut texture = Texture::new(img.clone());
        texture.maps.insert(crate::texture::Channel::Height, img);
        let out = small().apply_texture(&texture);
        assert_eq!(out.maps[&crate::texture::Channel::Height], out.color);
    }

    /// Equal seeds give equal quilts.
    #[test]
    fn deterministic() {
        let img = photo_like(64, 64, 9);
        assert_eq!(small().apply(&img), small().apply(&img));
    }
}
