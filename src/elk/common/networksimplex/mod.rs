//! `org.eclipse.elk.alg.common.networksimplex`: the network simplex
//! algorithm of Gansner et al. on its own graph structure.
//!
//! Java's nodes and edges reference each other; here they live in the
//! [`NGraph`](n_graph::NGraph) and are addressed by [`NNodeId`](n_node::NNodeId)
//! and [`NEdgeId`](n_edge::NEdgeId).

pub(crate) mod n_edge;
pub(crate) mod n_graph;
pub(crate) mod n_node;
pub(crate) mod network_simplex;
