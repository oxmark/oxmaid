//! `Calculations`: helpers of the width approximation.

use crate::elk::graph::{ElkGraph, ElkIndex};
use crate::elk::layered::p3order::abstract_barycenter_port_distributor::{java_max, java_min};
use crate::elk::rectpacking::util::drawing_data::DrawingData;

/// `getWidthLPRorLPB(drawingWidth, x, width)`.
pub(crate) fn get_width_lpr_or_lpb(drawing_width: f64, x: f64, width: f64) -> f64 {
    java_max(drawing_width, x + width)
}

/// `getHeightLPRorLPB(drawingHeight, y, height)`.
pub(crate) fn get_height_lpr_or_lpb(drawing_height: f64, y: f64, height: f64) -> f64 {
    java_max(drawing_height, y + height)
}

/// `calculateYforLPR(x, placedRects, lastPlaced, nodeNodeSpacing)`: the y
/// coordinate for placing a rectangle right of the last placed one.
pub(crate) fn calculate_y_for_lpr(
    g: &ElkGraph,
    x: f64,
    placed_rects: &[ElkIndex],
    last_placed: ElkIndex,
    node_node_spacing: f64,
) -> f64 {
    let mut closest_upper_neighbor: Option<ElkIndex> = None;
    let mut closest_neighbor_bottom_border = 0.0;
    let last_placed_y = g.nodes[last_placed as usize].y;

    // find neighbors that lay between the upper and lower border of the rectangle to be placed.
    for &placed_rect in placed_rects {
        let pr = &g.nodes[placed_rect as usize];
        let placed_rect_bottom_border = pr.y + pr.height;
        if vertical_order_constraint(g, placed_rect, x, node_node_spacing) {
            // is closest neighbor?
            if closest_upper_neighbor.is_none()
                || last_placed_y - placed_rect_bottom_border
                    < last_placed_y - closest_neighbor_bottom_border
            {
                closest_upper_neighbor = Some(placed_rect);
            }
            let cun = &g.nodes[closest_upper_neighbor.expect("neighbor") as usize];
            closest_neighbor_bottom_border = cun.y + cun.height;
        }
    }

    // no neighbor yet
    if closest_upper_neighbor.is_none() {
        0.0
    } else {
        // else, choose closest neighbors bottom border
        closest_neighbor_bottom_border + node_node_spacing
    }
}

/// `calculateXforLPB(y, placedRects, lastPlaced, nodeNodeSpacing)`: the x
/// coordinate for placing a rectangle below the last placed one.
pub(crate) fn calculate_x_for_lpb(
    g: &ElkGraph,
    y: f64,
    placed_rects: &[ElkIndex],
    last_placed: ElkIndex,
    node_node_spacing: f64,
) -> f64 {
    let mut closest_left_neighbour: Option<ElkIndex> = None;
    let mut closest_neighbor_right_border = 0.0;
    let last_placed_x = g.nodes[last_placed as usize].x;

    // Find neighbors that lay in between the height of the rectangle to be placed.
    for &placed_rect in placed_rects {
        let pr = &g.nodes[placed_rect as usize];
        let placed_rect_right_border = pr.x + pr.width;
        if horizontal_order_constraint(g, placed_rect, y, node_node_spacing) {
            // Is closest neighbor?
            if closest_left_neighbour.is_none()
                || last_placed_x - placed_rect_right_border
                    < last_placed_x - closest_neighbor_right_border
            {
                closest_left_neighbour = Some(placed_rect);
            }
            let cln = &g.nodes[closest_left_neighbour.expect("neighbor") as usize];
            closest_neighbor_right_border = cln.x + cln.width;
        }
    }

    // No neighbor yet.
    if closest_left_neighbour.is_none() {
        0.0
    } else {
        // Else, choose closest neighbors right border
        closest_neighbor_right_border + node_node_spacing
    }
}

/// `calculateAreaLPR(lastPlaced, toPlace, lprOpt)`: the area of the last
/// placed rectangle and the one placed right of it.
pub(crate) fn calculate_area_lpr(
    g: &ElkGraph,
    last_placed: ElkIndex,
    to_place: ElkIndex,
    lpr_opt: &DrawingData,
) -> f64 {
    let lp = &g.nodes[last_placed as usize];
    let tp = &g.nodes[to_place as usize];
    let last_placed_bottom_border = lp.y + lp.height;
    let to_place_bottom_border = lpr_opt.get_next_ycoordinate() + tp.height;
    let max_ylpr = java_max(last_placed_bottom_border, to_place_bottom_border);
    let height_lpr = max_ylpr - java_min(lp.y, lpr_opt.get_next_ycoordinate());
    let width_lpr = lpr_opt.get_next_xcoordinate() + tp.width - lp.x;
    width_lpr * height_lpr
}

/// `calculateAreaLPB(lastPlaced, toPlace, lpbOpt)`: the area of the last
/// placed rectangle and the one placed below it.
pub(crate) fn calculate_area_lpb(
    g: &ElkGraph,
    last_placed: ElkIndex,
    to_place: ElkIndex,
    lpb_opt: &DrawingData,
) -> f64 {
    let lp = &g.nodes[last_placed as usize];
    let tp = &g.nodes[to_place as usize];
    let last_placed_right_border = lp.x + lp.width;
    let to_place_right_border = lpb_opt.get_next_xcoordinate() + tp.width;
    let max_xlpb = java_max(last_placed_right_border, to_place_right_border);
    let width_lpb = max_xlpb - java_min(lp.x, lpb_opt.get_next_xcoordinate());
    let height_lpb = lpb_opt.get_next_ycoordinate() + tp.height - lp.y;
    width_lpb * height_lpb
}

/// `verticalOrderConstraint(placedRect, x, nodeNodeSpacing)`.
fn vertical_order_constraint(
    g: &ElkGraph,
    placed_rect: ElkIndex,
    x: f64,
    node_node_spacing: f64,
) -> bool {
    let pr = &g.nodes[placed_rect as usize];
    x < pr.x + pr.width + node_node_spacing
}

/// `horizontalOrderConstraint(placedRect, yCoordRectToPlace, nodeNodeSpacing)`.
fn horizontal_order_constraint(
    g: &ElkGraph,
    placed_rect: ElkIndex,
    y_coord_rect_to_place: f64,
    node_node_spacing: f64,
) -> bool {
    let pr = &g.nodes[placed_rect as usize];
    y_coord_rect_to_place < pr.y + pr.height + node_node_spacing
}
