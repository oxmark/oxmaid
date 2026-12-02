//! `MinSizePostProcessor`: makes the target width at least the minimum width
//! of the parent.

use crate::elk::graph::{ElkGraph, ElkIndex};
use crate::elk::layered::p3order::abstract_barycenter_port_distributor::java_max;
use crate::elk::rectpacking::options::internal_properties::{MinWidth, TargetWidth};

/// `process(graph, progressMonitor)`.
pub(crate) fn process(g: &mut ElkGraph, graph: ElkIndex) {
    let props = &mut g.nodes[graph as usize].props;
    let target_width = props.get::<TargetWidth>().expect("target width");
    let min_width = props.get::<MinWidth>().expect("min width");
    props.set::<TargetWidth>(Some(java_max(target_width, min_width)));
}
