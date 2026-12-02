//! `NNode`.

use super::n_edge::NEdgeId;
use super::n_graph::NGraph;

/// An [`NNode`] in its [`NGraph`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct NNodeId(pub u32);

impl NNodeId {
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// `NNode`: a node of the network simplex graph.
#[derive(Clone, Debug, Default)]
pub(crate) struct NNode {
    /// Free for users.
    pub id: i32,
    /// Used by the algorithm.
    pub(crate) internal_id: usize,
    /// The element this node stands for, as an index the user interprets.
    pub origin: Option<usize>,
    /// A type name for debugging.
    pub ty: String,
    /// The layer, the result of the algorithm.
    pub layer: i32,
    pub(crate) outgoing: Vec<NEdgeId>,
    pub(crate) incoming: Vec<NEdgeId>,
    pub(crate) tree_node: bool,
    pub(crate) unknown_cutvalues: Vec<NEdgeId>,
}

impl NNode {
    /// `NNode.of()`.
    pub fn of() -> NNodeBuilder {
        NNodeBuilder {
            node: NNode::default(),
        }
    }

    /// `getOutgoingEdges()`.
    pub fn outgoing_edges(&self) -> &[NEdgeId] {
        &self.outgoing
    }

    /// `getIncomingEdges()`.
    pub fn incoming_edges(&self) -> &[NEdgeId] {
        &self.incoming
    }

    /// `getConnectedEdges()`: incoming, then outgoing edges.
    pub fn connected_edges(&self) -> Vec<NEdgeId> {
        let mut v = Vec::with_capacity(self.incoming.len() + self.outgoing.len());
        v.extend_from_slice(&self.incoming);
        v.extend_from_slice(&self.outgoing);
        v
    }

    /// `getConnectedEdges().size()`.
    pub fn degree(&self) -> usize {
        self.incoming.len() + self.outgoing.len()
    }
}

/// `NNode.NNodeBuilder`.
pub(crate) struct NNodeBuilder {
    node: NNode,
}

impl NNodeBuilder {
    pub fn id(mut self, id: i32) -> Self {
        self.node.id = id;
        self
    }
    pub fn origin(mut self, origin: usize) -> Self {
        self.node.origin = Some(origin);
        self
    }
    pub fn ty(mut self, ty: &str) -> Self {
        self.node.ty = ty.to_string();
        self
    }
    /// Adds the node to `graph`.
    pub fn create(self, graph: &mut NGraph) -> NNodeId {
        graph.node_data.push(self.node);
        let id = NNodeId(graph.node_data.len() as u32 - 1);
        graph.nodes.push(id);
        id
    }
}

/// Removes the first occurrence of `x` (`List.remove(Object)`).
pub(crate) fn remove_first<T: PartialEq>(v: &mut Vec<T>, x: &T) -> bool {
    match v.iter().position(|y| y == x) {
        Some(i) => {
            v.remove(i);
            true
        }
        None => false,
    }
}
