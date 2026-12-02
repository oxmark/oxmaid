//! `NEdge`.

use super::n_graph::NGraph;
use super::n_node::{remove_first, NNodeId};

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
    /// Free for users.
    pub id: i32,
    /// Used by the algorithm.
    pub(crate) internal_id: usize,
    /// The element this edge stands for, as an index the user interprets.
    pub origin: Option<usize>,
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

/// `NEdge.reverse()`.
pub(crate) fn reverse(g: &mut NGraph, e: NEdgeId) {
    let edge = &mut g[e];
    std::mem::swap(&mut edge.source, &mut edge.target);
    let (source, target) = (edge.source, edge.target);
    remove_first(&mut g[target].outgoing, &e);
    g[target].incoming.push(e);
    remove_first(&mut g[source].incoming, &e);
    g[source].outgoing.push(e);
}

/// `NEdge.NEdgeBuilder`.
#[derive(Default)]
pub(crate) struct NEdgeBuilder {
    id: i32,
    origin: Option<usize>,
    weight: f64,
    delta: Option<i32>,
    source: Option<NNodeId>,
    target: Option<NNodeId>,
}

impl NEdgeBuilder {
    pub fn id(mut self, id: i32) -> Self {
        self.id = id;
        self
    }
    pub fn origin(mut self, origin: usize) -> Self {
        self.origin = Some(origin);
        self
    }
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
            id: self.id,
            internal_id: 0,
            origin: self.origin,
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
