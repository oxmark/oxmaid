//! `NEdge`.

use super::n_graph::NGraph;
use super::n_node::NNodeId;

/// An [`NEdge`] in its [`NGraph`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct NEdgeId(pub u32);

impl NEdgeId {
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// `NEdge`: an edge of the network simplex graph.
#[derive(Clone, Debug)]
pub(crate) struct NEdge {
    /// Used by the algorithm.
    pub(crate) internal_id: usize,
    pub source: NNodeId,
    pub target: NNodeId,
    pub weight: f64,
    /// The minimal length of the edge.
    pub delta: i32,
    pub(crate) tree_edge: bool,
}

impl NEdge {
    /// `NEdge.of()`.
    pub fn of() -> NEdgeBuilder {
        NEdgeBuilder::default()
    }

    /// `getOther(node)`.
    pub fn other(&self, some: NNodeId) -> NNodeId {
        if some == self.source {
            self.target
        } else if some == self.target {
            self.source
        } else {
            panic!("Node {some:?} not part of edge {self:?}")
        }
    }
}

/// `NEdge.NEdgeBuilder`.
#[derive(Default)]
pub(crate) struct NEdgeBuilder {
    weight: f64,
    delta: Option<i32>,
    source: Option<NNodeId>,
    target: Option<NNodeId>,
}

impl NEdgeBuilder {
    pub fn weight(mut self, weight: f64) -> Self {
        self.weight = weight;
        self
    }
    pub fn delta(mut self, delta: i32) -> Self {
        self.delta = Some(delta);
        self
    }
    pub fn source(mut self, source: NNodeId) -> Self {
        self.source = Some(source);
        self
    }
    pub fn target(mut self, target: NNodeId) -> Self {
        self.target = Some(target);
        self
    }
    /// Creates the edge and connects it to its source and target.
    pub fn create(self, g: &mut NGraph) -> NEdgeId {
        let (Some(source), Some(target)) = (self.source, self.target) else {
            panic!("NEdge must have a source and target NNode specified.");
        };
        assert!(
            source != target,
            "Network simplex does not support self-loops"
        );
        g.edge_data.push(NEdge {
            internal_id: 0,
            source,
            target,
            weight: self.weight,
            delta: self.delta.unwrap_or(1),
            tree_edge: false,
        });
        let e = NEdgeId(g.edge_data.len() as u32 - 1);
        g[source].outgoing.push(e);
        g[target].incoming.push(e);
        e
    }
}
