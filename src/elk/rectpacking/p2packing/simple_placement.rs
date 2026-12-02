//! `SimplePlacement`: places the rectangles in rows without compaction.

use super::initial_placement;
use crate::elk::graph::{ElkGraph, ElkIndex};
use crate::elk::layered::p3order::abstract_barycenter_port_distributor::java_max;
use crate::elk::rectpacking::options::internal_properties::*;
use crate::elk::rectpacking::options::rect_packing_options::defaults;
use crate::elk::rectpacking::util::{drawing_util, Packing, Rows};

/// `process(graph, progressMonitor)`: returns the value of `ROWS`.
pub(crate) fn process(g: &mut ElkGraph, graph: ElkIndex) -> Rows {
    let props = &mut g.nodes[graph as usize].props;
    let target_width = props.get::<TargetWidth>().expect("target width");
    let node_node_spacing = props.get::<defaults::SpacingNodeNode>();
    let padding = *props.get_mut::<defaults::Padding>();

    // Reset coordinates potentially set by width approximation.
    let children = g.nodes[graph as usize].children.clone();
    drawing_util::reset_coordinates(g, &children);

    // Initial placement for rectangles in blocks in each row.
    let mut p = Packing::default();
    let rows = initial_placement::place(&mut p, g, &children, target_width, node_node_spacing);
    // Put every block in its own block stack.
    for &row in &rows {
        for block in p[row].get_children().to_vec() {
            let (bx, by) = (p[block].get_x(), p[block].get_y());
            let spacing = g.nodes[graph as usize]
                .props
                .get::<defaults::SpacingNodeNode>();
            let stack = p.new_block_stack(bx, by, spacing);
            p.stack_add_block(stack, block);
            p[row].add_stack(stack);
        }
    }
    let size = drawing_util::calculate_dimensions_of_rows(&p, &rows, node_node_spacing);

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
    Rows { packing: p, rows }
}
