//! `NGraph`.

use std::ops::{Index, IndexMut};

use super::n_edge::{NEdge, NEdgeId};
use super::n_node::{NNode, NNodeId};

/// `NGraph`: the nodes of the graph, plus the storage of all nodes and edges
/// ever created for it.
#[derive(Clone, Debug, Default)]
pub(crate) struct NGraph {
    /// The graph's nodes (`NGraph.nodes`), in order.
    pub nodes: Vec<NNodeId>,
    pub(crate) node_data: Vec<NNode>,
    pub(crate) edge_data: Vec<NEdge>,
}

impl Index<NNodeId> for NGraph {
    type Output = NNode;
    fn index(&self, i: NNodeId) -> &NNode {
        &self.node_data[i.index()]
    }
}
impl IndexMut<NNodeId> for NGraph {
    fn index_mut(&mut self, i: NNodeId) -> &mut NNode {
        &mut self.node_data[i.index()]
    }
}
impl Index<NEdgeId> for NGraph {
    type Output = NEdge;
    fn index(&self, i: NEdgeId) -> &NEdge {
        &self.edge_data[i.index()]
    }
}
impl IndexMut<NEdgeId> for NGraph {
    fn index_mut(&mut self, i: NEdgeId) -> &mut NEdge {
        &mut self.edge_data[i.index()]
    }
}

impl NGraph {
    pub fn new() -> Self {
        Self::default()
    }
}
