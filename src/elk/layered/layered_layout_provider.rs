//! `LayeredLayoutProvider`: lays out one ElkGraph node with ELK Layered.

use super::elk_layered::ElkLayered;
use super::graph::Arena;
use super::options::HierarchyHandling;
use super::props::HierarchyHandlingProp;
use super::transform::elk_graph_transformer;
use crate::elk::graph::{ElkGraph, ElkIndex};

/// `LayeredLayoutProvider.layout(elkgraph, monitor)`, with the driver
/// (which carries the test controller, if any).
pub(crate) fn layout(elk_layered: &mut ElkLayered, elk: &mut ElkGraph, elkgraph: ElkIndex) {
    let mut a = Arena::default();
    let layered_graph = elk_graph_transformer::import_graph(elk, &mut a, elkgraph);
    if elk.nodes[elkgraph as usize]
        .props
        .get::<HierarchyHandlingProp>()
        == HierarchyHandling::IncludeChildren
    {
        elk_layered.do_compound_layout(&mut a, layered_graph);
    } else {
        elk_layered.do_layout(&mut a, layered_graph);
    }
    elk_graph_transformer::apply_layout(elk, &mut a, layered_graph);
}
