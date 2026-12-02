//! `DrawingUtil`: drawing helpers.

use super::{Packing, RowId};
use crate::elk::graph::{ElkGraph, ElkIndex};
use crate::elk::layered::p3order::abstract_barycenter_port_distributor::{java_max, java_min};
use crate::elk::math::KVector;

/// `computeScaleMeasure(width, height, dar)`: the scale measure of a drawing
/// that is to be fitted in a drawing area of the given aspect ratio.
pub(crate) fn compute_scale_measure(width: f64, height: f64, dar: f64) -> f64 {
    java_min(dar / width, 1.0 / height)
}

/// `resetCoordinates(graph)`: moves the nodes to the origin.
pub(crate) fn reset_coordinates(g: &mut ElkGraph, nodes: &[ElkIndex]) {
    for &n in nodes {
        g.nodes[n as usize].x = 0.0;
        g.nodes[n as usize].y = 0.0;
    }
}

/// `calculateDimensions(rows, nodeNodeSpacing)`: the size of the drawing
/// made of the rows.
pub(crate) fn calculate_dimensions_of_rows(
    p: &Packing,
    rows: &[RowId],
    node_node_spacing: f64,
) -> KVector {
    let mut max_width = 0.0;
    let mut new_height = 0.0;
    for (index, &row) in rows.iter().enumerate() {
        max_width = java_max(max_width, p[row].get_width());
        new_height += p[row].get_height() + if index > 0 { node_node_spacing } else { 0.0 };
    }
    KVector::new(max_width, new_height)
}

/// `calculateDimensions(rectangles)`: the bounding box of the rectangles.
pub(crate) fn calculate_dimensions(g: &ElkGraph, rectangles: &[ElkIndex]) -> KVector {
    let mut max_width = 0.0;
    let mut max_height = 0.0;
    for &r in rectangles {
        let node = &g.nodes[r as usize];
        max_width = java_max(node.width + node.x, max_width);
        max_height = java_max(node.height + node.y, max_height);
    }
    KVector::new(max_width, max_height)
}
