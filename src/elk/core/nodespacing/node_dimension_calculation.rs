//! `NodeDimensionCalculation`: entry points of the node spacing code.

use super::l_graph_adapters::LGraphAdapter;
use super::node_label_and_size_calculator;
use super::node_margin_calculator::NodeMarginCalculator;
use crate::elk::layered::graph::Arena;

/// `calculateLabelAndNodeSizes(adapter)`.
pub(crate) fn calculate_label_and_node_sizes(a: &mut Arena, adapter: &LGraphAdapter) {
    node_label_and_size_calculator::process_graph(a, adapter);
}

/// `calculateNodeMargins(adapter)`.
pub(crate) fn calculate_node_margins(a: &mut Arena, adapter: LGraphAdapter) {
    NodeMarginCalculator::new(adapter).process(a);
}

/// `getNodeMarginCalculator(adapter)`.
pub(crate) fn get_node_margin_calculator(adapter: LGraphAdapter) -> NodeMarginCalculator {
    NodeMarginCalculator::new(adapter)
}

/// `sortPortLists(adapter)`.
pub(crate) fn sort_port_lists(a: &mut Arena, adapter: &LGraphAdapter) {
    for node in adapter.get_nodes(a) {
        node.sort_port_list(a);
    }
}
