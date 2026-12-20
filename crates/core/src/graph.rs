//! The op graph: nodes running [`Op`]s on the outputs of other nodes, and a caching evaluator.
//!
//! The graph is a DAG. The node editor edits it freely ([`Graph::connect`],
//! [`Graph::disconnect`], [`Graph::remove`]); the step stack edits the single chain from
//! [`Graph::output`] back through first inputs with the `chain_*` methods.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::ops::{Op, SourceSlot};
use crate::texture::Texture;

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
    /// Producers of the op's inputs, one slot per [`Op::arity`]; `None` is unconnected.
    #[nova(default = "[]")]
    #[serde(default)]
    pub inputs: Vec<Option<NodeId>>,
    /// Pass the first input through unchanged instead of running the op.
    #[nova(default = "false")]
    #[serde(default)]
    pub bypass: bool,
    /// Where the node editor shows the node, in its canvas units; `None` until placed.
    #[serde(default)]
    pub position: Option<[f32; 2]>,
}

impl Node {
    /// The producer of the first input, if connected.
    #[must_use]
    pub fn first_input(&self) -> Option<NodeId> {
        self.inputs.first().copied().flatten()
    }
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
    /// An input slot of the node is not connected.
    #[error("{0} has an unconnected input")]
    Unconnected(&'static str),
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

    /// Add a node fed by `inputs` and return its id. Missing trailing slots are padded with
    /// `None` up to the op's arity.
    pub fn add(&mut self, op: Op, inputs: Vec<NodeId>) -> NodeId {
        let id = NodeId(self.next_id);
        self.next_id += 1;
        let mut slots: Vec<Option<NodeId>> = inputs.into_iter().map(Some).collect();
        slots.resize(op.arity().max(slots.len()), None);
        self.nodes.push(Node {
            id,
            op,
            inputs: slots,
            bypass: false,
            position: None,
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

    /// Feed input `slot` of `to` from `from`. Refused (returning `false`) for unknown nodes or
    /// slots, and when it would close a cycle.
    pub fn connect(&mut self, from: NodeId, to: NodeId, slot: usize) -> bool {
        if self.get(from).is_none() || self.depends_on(from, to) {
            return false;
        }

        let Some(input) = self.get_mut(to).and_then(|n| n.inputs.get_mut(slot)) else {
            return false;
        };

        *input = Some(from);
        true
    }

    /// Leave input `slot` of `to` unconnected.
    pub fn disconnect(&mut self, to: NodeId, slot: usize) {
        if let Some(input) = self.get_mut(to).and_then(|n| n.inputs.get_mut(slot)) {
            *input = None;
        }
    }

    /// Delete node `id`, unwiring every input it fed. If it was the output, its first input
    /// becomes the output.
    pub fn remove(&mut self, id: NodeId) {
        let upstream = self.get(id).and_then(Node::first_input);
        self.nodes.retain(|n| n.id != id);
        for input in self.nodes.iter_mut().flat_map(|n| n.inputs.iter_mut()) {
            if *input == Some(id) {
                *input = None;
            }
        }

        if self.output == Some(id) {
            self.output = upstream;
        }
    }

    /// Whether `node` (transitively) reads from `ancestor`, or is it.
    #[must_use]
    pub fn depends_on(&self, node: NodeId, ancestor: NodeId) -> bool {
        let mut stack = vec![node];
        let mut seen = Vec::new();
        while let Some(id) = stack.pop() {
            if id == ancestor {
                return true;
            }

            if seen.contains(&id) {
                continue;
            }

            seen.push(id);
            stack.extend(
                self.get(id)
                    .into_iter()
                    .flat_map(|n| n.inputs.iter().flatten()),
            );
        }

        false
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
            cursor = self.get(id).and_then(Node::first_input);
        }

        chain.reverse();
        chain
    }

    /// Insert `op` right after `after`: it takes `after`'s output in its first slot, and
    /// everything that consumed `after` (including the graph output) consumes the new node.
    pub fn chain_insert_after(&mut self, after: NodeId, op: Op) -> NodeId {
        let id = self.add(op, vec![after]);
        self.redirect(after, id, Some(id));
        id
    }

    /// Remove `id` from the chain, wiring its consumers to its first input. Nodes without a
    /// connected first input (sources) are kept; returns whether the node was removed.
    pub fn chain_remove(&mut self, id: NodeId) -> bool {
        let Some(upstream) = self.get(id).and_then(Node::first_input) else {
            return false;
        };

        self.redirect(id, upstream, None);
        self.nodes.retain(|n| n.id != id);
        for input in self.nodes.iter_mut().flat_map(|n| n.inputs.iter_mut()) {
            if *input == Some(id) {
                *input = None;
            }
        }

        true
    }

    /// Swap the ops (and bypass flags) of two nodes of equal arity, keeping the wiring: moves
    /// a step up or down the chain. Returns whether they were swapped.
    pub fn swap_ops(&mut self, a: NodeId, b: NodeId) -> bool {
        let (Some(ia), Some(ib)) = (self.index(a), self.index(b)) else {
            return false;
        };

        if self.nodes[ia].op.arity() != self.nodes[ib].op.arity() {
            return false;
        }

        let (op_a, bypass_a) = (self.nodes[ia].op.clone(), self.nodes[ia].bypass);
        self.nodes[ia].op = self.nodes[ib].op.clone();
        self.nodes[ia].bypass = self.nodes[ib].bypass;
        self.nodes[ib].op = op_a;
        self.nodes[ib].bypass = bypass_a;
        true
    }

    /// Position of node `id` in [`Graph::nodes`].
    fn index(&self, id: NodeId) -> Option<usize> {
        self.nodes.iter().position(|n| n.id == id)
    }

    /// Point every consumer of `from` (except `skip`) and the output at `to`.
    fn redirect(&mut self, from: NodeId, to: NodeId, skip: Option<NodeId>) {
        for node in self.nodes.iter_mut().filter(|n| Some(n.id) != skip) {
            for input in &mut node.inputs {
                if *input == Some(from) {
                    *input = Some(to);
                }
            }
        }

        if self.output == Some(from) {
            self.output = Some(to);
        }
    }
}

/// A loaded source texture with an identity that changes whenever its pixels do.
#[derive(Clone, Debug)]
pub struct Source {
    /// Changes whenever the texture is (re)loaded; part of every cache key downstream.
    pub revision: u64,
    /// The colour and its maps.
    pub texture: Arc<Texture>,
}

/// Evaluates graph nodes, caching each node's result under a hash of everything it depends on.
#[derive(Default)]
pub struct Evaluator {
    /// Last result per node with the key it was computed under.
    cache: HashMap<NodeId, (u64, Arc<Texture>)>,
}

impl Evaluator {
    /// The texture node `id` produces, recomputing only nodes whose inputs or params changed.
    ///
    /// # Errors
    ///
    /// [`EvalError::MissingNode`] for dangling ids, [`EvalError::MissingSource`] for source
    /// slots past `sources`, [`EvalError::Arity`] for miswired nodes,
    /// [`EvalError::Unconnected`] for open input slots, and [`EvalError::Cycle`] if the graph
    /// loops.
    pub fn eval(
        &mut self,
        graph: &Graph,
        id: NodeId,
        sources: &[Source],
    ) -> Result<Arc<Texture>, EvalError> {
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
    ) -> Result<(u64, Arc<Texture>), EvalError> {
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
            return Ok((source.revision, Arc::clone(&source.texture)));
        }

        visiting.push(id);
        let inputs = self.eval_inputs(graph, node, sources, visiting)?;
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

    /// Evaluate the inputs `node` needs: only the first when bypassed.
    fn eval_inputs(
        &mut self,
        graph: &Graph,
        node: &Node,
        sources: &[Source],
        visiting: &mut Vec<NodeId>,
    ) -> Result<Vec<(u64, Arc<Texture>)>, EvalError> {
        let needed = if node.bypass { 1 } else { node.inputs.len() };
        node.inputs
            .iter()
            .take(needed)
            .map(|input| {
                let input = input.ok_or(EvalError::Unconnected(node.op.label()))?;
                self.eval_node(graph, input, sources, visiting)
            })
            .collect()
    }
}

/// Run `node`'s op (or its bypass) on evaluated inputs.
fn run(node: &Node, inputs: &[(u64, Arc<Texture>)]) -> Arc<Texture> {
    if node.bypass {
        return Arc::clone(&inputs[0].1);
    }

    let textures: Vec<&Texture> = inputs.iter().map(|(_, t)| t.as_ref()).collect();
    Arc::new(node.op.apply(&textures))
}

/// Hash of a node's op, params, bypass flag and input keys.
fn node_key(node: &Node, inputs: &[(u64, Arc<Texture>)]) -> u64 {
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
    //! Chain editing, free editing and cached evaluation.

    use super::*;
    use crate::ops::{Mix, Offset};
    use crate::testing::photo_like;

    /// One 32×32 source with revision 1.
    fn sources() -> Vec<Source> {
        vec![Source {
            revision: 1,
            texture: Arc::new(Texture::new(photo_like(32, 32, 1))),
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

    /// Connections that would loop are refused; removal unwires consumers.
    #[test]
    fn free_editing() {
        let mut graph = Graph::with_source(0);
        let src = graph.output.unwrap();
        let a = graph.add(Op::Offset(Offset::default()), vec![src]);
        let mix = graph.add(Op::Mix(Mix::default()), vec![src]);
        assert!(graph.connect(a, mix, 1));
        assert!(!graph.connect(mix, a, 0), "cycle");
        assert!(!graph.connect(a, mix, 2), "no such slot");

        graph.output = Some(mix);
        graph.remove(a);
        assert_eq!(graph.get(mix).unwrap().inputs, vec![Some(src), None]);
        let err = Evaluator::default().eval(&graph, mix, &sources());
        assert_eq!(err, Err(EvalError::Unconnected("Mix")));

        graph.remove(mix);
        assert_eq!(graph.output, Some(src));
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

    /// Bypass passes the first input through, even with other slots open.
    #[test]
    fn bypass() {
        let mut graph = Graph::with_source(0);
        let src = graph.output.unwrap();
        let a = graph.chain_insert_after(src, Op::Mix(Mix::default()));
        graph.get_mut(a).unwrap().bypass = true;
        let out = Evaluator::default().eval(&graph, a, &sources()).unwrap();
        assert_eq!(*out, *sources()[0].texture);
    }
}
