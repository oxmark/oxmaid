//! `GreedyWidthApproximator`: approximates the target width by placing the
//! rectangles greedily (`AreaApproximation`).

use super::area_approximation::AreaApproximation;
use crate::elk::graph::{ElkGraph, ElkIndex};
use crate::elk::rectpacking::options::internal_properties::TargetWidth;
use crate::elk::rectpacking::options::rect_packing_options::{
    defaults, WidthApproximationLastPlaceShift, WidthApproximationOptimizationGoal,
};
use crate::elk::rectpacking::util::drawing_util;

/// `process(graph, progressMonitor)`.
pub(crate) fn process(g: &mut ElkGraph, graph: ElkIndex) {
    let props = &mut g.nodes[graph as usize].props;
    // The desired aspect ratio.
    let aspect_ratio = props.get::<defaults::AspectRatio>();
    // The padding surrounding the drawing.
    let padding = *props.get_mut::<defaults::Padding>();
    // The strategy for the initial width approximation.
    let goal = props.get::<WidthApproximationOptimizationGoal>();
    // Option for better width approximation.
    let last_place_shift = props.get::<WidthApproximationLastPlaceShift>();
    // The spacing between two nodes.
    let node_node_spacing = props.get::<defaults::SpacingNodeNode>();

    let rectangles = g.nodes[graph as usize].children.clone();
    drawing_util::reset_coordinates(g, &rectangles);

    // Initial width approximation.
    let first_it = AreaApproximation::new(aspect_ratio, goal, last_place_shift);
    let drawing = first_it.approx_bounding_box(g, &rectangles, node_node_spacing, padding);
    g.nodes[graph as usize]
        .props
        .set::<TargetWidth>(Some(drawing.get_drawing_width()));
}
