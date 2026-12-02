//! `org.eclipse.elk.alg.layered.p3order.counting`.
//!
//! `IInitializable` has no module of its own: each user of the crossing
//! minimization traverses the node order explicitly (see
//! [`GraphInfoHolder::new`](super::graph_info_holder::GraphInfoHolder::new)).

pub(crate) mod all_crossings_counter;
pub(crate) mod binary_indexed_tree;
pub(crate) mod cross_min_util;
pub(crate) mod crossings_counter;
pub(crate) mod hyperedge_crossings_counter;
