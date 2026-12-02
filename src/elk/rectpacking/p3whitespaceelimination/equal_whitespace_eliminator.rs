//! `EqualWhitespaceEliminator`: distributes the whitespace equally between
//! the rows, stacks, blocks and rectangles.

use super::rectangle_expansion;
use crate::elk::graph::{ElkGraph, ElkIndex};
use crate::elk::rectpacking::options::internal_properties::{AdditionalHeight, DrawingWidth};
use crate::elk::rectpacking::options::rect_packing_options::defaults;
use crate::elk::rectpacking::util::Rows;

/// `process(graph, progressMonitor)`.
pub(crate) fn process(g: &mut ElkGraph, graph: ElkIndex, rows: Option<&mut Rows>) {
    let Some(rows) = rows else {
        panic!("The graph does not contain rows.");
    };
    let props = &g.nodes[graph as usize].props;
    let drawing_width = props.get::<DrawingWidth>().expect("drawing width");
    let additional_height = props.get::<AdditionalHeight>().expect("additional height");
    let spacing = props.get::<defaults::SpacingNodeNode>();
    rectangle_expansion::expand(g, rows, drawing_width, additional_height, spacing);
}
