//! Graph-cut seam repair (after Kwatra et al. 2003, "Graphcut Textures").
//!
//! The image is half-offset so its original edges form a cross in the middle; the new outer
//! edges already match. Square patches are then laid along both arms of the cross. Each patch
//! is copied from the best-matching place in the source, and a minimum graph cut decides which
//! pixels it replaces: the strip right over the seam always, the patch border never, and in
//! between wherever the old and new pixels disagree least. Most of the photo stays untouched.
//!
//! ```mermaid
//! flowchart LR
//!     A[input] --> B[half offset]
//!     B --> C[patches along the vertical arm]
//!     C --> D[patches along the horizontal arm]
//!     D --> E[tileable output]
//! ```

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::image::{Image, Rgba, to_isize};
use crate::maxflow::FlowGraph;
use crate::metrics::rgb_distance;
use crate::ops::offset::shift;
use crate::rng::Rng;
use crate::texture::Texture;

/// Repair the wrap seams with graph-cut patches from the source.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, novafile::NovaSchema)]
#[serde(default)]
pub struct SeamRepair {
    /// Patch side in pixels; larger patches find longer, better cuts but match less exactly.
    #[nova(default = "48")]
    pub patch: u32,
    /// Half-width in pixels of the strip over the seam that every patch must replace.
    #[nova(default = "4")]
    pub band: u32,
    /// Source positions tried per patch; more is slower and matches better.
    #[nova(default = "1500")]
    pub candidates: u32,
    /// Seed of the candidate sampling.
    #[nova(default = "0")]
    pub seed: u64,
}

impl Default for SeamRepair {
    fn default() -> Self {
        Self {
            patch: 48,
            band: 4,
            candidates: 1500,
            seed: 0,
        }
    }
}

/// The seam a patch is laid over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Arm {
    /// The vertical seam between columns `w/2 - 1` and `w/2`.
    Vertical,
    /// The horizontal seam between rows `h/2 - 1` and `h/2`.
    Horizontal,
}

/// One laid patch: where it went, where it came from, and which pixels it replaced.
struct Patch {
    /// Top-left corner on the (half-offset) image; may be negative, wraps.
    origin: (isize, isize),
    /// Top-left corner of the source window.
    window: (usize, usize),
    /// Per patch pixel, row-major: whether the source pixel replaced the old one.
    replace: Vec<bool>,
}

/// Geometry shared by all patches of one run.
#[derive(Clone, Copy, Debug)]
struct Layout {
    /// Patch side in pixels; even, at least `2 * band + 4`.
    patch: usize,
    /// Half-width of the forced strip in pixels; at least 1.
    band: usize,
    /// Candidates tried per patch; at least 1.
    candidates: usize,
}

impl SeamRepair {
    /// The tileable version of `input`: half-offset, then the central cross repaired.
    #[must_use]
    pub fn apply(&self, input: &Image) -> Image {
        self.repair(input).0
    }

    /// The repair of a whole texture: patches and cuts are chosen on the colour, and every
    /// map gets the same offset, patches and cuts.
    #[must_use]
    pub fn apply_texture(&self, input: &Texture) -> Texture {
        let (color, patches) = self.repair(&input.color);
        Texture {
            maps: input
                .maps
                .iter()
                .map(|(&c, map)| (c, replay(map, &patches)))
                .collect(),
            color,
        }
    }

    /// Repair `input`, returning the result and the patches laid.
    fn repair(&self, input: &Image) -> (Image, Vec<Patch>) {
        let (w, h) = (input.width(), input.height());
        let mut out = shift(input, to_isize(w / 2), to_isize(h / 2));
        let Some(layout) = self.layout(input) else {
            return (out, Vec::new());
        };

        let mut rng = Rng::new(self.seed);
        let step = layout.patch / 2;
        let centres = (0..h)
            .step_by(step)
            .map(|y| ((w / 2, y), Arm::Vertical))
            .chain((0..w).step_by(step).map(|x| ((x, h / 2), Arm::Horizontal)));
        let patches = centres
            .map(|(centre, arm)| repair_patch(&mut out, input, centre, arm, layout, &mut rng))
            .collect();

        (out, patches)
    }

    /// The clamped patch geometry; `None` if the image is too small for any patch.
    fn layout(&self, input: &Image) -> Option<Layout> {
        let shorter = input.width().min(input.height());
        let patch = (self.patch as usize).min(shorter / 2) & !1;
        let band = (self.band as usize).min(patch.saturating_sub(4) / 2).max(1);
        (patch >= 2 * band + 4).then_some(Layout {
            patch,
            band,
            candidates: (self.candidates as usize).max(1),
        })
    }
}

/// Lay one patch centred on `centre` over `arm` of the seam cross.
fn repair_patch(
    out: &mut Image,
    source: &Image,
    centre: (usize, usize),
    arm: Arm,
    layout: Layout,
    rng: &mut Rng,
) -> Patch {
    let p = layout.patch;
    let origin = (
        to_isize(centre.0) - to_isize(p / 2),
        to_isize(centre.1) - to_isize(p / 2),
    );
    let old = Image::from_fn(p, p, |i, j| {
        out.get_wrapped(origin.0 + to_isize(i), origin.1 + to_isize(j))
    });
    let window = best_candidate(&old, source, arm, layout, rng);
    let new = Image::from_fn(p, p, |i, j| source.get(window.0 + i, window.1 + j));
    let patch = Patch {
        origin,
        window,
        replace: cut_mask(&old, &new, arm, layout),
    };
    paste(out, source, &patch);
    patch
}

/// Write the source pixels `patch` replaces into `out`, wrapped.
fn paste(out: &mut Image, source: &Image, patch: &Patch) {
    let p = patch.replace.len().isqrt();
    for j in 0..p {
        for i in 0..p {
            if patch.replace[j * p + i] {
                out.set_wrapped(
                    patch.origin.0 + to_isize(i),
                    patch.origin.1 + to_isize(j),
                    source.get(patch.window.0 + i, patch.window.1 + j),
                );
            }
        }
    }
}

/// Repeat a repair made on another image of the same size on `source`.
fn replay(source: &Image, patches: &[Patch]) -> Image {
    let (w, h) = (source.width(), source.height());
    let mut out = shift(source, to_isize(w / 2), to_isize(h / 2));
    for patch in patches {
        paste(&mut out, source, patch);
    }

    out
}

/// Whether patch pixel `(i, j)` lies in the strip over the seam that must be replaced.
///
/// The patch border is excluded: it is pinned to the old pixels, and the next patch along the
/// arm covers that spot in its own strip.
fn is_forced(i: usize, j: usize, arm: Arm, layout: Layout) -> bool {
    let p = layout.patch;
    if is_border(i, j, p) {
        return false;
    }

    let across = match arm {
        Arm::Vertical => i,
        Arm::Horizontal => j,
    };
    (p / 2 - layout.band..p / 2 + layout.band).contains(&across)
}

/// Whether `(i, j)` is on the outermost ring of a `p × p` patch.
fn is_border(i: usize, j: usize, p: usize) -> bool {
    i == 0 || j == 0 || i == p - 1 || j == p - 1
}

/// Top-left corner of the source patch that best matches `old` outside the forced strip,
/// among [`Layout::candidates`] random positions.
fn best_candidate(
    old: &Image,
    source: &Image,
    arm: Arm,
    layout: Layout,
    rng: &mut Rng,
) -> (usize, usize) {
    let p = layout.patch;
    let (max_x, max_y) = (source.width() - p + 1, source.height() - p + 1);
    let positions: Vec<(usize, usize)> = (0..layout.candidates)
        .map(|_| (rng.below(max_x), rng.below(max_y)))
        .collect();
    let context: Vec<(usize, usize, Rgba)> = (0..p * p)
        .map(|k| (k % p, k / p))
        .filter(|&(i, j)| !is_forced(i, j, arm, layout))
        .map(|(i, j)| (i, j, old.get(i, j)))
        .collect();

    positions
        .par_iter()
        .map(|&(sx, sy)| (context_error(source, sx, sy, &context), (sx, sy)))
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, pos)| pos)
        .expect("at least one candidate")
}

/// Squared colour error of the source window at `(sx, sy)` against the `context` pixels.
fn context_error(source: &Image, sx: usize, sy: usize, context: &[(usize, usize, Rgba)]) -> f32 {
    context
        .iter()
        .map(|&(i, j, o)| {
            let s = source.get(sx + i, sy + j);
            (0..3).map(|c| (s[c] - o[c]).powi(2)).sum::<f32>()
        })
        .sum()
}

/// Pins are this much stronger than any seam edge.
const PIN: f32 = 1e9;

/// Keeps the gradient-normalised cost finite in flat regions.
const FLAT: f32 = 1e-3;

/// The min-cut decision for each patch pixel: `true` where `new` replaces `old`.
fn cut_mask(old: &Image, new: &Image, arm: Arm, layout: Layout) -> Vec<bool> {
    let p = layout.patch;
    let (source, sink) = (p * p, p * p + 1);
    let mut graph = FlowGraph::new(p * p + 2);

    for j in 0..p {
        for i in 0..p {
            let node = j * p + i;
            if is_border(i, j, p) {
                graph.add_edge(source, node, PIN, 0.0);
            } else if is_forced(i, j, arm, layout) {
                graph.add_edge(node, sink, PIN, 0.0);
            }

            if i + 1 < p {
                let cost = seam_cost(old, new, (i, j), (i + 1, j));
                graph.add_edge(node, node + 1, cost, cost);
            }

            if j + 1 < p {
                let cost = seam_cost(old, new, (i, j), (i, j + 1));
                graph.add_edge(node, node + p, cost, cost);
            }
        }
    }

    let cut = graph.min_cut(source, sink);
    cut.source_side[..p * p].iter().map(|&keep| !keep).collect()
}

/// Kwatra's gradient-normalised cost of a seam between neighbours `s` and `t`: how much old and
/// new disagree there, relative to how much texture the eye has to hide the seam in.
fn seam_cost(old: &Image, new: &Image, s: (usize, usize), t: (usize, usize)) -> f32 {
    let (os, ot) = (old.get(s.0, s.1), old.get(t.0, t.1));
    let (ns, nt) = (new.get(s.0, s.1), new.get(t.0, t.1));
    let mismatch = rgb_distance(os, ns) + rgb_distance(ot, nt);
    let texture = rgb_distance(os, ot) + rgb_distance(ns, nt);
    mismatch / (texture + FLAT)
}

#[cfg(test)]
mod tests {
    //! The repaired cross no longer shows.

    use super::*;
    use crate::metrics::seam_score;
    use crate::testing::photo_like;

    /// Shifting the output back puts the repaired cross on the wrap edges, where the seam score
    /// measures it.
    #[test]
    fn repairs_the_cross() {
        let img = photo_like(128, 128, 6);
        let out = SeamRepair::default().apply(&img);
        let cross = shift(&out, 64, 64);
        let (edge, inner) = (seam_score(&out).ratio(), seam_score(&cross).ratio());
        let unrepaired = seam_score(&img).ratio();
        assert!(edge < 1.2, "edges {edge}");
        assert!(
            inner < 0.5 * unrepaired && inner < 1.6,
            "cross {inner} (unrepaired {unrepaired})"
        );
    }

    /// Maps get the colour's offset, patches and cuts.
    #[test]
    fn maps_follow_the_colour() {
        let img = photo_like(96, 96, 11);
        let mut texture = Texture::new(img.clone());
        texture.maps.insert(crate::texture::Channel::Height, img);
        let out = SeamRepair::default().apply_texture(&texture);
        assert_eq!(out.maps[&crate::texture::Channel::Height], out.color);
    }

    /// Images too small for patches come back half-offset, unharmed.
    #[test]
    fn tiny_images_survive() {
        let img = photo_like(6, 6, 1);
        assert_eq!(SeamRepair::default().apply(&img), shift(&img, 3, 3));
    }
}
