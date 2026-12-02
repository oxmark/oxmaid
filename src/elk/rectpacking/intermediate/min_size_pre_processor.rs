//! `MinSizePreProcessor`: stores the minimum width and height of the parent,
//! from its minimum size and its labels.

use crate::elk::core::nodespacing::node_label_and_size_calculator;
use crate::elk::core::util::adapters::elk_graph_adapters;
use crate::elk::core::util::elk_util::effective_min_size_constraint_for;
use crate::elk::graph::{ElkGraph, ElkIndex};
use crate::elk::layered::p3order::abstract_barycenter_port_distributor::java_max;
use crate::elk::rectpacking::options::internal_properties::{MinHeight, MinWidth};

/// `process(graph, progressMonitor)`.
pub(crate) fn process(g: &mut ElkGraph, graph: ElkIndex) {
    // Get minimum size based on children.
    let mut min_size = effective_min_size_constraint_for(g, graph);

    // Get minimum size based on labels.
    if let Some(parent) = g.nodes[graph as usize].parent {
        // only possible if a parent exists.
        let mut adapter = elk_graph_adapters::adapt(g, parent);
        let graph_adapter = adapter.graph_adapter();
        let node_adapter = adapter.node_adapter(graph);
        let min_size2 = node_label_and_size_calculator::process(
            &mut adapter.arena,
            Some(&graph_adapter),
            node_adapter,
            false,
            true,
        );
        min_size.x = java_max(min_size.x, min_size2.x);
        min_size.y = java_max(min_size.y, min_size2.y);
    }

    let props = &mut g.nodes[graph as usize].props;
    props.set::<MinWidth>(Some(min_size.x));
    props.set::<MinHeight>(Some(min_size.y));
}
