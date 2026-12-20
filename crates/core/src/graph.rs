//! The op graph: nodes running [`Op`]s on the outputs of other nodes, and a caching evaluator.
//!
//! The graph is a DAG in general (the node editor will build arbitrary ones). The stack UI of
//! v1 edits a single chain from a source to [`Graph::output`] through the `chain_*` methods.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::image::Image;
use crate::ops::{Op, SourceSlot};

/// Stable identifier of a node; never reused within a graph.
#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    Hash,
    PartialOrd,
    Ord,
    Serialize,
    Deserialize,
    novafile::NovaSchema,
)]
pub struct NodeId(pub u32);

/// One node: an op, the nodes feeding it, and whether it is bypassed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, novafile::NovaSchema)]
pub struct Node {
    /// This node's identifier; unique in its graph.
    pub id: NodeId,
    /// What the node computes.
    pub op: Op,
    /// Producers of the op's inputs, one per [`Op::arity`].
    #[nova(default = "[]")]
    #[serde(default)]
    pub inputs: Vec<NodeId>,
    /// Pass the first input through unchanged instead of running the op.
    #[nova(default = "false")]
    #[serde(default)]
    pub bypass: bool,
}

/// A set of nodes plus the one whose result is the document's output.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, novafile::NovaSchema)]
pub struct Graph {
    /// All nodes, in creation order.
    #[nova(default = "[]")]
    #[serde(default)]
    pub nodes: Vec<Node>,
    /// The node shown and exported as the result.
    #[serde(default)]
    pub output: Option<NodeId>,
    /// The id the next added node gets.
    #[nova(default = "0")]
    #[serde(default)]
    pub next_id: u32,
}

/// Failures of graph evaluation.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum EvalError {
    /// A node id refers to no node.
    #[error("node {0:?} does not exist")]
    MissingNode(NodeId),
    /// A source node refers past the loaded sources.
    #[error("source {0} is not loaded")]
    MissingSource(u32),
    /// A node's input count differs from its op's arity.
    #[error("node {0:?} has the wrong number of inputs")]
    Arity(NodeId),
    /// The graph loops back on itself.
    #[error("the graph contains a cycle through {0:?}")]
    Cycle(NodeId),
}

impl Graph {
    /// A graph of one source node, which is also the output.
    #[must_use]
    pub fn with_source(slot: u32) -> Self {
        let mut graph = Self::default();
        let id = graph.add(Op::Source(SourceSlot { index: slot }), Vec::new());
        graph.output = Some(id);
        graph
    }

    /// Add a node and return its id.
    pub fn add(&mut self, op: Op, inputs: Vec<NodeId>) -> NodeId {
        let id = NodeId(self.next_id);
        self.next_id += 1;
        self.nodes.push(Node {
            id,
            op,
            inputs,
            bypass: false,
        });
        id
    }

    /// The node `id`, if it exists.
    #[must_use]
    pub fn get(&self, id: NodeId) -> Option<&Node> {
        self.nodes.iter().find(|n| n.id == id)
    }

    /// The node `id`, mutable, if it exists.
    pub fn get_mut(&mut self, id: NodeId) -> Option<&mut Node> {
        self.nodes.iter_mut().find(|n| n.id == id)
    }

    /// The chain from the output back through first inputs, listed source first.
    #[must_use]
    pub fn chain(&self) -> Vec<NodeId> {
        let mut chain = Vec::new();
        let mut cursor = self.output;
        while let Some(id) = cursor {
            if chain.contains(&id) {
                break;
            }

            chain.push(id);
            cursor = self.get(id).and_then(|n| n.inputs.first().copied());
        }

        chain.reverse();
        chain
    }

    /// Insert `op` right after `after` in the chain: it takes `after`'s output, and everything
    /// that consumed `after` (including the graph output) consumes the new node instead.
    pub fn chain_insert_after(&mut self, after: NodeId, op: Op) -> NodeId {
        let id = self.add(op, vec![after]);
        self.redirect(after, id, Some(id));
        id
    }

    /// Remove `id` from the chain, wiring its consumers to its first input. Nodes without an
    /// input (sources) are kept; returns whether the node was removed.
    pub fn chain_remove(&mut self, id: NodeId) -> bool {
        let Some(upstream) = self.get(id).and_then(|n| n.inputs.first().copied()) else {
            return false;
        };

        self.redirect(id, upstream, None);
        self.nodes.retain(|n| n.id != id);
        true
    }

    /// Swap the ops (and bypass flags) of two nodes, keeping the wiring: moves a step up or
    /// down the chain.
    pub fn swap_ops(&mut self, a: NodeId, b: NodeId) {
        let (Some(ia), Some(ib)) = (self.index(a), self.index(b)) else {
            return;
        };

        let (op_a, bypass_a) = (self.nodes[ia].op.clone(), self.nodes[ia].bypass);
        self.nodes[ia].op = self.nodes[ib].op.clone();
        self.nodes[ia].bypass = self.nodes[ib].bypass;
        self.nodes[ib].op = op_a;
        self.nodes[ib].bypass = bypass_a;
    }

    /// Position of node `id` in [`Graph::nodes`].
    fn index(&self, id: NodeId) -> Option<usize> {
        self.nodes.iter().position(|n| n.id == id)
    }

    /// Point every consumer of `from` (except `skip`) and the output at `to`.
    fn redirect(&mut self, from: NodeId, to: NodeId, skip: Option<NodeId>) {
        for node in self.nodes.iter_mut().filter(|n| Some(n.id) != skip) {
            for input in &mut node.inputs {
                if *input == from {
                    *input = to;
                }
            }
        }

        if self.output == Some(from) {
            self.output = Some(to);
        }
    }
}

/// A loaded source image with an identity that changes whenever its pixels do.
#[derive(Clone, Debug)]
pub struct Source {
    /// Changes whenever the image is (re)loaded; part of every cache key downstream.
    pub revision: u64,
    /// The pixels.
    pub image: Arc<Image>,
}

/// Evaluates graph nodes, caching each node's result under a hash of everything it depends on.
#[derive(Default)]
pub struct Evaluator {
    /// Last result per node with the key it was computed under.
    cache: HashMap<NodeId, (u64, Arc<Image>)>,
}

impl Evaluator {
    /// The image node `id` produces, recomputing only nodes whose inputs or params changed.
    ///
    /// # Errors
    ///
    /// [`EvalError::MissingNode`] for dangling ids, [`EvalError::MissingSource`] for source
    /// slots past `sources`, [`EvalError::Arity`] for miswired nodes, and
    /// [`EvalError::Cycle`] if the graph loops.
    pub fn eval(
        &mut self,
        graph: &Graph,
        id: NodeId,
        sources: &[Source],
    ) -> Result<Arc<Image>, EvalError> {
        let mut visiting = Vec::new();
        self.eval_node(graph, id, sources, &mut visiting)
            .map(|(_, image)| image)
    }

    /// Recursive step of [`Evaluator::eval`]; returns the cache key along with the image.
    fn eval_node(
        &mut self,
        graph: &Graph,
        id: NodeId,
        sources: &[Source],
        visiting: &mut Vec<NodeId>,
    ) -> Result<(u64, Arc<Image>), EvalError> {
        if visiting.contains(&id) {
            return Err(EvalError::Cycle(id));
        }

        let node = graph.get(id).ok_or(EvalError::MissingNode(id))?;
        if node.inputs.len() != node.op.arity() {
            return Err(EvalError::Arity(id));
        }

        if let Op::Source(slot) = &node.op {
            let source = sources
                .get(slot.index as usize)
                .ok_or(EvalError::MissingSource(slot.index))?;
            return Ok((source.revision, Arc::clone(&source.image)));
        }

        visiting.push(id);
        let inputs = node
            .inputs
            .iter()
            .map(|&input| self.eval_node(graph, input, sources, visiting))
            .collect::<Result<Vec<_>, _>>()?;
        visiting.pop();

        let key = node_key(node, &inputs);
        if let Some((cached, image)) = self.cache.get(&id)
            && *cached == key
        {
            return Ok((key, Arc::clone(image)));
        }

        let image = run(node, &inputs);
        self.cache.insert(id, (key, Arc::clone(&image)));
        Ok((key, image))
    }
}

/// Run `node`'s op (or its bypass) on evaluated inputs.
fn run(node: &Node, inputs: &[(u64, Arc<Image>)]) -> Arc<Image> {
    if node.bypass {
        return Arc::clone(&inputs[0].1);
    }

    let images: Vec<&Image> = inputs.iter().map(|(_, image)| image.as_ref()).collect();
    Arc::new(node.op.apply(&images))
}

/// Hash of a node's op, params, bypass flag and input keys.
fn node_key(node: &Node, inputs: &[(u64, Arc<Image>)]) -> u64 {
    let mut hasher = DefaultHasher::new();
    // Debug output of the op covers every parameter, floats included, exactly.
    format!("{:?}", node.op).hash(&mut hasher);
    node.bypass.hash(&mut hasher);
    for (key, _) in inputs {
        key.hash(&mut hasher);
    }

    hasher.finish()
}

#[cfg(test)]
mod tests {
    //! Chain editing and cached evaluation.

    use super::*;
    use crate::ops::Offset;
    use crate::testing::photo_like;

    /// One 32×32 source with revision 1.
    fn sources() -> Vec<Source> {
        vec![Source {
            revision: 1,
            image: Arc::new(photo_like(32, 32, 1)),
        }]
    }

    /// Insert and remove keep the chain and output consistent.
    #[test]
    fn chain_editing() {
        let mut graph = Graph::with_source(0);
        let src = graph.output.unwrap();
        let a = graph.chain_insert_after(src, Op::Offset(Offset::default()));
        let b = graph.chain_insert_after(src, Op::Offset(Offset { x: 0.25, y: 0.0 }));
        assert_eq!(graph.chain(), vec![src, b, a]);
        assert!(graph.chain_remove(b));
        assert_eq!(graph.chain(), vec![src, a]);
        assert!(!graph.chain_remove(src));
    }

    /// Unchanged nodes come from the cache; a param change recomputes.
    #[test]
    fn caching() {
        let mut graph = Graph::with_source(0);
        let src = graph.output.unwrap();
        let a = graph.chain_insert_after(src, Op::Offset(Offset::default()));
        let mut eval = Evaluator::default();
        let first = eval.eval(&graph, a, &sources()).unwrap();
        let again = eval.eval(&graph, a, &sources()).unwrap();
        assert!(Arc::ptr_eq(&first, &again));

        graph.get_mut(a).unwrap().op = Op::Offset(Offset { x: 0.25, y: 0.5 });
        let changed = eval.eval(&graph, a, &sources()).unwrap();
        assert!(!Arc::ptr_eq(&first, &changed));
    }

    /// Bypass passes the input through.
    #[test]
    fn bypass() {
        let mut graph = Graph::with_source(0);
        let src = graph.output.unwrap();
        let a = graph.chain_insert_after(src, Op::Offset(Offset::default()));
        graph.get_mut(a).unwrap().bypass = true;
        let out = Evaluator::default().eval(&graph, a, &sources()).unwrap();
        assert_eq!(*out, *sources()[0].image);
    }
}
