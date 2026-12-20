//! Maximum flow / minimum cut on small directed graphs (Dinic's algorithm).
//!
//! Sized for graph-cut seam repair: a few thousand pixel nodes on a 4-connected grid, where
//! Dinic's blocking flows finish in a handful of phases.

use std::collections::VecDeque;

/// A flow network with a fixed node count; add edges, then call [`FlowGraph::min_cut`].
#[derive(Clone, Debug)]
pub struct FlowGraph {
    /// Outgoing edge indices of each node.
    adjacency: Vec<Vec<usize>>,
    /// All edges; edge `i ^ 1` is the reverse of edge `i`.
    edges: Vec<Edge>,
}

/// One directed edge with its remaining capacity.
#[derive(Clone, Debug)]
struct Edge {
    /// Head node.
    to: usize,
    /// Capacity left in the residual graph; never negative.
    residual: f32,
}

/// The result of a min cut: which nodes stay connected to the source.
#[derive(Clone, Debug)]
pub struct Cut {
    /// Total capacity of the cut edges, equal to the maximum flow.
    pub value: f32,
    /// `true` for nodes on the source side.
    pub source_side: Vec<bool>,
}

impl FlowGraph {
    /// A graph of `nodes` nodes and no edges.
    #[must_use]
    pub fn new(nodes: usize) -> Self {
        Self {
            adjacency: vec![Vec::new(); nodes],
            edges: Vec::new(),
        }
    }

    /// Add an edge `a -> b` of capacity `forward` and `b -> a` of capacity `backward`.
    ///
    /// # Panics
    ///
    /// Panics if a node is out of range or a capacity is negative.
    pub fn add_edge(&mut self, a: usize, b: usize, forward: f32, backward: f32) {
        assert!(
            a < self.adjacency.len() && b < self.adjacency.len(),
            "node out of range"
        );
        assert!(forward >= 0.0 && backward >= 0.0, "negative capacity");
        self.adjacency[a].push(self.edges.len());
        self.edges.push(Edge {
            to: b,
            residual: forward,
        });
        self.adjacency[b].push(self.edges.len());
        self.edges.push(Edge {
            to: a,
            residual: backward,
        });
    }

    /// Push the maximum flow from `source` to `sink` and return the minimum cut.
    ///
    /// Consumes the capacities; the graph is spent afterwards.
    ///
    /// # Panics
    ///
    /// Panics if `source` or `sink` is out of range.
    pub fn min_cut(&mut self, source: usize, sink: usize) -> Cut {
        assert!(
            source < self.adjacency.len() && sink < self.adjacency.len(),
            "node out of range"
        );
        let mut value = 0.0;
        while let Some(level) = self.levels(source, sink) {
            let mut next = vec![0; self.adjacency.len()];
            loop {
                let pushed = self.augment(source, sink, f32::INFINITY, &level, &mut next);
                if pushed <= 0.0 {
                    break;
                }

                value += pushed;
            }
        }

        Cut {
            value,
            source_side: self.reachable(source),
        }
    }

    /// BFS levels of the residual graph from `source`; `None` once `sink` is unreachable.
    fn levels(&self, source: usize, sink: usize) -> Option<Vec<u32>> {
        let level = self.bfs(source);
        (level[sink] != u32::MAX).then_some(level)
    }

    /// Residual BFS distances from `source`; `u32::MAX` marks unreachable nodes.
    fn bfs(&self, source: usize) -> Vec<u32> {
        let mut level = vec![u32::MAX; self.adjacency.len()];
        let mut queue = VecDeque::from([source]);
        level[source] = 0;
        while let Some(node) = queue.pop_front() {
            for &e in &self.adjacency[node] {
                let edge = &self.edges[e];
                if edge.residual > 0.0 && level[edge.to] == u32::MAX {
                    level[edge.to] = level[node] + 1;
                    queue.push_back(edge.to);
                }
            }
        }

        level
    }

    /// Nodes reachable from `source` in the residual graph: the source side of the min cut.
    fn reachable(&self, source: usize) -> Vec<bool> {
        self.bfs(source)
            .into_iter()
            .map(|l| l != u32::MAX)
            .collect()
    }

    /// Push up to `limit` along one level-increasing path (DFS with per-node edge cursors).
    fn augment(
        &mut self,
        node: usize,
        sink: usize,
        limit: f32,
        level: &[u32],
        next: &mut [usize],
    ) -> f32 {
        if node == sink {
            return limit;
        }

        while next[node] < self.adjacency[node].len() {
            let e = self.adjacency[node][next[node]];
            let Edge { to, residual } = self.edges[e];
            if residual > 0.0 && level[to] == level[node] + 1 {
                let pushed = self.augment(to, sink, limit.min(residual), level, next);
                if pushed > 0.0 {
                    self.edges[e].residual -= pushed;
                    self.edges[e ^ 1].residual += pushed;
                    return pushed;
                }
            }

            next[node] += 1;
        }

        0.0
    }
}

#[cfg(test)]
mod tests {
    //! Max-flow against brute-force minimum cuts.

    use super::*;
    use crate::rng::Rng;

    /// Capacity of the cut whose source side is the node set `mask` (bit i = node i).
    fn cut_value(edges: &[(usize, usize, f32)], mask: u32) -> f32 {
        let side = |i: usize| mask >> i & 1 == 1;
        edges
            .iter()
            .filter(|&&(a, b, _)| side(a) && !side(b))
            .map(|e| e.2)
            .sum()
    }

    /// Random graphs of 6 nodes: the flow equals the cheapest of all 2^4 source/sink partitions.
    #[test]
    fn matches_brute_force() {
        let mut rng = Rng::new(7);
        for _ in 0..200 {
            let n = 6;
            let mut edges = Vec::new();
            for a in 0..n {
                for b in 0..n {
                    if a != b && rng.unit() < 0.5 {
                        edges.push((a, b, (rng.unit() * 10.0).round()));
                    }
                }
            }

            let mut graph = FlowGraph::new(n);
            for &(a, b, c) in &edges {
                graph.add_edge(a, b, c, 0.0);
            }

            let cut = graph.min_cut(0, n - 1);
            // Source node 0 always in, sink node 5 always out.
            let best = (0..16u32)
                .map(|m| cut_value(&edges, (m << 1) | 1))
                .fold(f32::INFINITY, f32::min);
            assert!((cut.value - best).abs() < 1e-3, "{} vs {best}", cut.value);
            let mask = cut
                .source_side
                .iter()
                .enumerate()
                .fold(0, |m, (i, &s)| m | (u32::from(s) << i));
            assert!((cut_value(&edges, mask) - best).abs() < 1e-3);
        }
    }
}
