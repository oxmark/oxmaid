//! `InnermostNodeMarginCalculator`: computes node margins (without edge head
//! and tail labels).

use crate::elk::core::nodespacing::{l_graph_adapters, node_dimension_calculation};
use crate::elk::layered::graph::{Arena, GraphId};

/// `InnermostNodeMarginCalculator.process`.
pub(crate) fn process(a: &mut Arena, g: GraphId) {
    // Self loops and comment boxes are dealt with later.
    node_dimension_calculation::get_node_margin_calculator(l_graph_adapters::adapt(g, false))
        .exclude_edge_head_tail_labels()
        .process(a);
}
