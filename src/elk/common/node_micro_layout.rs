//! `NodeMicroLayout`: computes node sizes, places ports, node and port labels
//! and computes node margins for the children of an [`ElkGraph`] node.

use crate::elk::core::nodespacing::node_dimension_calculation;
use crate::elk::core::util::adapters::elk_graph_adapters::{self, ElkGraphAdapter};
use crate::elk::graph::{ElkGraph, ElkIndex};

/// `NodeMicroLayout.forGraph(elkGraph)`.
pub(crate) struct NodeMicroLayout {
    graph: ElkIndex,
}

impl NodeMicroLayout {
    /// `forGraph(elkGraph)`.
    pub fn for_graph(graph: ElkIndex) -> Self {
        NodeMicroLayout { graph }
    }

    /// `execute()`: sorts port lists, then computes label and node sizes, then
    /// node margins.
    pub fn execute(&self, g: &mut ElkGraph) {
        let mut adapter: ElkGraphAdapter = elk_graph_adapters::adapt(g, self.graph);
        let graph_adapter = adapter.graph_adapter();
        node_dimension_calculation::sort_port_lists(&mut adapter.arena, &graph_adapter);
        node_dimension_calculation::calculate_label_and_node_sizes(
            &mut adapter.arena,
            &graph_adapter,
        );
        node_dimension_calculation::calculate_node_margins(&mut adapter.arena, graph_adapter);
        adapter.write_back(g, true);
    }
}
