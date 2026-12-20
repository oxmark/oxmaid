//! `config.ts`: the engine's routing constants and shape families.

/// Spacing between parallel edges in the same corridor.
pub(crate) const EDGE_GAP: f64 = 12.0;
/// Offset from a lane boundary to a corridor centre.
pub(crate) const LANE_MARGIN: f64 = 20.0;
/// Edge of the square the point marker draws an arrowhead in.
pub(crate) const ARROWHEAD_SIZE: f64 = 8.0;
/// The radius a swimlane edge's corners are rounded with when drawn.
pub(crate) const CORNER_RADIUS: f64 = 5.0;
pub(crate) const LINE_HOP_RADIUS: f64 = 6.0;
pub(crate) const ARROWHEAD_GAP: f64 = 4.0;
pub(crate) const EDGE_STROKE_WIDTH: f64 = 2.0;
const SWIMLANE_ARROWHEAD_LENGTH: f64 = 10.5;
const ARROW_POINT_PULL_BACK: f64 = 4.0;
/// Closest a crossing may come to an end of either edge.
pub(crate) const TERMINAL_HOP_CLEARANCE: f64 =
    ARROW_POINT_PULL_BACK + SWIMLANE_ARROWHEAD_LENGTH + LINE_HOP_RADIUS + ARROWHEAD_GAP;
/// Closest two edges may end on one face of a node.
pub(crate) const MIN_ARROWHEAD_SPACING: f64 = 12.0;
/// Distance under which a bend of one route and another route read as one stroke.
pub(crate) const ROUTE_TOUCH_TOLERANCE: f64 = ARROWHEAD_GAP + EDGE_STROKE_WIDTH;
/// `PRECISION.EPSILON`.
pub(crate) const EPSILON: f64 = 1e-6;

/// `isDiamondShape`.
pub(crate) fn is_diamond_shape(shape: Option<&str>) -> bool {
    matches!(shape, Some("question" | "diamond" | "diam" | "decision"))
}

/// `isHexagonShape`.
pub(crate) fn is_hexagon_shape(shape: Option<&str>) -> bool {
    matches!(shape, Some("hexagon" | "hex" | "notch-pent"))
}

/// `hasVertexFaces`.
pub(crate) fn has_vertex_faces(shape: Option<&str>) -> bool {
    is_diamond_shape(shape) || is_hexagon_shape(shape)
}
