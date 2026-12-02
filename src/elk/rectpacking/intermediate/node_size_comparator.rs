//! `NodeSizeComparator`: compares nodes by height, highest first.

use std::cmp::Ordering;

use crate::elk::graph::{ElkGraph, ElkIndex};

/// `compare(node0, node1)`.
pub(crate) fn compare(g: &ElkGraph, node0: ElkIndex, node1: ElkIndex) -> Ordering {
    g.nodes[node1 as usize]
        .height
        .total_cmp(&g.nodes[node0 as usize].height)
}
