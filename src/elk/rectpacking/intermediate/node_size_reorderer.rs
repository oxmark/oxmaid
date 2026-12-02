//! `NodeSizeReorderer`: sorts the children from highest to lowest, keeping
//! the order of nodes of the same height.

use super::node_size_comparator;
use crate::elk::graph::{ElkGraph, ElkIndex};

/// `process(graph, progressMonitor)`.
pub(crate) fn process(g: &mut ElkGraph, graph: ElkIndex) {
    let mut children = std::mem::take(&mut g.nodes[graph as usize].children);
    children.sort_by(|&a, &b| node_size_comparator::compare(g, a, b));
    g.nodes[graph as usize].children = children;
}
