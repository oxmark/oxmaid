//! `NGraph`.

use std::collections::VecDeque;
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

    /// `makeConnected()`: connects the components to a new artificial root,
    /// returned if there is more than one component.
    pub fn make_connected(&mut self) -> Option<NNodeId> {
        for (id, &n) in self.nodes.clone().iter().enumerate() {
            self[n].internal_id = id;
        }
        let cc_rep = self.find_con_comp_representatives();
        if cc_rep.len() > 1 {
            Some(self.create_artificial_root_and_connect(&cc_rep))
        } else {
            None
        }
    }

    fn create_artificial_root_and_connect(&mut self, nodes_to_connect: &[NNodeId]) -> NNodeId {
        let root = NNode::of().create(self);
        for &src in nodes_to_connect {
            NEdge::of()
                .delta(0)
                .weight(0.0)
                .source(root)
                .target(src)
                .create(self);
        }
        root
    }

    fn find_con_comp_representatives(&self) -> Vec<NNodeId> {
        let mut cc_rep = Vec::new();
        let mut mark = vec![false; self.nodes.len()];
        for &node in &self.nodes {
            if !mark[self[node].internal_id] {
                cc_rep.push(node);
                self.dfs(node, &mut mark);
            }
        }
        cc_rep
    }

    fn dfs(&self, node: NNodeId, mark: &mut [bool]) {
        if mark[self[node].internal_id] {
            return;
        }
        mark[self[node].internal_id] = true;
        for e in self[node].connected_edges() {
            let other = self[e].other(node);
            self.dfs(other, mark);
        }
    }

    /// `isAcyclic()`.
    pub fn is_acyclic(&mut self) -> bool {
        for (id, &n) in self.nodes.clone().iter().enumerate() {
            self[n].internal_id = id;
        }
        let mut incident = vec![0usize; self.nodes.len()];
        let mut layer = vec![0i32; self.nodes.len()];
        for &node in &self.nodes {
            incident[self[node].internal_id] += self[node].incoming.len();
        }
        let mut roots: VecDeque<NNodeId> = self
            .nodes
            .iter()
            .copied()
            .filter(|&n| self[n].incoming.is_empty())
            .collect();
        if roots.is_empty() && !self.nodes.is_empty() {
            return false;
        }
        while let Some(node) = roots.pop_front() {
            for &e in &self[node].outgoing {
                let t = self[self[e].target].internal_id;
                let s = self[node].internal_id;
                layer[t] = layer[t].max(layer[s] + 1);
                incident[t] -= 1;
                if incident[t] == 0 {
                    roots.push_back(self[e].target);
                }
            }
        }
        for &node in &self.nodes {
            for &e in &self[node].outgoing {
                if layer[self[self[e].target].internal_id]
                    <= layer[self[self[e].source].internal_id]
                {
                    return false;
                }
            }
        }
        true
    }
}
