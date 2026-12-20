//! Make photos tile for shader sampling: linear-light images, the ops that make them tile,
//! the op graph that chains them, and the project file that stores it. The seamsmith editor
//! (`seamsmith-editor`) is built on it.
//!
//! Nothing in here touches the GPU or the UI, so all of it is unit tested headless.

#![forbid(unsafe_code)]

pub mod graph;
pub mod image;
pub mod material;
pub mod maxflow;
pub mod metrics;
pub mod ops;
pub mod project;
pub mod rng;
pub mod stochastic;
#[cfg(test)]
mod testing;
pub mod texture;

pub use graph::{Evaluator, Graph, Node, NodeId, Source};
pub use image::{Image, Rgba};
pub use ops::Op;
pub use texture::{Channel, Texture};
