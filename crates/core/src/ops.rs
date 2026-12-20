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

pub use blend::EdgeBlend;
pub use delight::Delight;
pub use mix::Mix;
pub use offset::Offset;
pub use quilt::Quilt;
pub use seam_repair::SeamRepair;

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

    /// Run the op on its inputs.
    ///
    /// # Panics
    ///
    /// Panics if `inputs.len()` differs from [`Op::arity`], or for [`Op::Source`], which the
    /// evaluator resolves itself.
    #[must_use]
    pub fn apply(&self, inputs: &[&Image]) -> Image {
        assert_eq!(
            inputs.len(),
            self.arity(),
            "wrong number of inputs for {}",
            self.label()
        );
        match self {
            Op::Source(_) => unreachable!("sources are resolved by the evaluator"),
            Op::Offset(op) => op.apply(inputs[0]),
            Op::Delight(op) => op.apply(inputs[0]),
            Op::EdgeBlend(op) => op.apply(inputs[0]),
            Op::Quilt(op) => op.apply(inputs[0]),
            Op::SeamRepair(op) => op.apply(inputs[0]),
            Op::Mix(op) => op.apply(inputs[0], inputs[1]),
        }
    }
}
