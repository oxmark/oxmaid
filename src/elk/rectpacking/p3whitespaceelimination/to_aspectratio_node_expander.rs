//! `ToAspectratioNodeExpander`: enlarges the drawing to the desired aspect
//! ratio, then eliminates the whitespace equally.

use super::equal_whitespace_eliminator;
use crate::elk::graph::{ElkGraph, ElkIndex};
use crate::elk::rectpacking::options::internal_properties::{
    AdditionalHeight, DrawingHeight, DrawingWidth,
};
use crate::elk::rectpacking::options::rect_packing_options::defaults;
use crate::elk::rectpacking::util::Rows;

/// `process(graph, progressMonitor)`.
pub(crate) fn process(g: &mut ElkGraph, graph: ElkIndex, rows: Option<&mut Rows>) {
    let props = &mut g.nodes[graph as usize].props;
    let mut width = props.get::<DrawingWidth>().expect("drawing width");
    let height = props.get::<DrawingHeight>().expect("drawing height");
    let desired_aspect_ratio = props.get::<defaults::AspectRatio>();
    let mut additional_height = props.get::<AdditionalHeight>().expect("additional height");
    let aspect_ratio = width / height;
    if aspect_ratio < desired_aspect_ratio {
        width = height * desired_aspect_ratio;
        props.set::<DrawingWidth>(Some(width));
    } else {
        additional_height += (width / desired_aspect_ratio) - height;
        props.set::<AdditionalHeight>(Some(additional_height));
        props.set::<DrawingHeight>(Some(height + additional_height));
    }
    equal_whitespace_eliminator::process(g, graph, rows);
}
