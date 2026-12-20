//! The image operations a graph node can run, with their parameters.
//!
//! Every op is a pure function of its input images and parameters, so the
//! [`Evaluator`](crate::Evaluator) can cache results by a hash of both.

pub mod blend;
pub mod delight;
pub mod mix;
pub mod offset;
pub mod quilt;
pub mod seam_repair;

use serde::{Deserialize, Serialize};

use crate::image::Image;
use crate::texture::{Channel, Texture, renormalize_normals};

pub use blend::EdgeBlend;
pub use delight::Delight;
pub use mix::Mix;
pub use offset::Offset;
pub use quilt::Quilt;
pub use seam_repair::SeamRepair;

/// [`EdgeBlend`] on a texture: maps blend with the same weights but plainly, since keeping
/// variance makes no sense for data, and normals are brought back to unit length.
fn edge_blend(op: &EdgeBlend, input: &Texture) -> Texture {
    let plain = EdgeBlend {
        preserve_variance: false,
        ..op.clone()
    };
    Texture {
        color: op.apply(&input.color),
        maps: input
            .maps
            .iter()
            .map(|(&c, map)| (c, fix_normals(c, plain.apply(map))))
            .collect(),
    }
}

/// [`Mix`] on textures: the maps both inputs have mix plainly (normals renormalised); a map
/// only one has is dropped, so it is derived from the mixed colour instead.
fn mix(op: &Mix, a: &Texture, b: &Texture) -> Texture {
    if op.by_height {
        return height_mix(op, a, b);
    }

    let plain = Mix {
        preserve_variance: false,
        ..op.clone()
    };
    Texture {
        color: op.apply(&a.color, &b.color),
        maps: a
            .maps
            .iter()
            .filter_map(|(&c, am)| Some((c, fix_normals(c, plain.apply(am, b.maps.get(&c)?)))))
            .collect(),
    }
}

/// [`Mix`] by height: every map follows the colour's per-texel weights, so the surface
/// that wins in colour also wins in relief, roughness and occlusion. Maps only `a` has keep
/// `a`'s values where `b` is missing them.
fn height_mix(op: &Mix, a: &Texture, b: &Texture) -> Texture {
    let (w, h) = (a.color.width(), a.color.height());
    let weights = op.height_weights(&surface_height(a), &height_image(b), w, h);
    Texture {
        color: Mix::blend(&a.color, &b.color, &weights),
        maps: a
            .maps
            .iter()
            .map(|(&c, am)| {
                let blended = b
                    .maps
                    .get(&c)
                    .map_or_else(|| am.clone(), |bm| Mix::blend(am, bm, &weights));
                (c, fix_normals(c, blended))
            })
            .collect(),
    }
}

/// The texture's height per texel, row-major: its height map, else the colour's luminance.
fn surface_height(t: &Texture) -> Vec<f32> {
    height_image(t).pixels().iter().map(|p| p[0]).collect()
}

/// The texture's height as an image with the height in red: its height map, else the
/// colour's Rec. 709 luminance.
fn height_image(t: &Texture) -> Image {
    t.maps.get(&Channel::Height).cloned().unwrap_or_else(|| {
        let c = &t.color;
        Image::from_fn(c.width(), c.height(), |x, y| {
            let p = c.get(x, y);
            let l = 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2];
            [l, l, l, 1.0]
        })
    })
}

/// Renormalise `map` if it is a normal map.
fn fix_normals(channel: Channel, map: Image) -> Image {
    if channel == Channel::Normal {
        renormalize_normals(&map)
    } else {
        map
    }
}

/// Which of the project's source images an [`Op::Source`] node outputs.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, novafile::NovaSchema)]
#[serde(default)]
pub struct SourceSlot {
    /// Index into the project's source list.
    #[nova(default = "0")]
    pub index: u32,
}

/// One node's operation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, novafile::NovaSchema)]
pub enum Op {
    /// A loaded source image; no inputs.
    Source(SourceSlot),
    /// Wrap-around shift.
    Offset(Offset),
    /// Large-scale lighting removal.
    Delight(Delight),
    /// Border cross-fade with the half-offset copy.
    EdgeBlend(EdgeBlend),
    /// Toroidal image quilting.
    Quilt(Quilt),
    /// Graph-cut repair of the wrap seams.
    SeamRepair(SeamRepair),
    /// Weighted blend of two inputs.
    Mix(Mix),
}

impl Op {
    /// One default-configured op of every kind that takes an input, in menu order.
    #[must_use]
    pub fn catalogue() -> Vec<Op> {
        vec![
            Op::Delight(Delight::default()),
            Op::Offset(Offset::default()),
            Op::EdgeBlend(EdgeBlend::default()),
            Op::SeamRepair(SeamRepair::default()),
            Op::Quilt(Quilt::default()),
            Op::Mix(Mix::default()),
        ]
    }

    /// The [`Op::catalogue`] entries with exactly one input: those the step stack can insert.
    #[must_use]
    pub fn chainable() -> Vec<Op> {
        Self::catalogue()
            .into_iter()
            .filter(|op| op.arity() == 1)
            .collect()
    }

    /// Human-readable name of the op kind.
    #[must_use]
    pub fn label(&self) -> &'static str {
        match self {
            Op::Source(_) => "Source",
            Op::Offset(_) => "Offset",
            Op::Delight(_) => "Delight",
            Op::EdgeBlend(_) => "Edge blend",
            Op::Quilt(_) => "Quilt",
            Op::SeamRepair(_) => "Graph-cut seams",
            Op::Mix(_) => "Mix",
        }
    }

    /// One-line description for tooltips.
    #[must_use]
    pub fn description(&self) -> &'static str {
        match self {
            Op::Source(_) => "A loaded image.",
            Op::Offset(_) => "Shift on the torus; moves the seams into the middle.",
            Op::Delight(_) => {
                "Divide out low-frequency lighting so tiles don't form a brightness grid."
            }
            Op::EdgeBlend(_) => {
                "Cross-fade the borders with the half-offset copy. Fast, softens detail at the edges."
            }
            Op::Quilt(_) => {
                "Re-synthesise from overlapping source blocks with min-error cuts. Breaks up repetition."
            }
            Op::SeamRepair(_) => {
                "Patch the offset seams with graph cuts. Keeps most of the photo intact."
            }
            Op::Mix(_) => "Blend two inputs; the second is stretched to the first's size.",
        }
    }

    /// Number of input images the op takes.
    #[must_use]
    pub fn arity(&self) -> usize {
        match self {
            Op::Source(_) => 0,
            Op::Mix(_) => 2,
            _ => 1,
        }
    }

    /// Run the op on its input textures. Ops that move pixels move every map the same way;
    /// [`Op::Delight`] changes only the colour.
    ///
    /// # Panics
    ///
    /// Panics if `inputs.len()` differs from [`Op::arity`], or for [`Op::Source`], which the
    /// evaluator resolves itself.
    #[must_use]
    pub fn apply(&self, inputs: &[&Texture]) -> Texture {
        assert_eq!(
            inputs.len(),
            self.arity(),
            "wrong number of inputs for {}",
            self.label()
        );
        match self {
            Op::Source(_) => unreachable!("sources are resolved by the evaluator"),
            Op::Offset(op) => inputs[0].map_each(|img| op.apply(img)),
            Op::Delight(op) => inputs[0].with_color(op.apply(&inputs[0].color)),
            Op::EdgeBlend(op) => edge_blend(op, inputs[0]),
            Op::Quilt(op) => op.apply_texture(inputs[0]),
            Op::SeamRepair(op) => op.apply_texture(inputs[0]),
            Op::Mix(op) => mix(op, inputs[0], inputs[1]),
        }
    }
}
