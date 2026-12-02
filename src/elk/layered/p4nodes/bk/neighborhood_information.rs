//! `NeighborhoodInformation`: precalculated neighborhood information of a
//! layered graph, used during BK node placement.

use crate::elk::layered::graph::{Arena, EdgeId, GraphId, NodeId};
use crate::elk::layered::props::PriorityStraightness;

/// `NeighborhoodInformation`.
pub(crate) struct NeighborhoodInformation {
    /// Number of nodes in the graph.
    pub node_count: usize,
    /// The index of layer `l` at `layer_index[l.id]`.
    pub layer_index: Vec<usize>,
    /// The index of node `n` within its layer at `node_index[n.id]`.
    pub node_index: Vec<usize>,
    /// For a node `n`, all left neighbors along with an edge connecting them.
    pub left_neighbors: Vec<Vec<(NodeId, EdgeId)>>,
    /// See [`Self::left_neighbors`].
    pub right_neighbors: Vec<Vec<(NodeId, EdgeId)>>,
}

impl NeighborhoodInformation {
    /// `buildFor(graph)`: also assigns ids to every layer and node.
    pub fn build_for(a: &mut Arena, graph: GraphId) -> Self {
        let mut node_count = 0;
        for &l in &a[graph].layers {
            node_count += a[l].nodes.len();
        }

        // cache indexes of layers and of nodes
        // (layer ids and indexes coincide here, as in Java)
        let mut layer_index = vec![0; a[graph].layers.len()];
        let mut n_id = 0;
        let mut node_index = vec![0; node_count];
        let layers = a[graph].layers.clone();
        for (l_index, &l) in layers.iter().enumerate() {
            a[l].id = l_index as i32;
            layer_index[a[l].id as usize] = l_index;
            let nodes = a[l].nodes.clone();
            for (n_index, &n) in nodes.iter().enumerate() {
                a[n].id = n_id;
                n_id += 1;
                node_index[a[n].id as usize] = n_index;
            }
        }

        let mut ni = NeighborhoodInformation {
            node_count,
            layer_index,
            node_index,
            left_neighbors: Vec::with_capacity(node_count),
            right_neighbors: Vec::with_capacity(node_count),
        };
        ni.left_neighbors = ni.determine_all_neighbors(a, graph, true);
        ni.right_neighbors = ni.determine_all_neighbors(a, graph, false);
        ni
    }

    /// `determineAllLeftNeighbors` (`left`) and `determineAllRightNeighbors`.
    fn determine_all_neighbors(
        &self,
        a: &Arena,
        graph: GraphId,
        left: bool,
    ) -> Vec<Vec<(NodeId, EdgeId)>> {
        let mut all = Vec::with_capacity(self.node_count);
        for &l in &a[graph].layers {
            for &n in &a[l].nodes {
                let mut result: Vec<(NodeId, EdgeId)> = Vec::new();
                let mut max_priority = 0;
                let edges = if left {
                    a.incoming_edges(n)
                } else {
                    a.outgoing_edges(n)
                };
                for edge in edges {
                    if a.is_self_loop(edge) || a.is_in_layer_edge(edge) {
                        continue;
                    }
                    let edge_prio = a[edge].props.get::<PriorityStraightness>();
                    if edge_prio > max_priority {
                        max_priority = edge_prio;
                        result.clear();
                    }
                    if edge_prio == max_priority {
                        let other = if left {
                            a.source_node(edge)
                        } else {
                            a.target_node(edge)
                        };
                        result.push((other, edge));
                    }
                }
                // NeighborComparator: by index in layer, stable
                result.sort_by(|o1, o2| {
                    self.node_index[a[o1.0].id as usize].cmp(&self.node_index[a[o2.0].id as usize])
                });
                // ids are assigned in layer order, so this is the slot of n.id
                debug_assert_eq!(all.len(), a[n].id as usize);
                all.push(result);
            }
        }
        all
    }

    /// `nodeIndex[n.id]`.
    pub fn node_index_of(&self, a: &Arena, n: NodeId) -> usize {
        self.node_index[a[n].id as usize]
    }
}
