//! `IntermediateProcessorStrategy`: the intermediate processors, in the order
//! they run within a slot.

use super::{
    interactive_node_reorderer, min_size_post_processor, min_size_pre_processor,
    node_size_reorderer,
};
use crate::elk::graph::{ElkGraph, ElkIndex};

/// `IntermediateProcessorStrategy`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum IntermediateProcessorStrategy {
    // Before phase 1
    NodeSizeReorderer,
    InteractiveNodeReorderer,
    MinSizePreProcessor,
    // Before phase 2
    MinSizePostProcessor,
}

impl IntermediateProcessorStrategy {
    /// `create().process(graph, monitor)`.
    pub fn process(self, g: &mut ElkGraph, graph: ElkIndex) {
        match self {
            Self::NodeSizeReorderer => node_size_reorderer::process(g, graph),
            Self::InteractiveNodeReorderer => interactive_node_reorderer::process(g, graph),
            Self::MinSizePreProcessor => min_size_pre_processor::process(g, graph),
            Self::MinSizePostProcessor => min_size_post_processor::process(g, graph),
        }
    }
}
