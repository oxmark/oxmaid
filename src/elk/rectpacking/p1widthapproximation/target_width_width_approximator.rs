//! `TargetWidthWidthApproximator`: uses the configured target width.

use crate::elk::graph::{ElkGraph, ElkIndex};
use crate::elk::rectpacking::options::internal_properties::TargetWidth;
use crate::elk::rectpacking::options::rect_packing_options::WidthApproximationTargetWidth;

/// `process(graph, progressMonitor)`.
pub(crate) fn process(g: &mut ElkGraph, graph: ElkIndex) {
    let props = &mut g.nodes[graph as usize].props;
    if props.has::<WidthApproximationTargetWidth>() {
        let target_width = props.get::<WidthApproximationTargetWidth>();
        props.set::<TargetWidth>(Some(target_width));
    } else {
        panic!("A target width has to be set if the TargetWidthWidthApproximator should be used.");
    }
}
