//! `NoPlacement`: keeps the positions of the rectangles.

use crate::elk::graph::{ElkGraph, ElkIndex};
use crate::elk::layered::p3order::abstract_barycenter_port_distributor::java_max;
use crate::elk::rectpacking::options::internal_properties::*;
use crate::elk::rectpacking::options::rect_packing_options::defaults;
use crate::elk::rectpacking::util::drawing_util;

/// `process(graph, progressMonitor)`.
pub(crate) fn process(g: &mut ElkGraph, graph: ElkIndex) {
    let padding = *g.nodes[graph as usize].props.get_mut::<defaults::Padding>();
    let rectangles = g.nodes[graph as usize].children.clone();
    let size = drawing_util::calculate_dimensions(g, &rectangles);
    let props = &mut g.nodes[graph as usize].props;
    let width = java_max(
        size.x,
        props.get::<MinWidth>().expect("min width") - padding.horizontal(),
    );
    let height = java_max(
        size.y,
        props.get::<MinHeight>().expect("min height") - padding.vertical(),
    );
    let additional_height = height - size.y;
    props.set::<AdditionalHeight>(Some(additional_height));
    props.set::<DrawingWidth>(Some(width));
    props.set::<DrawingHeight>(Some(height + additional_height));
}
