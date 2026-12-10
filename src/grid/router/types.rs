//! Plain data shared by the grid router and its callers (`grid/types.ts`,
//! `grid/labelGeometry.ts`, and the routing inputs of `GridLayoutResult`).

/// The id of the synthetic root container (`ROOT_CONTAINER_ID`).
pub(crate) const ROOT_CONTAINER_ID: &str = "__grid_root__";

/// A point of a routed polyline.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub(crate) struct Point {
    pub x: f64,
    pub y: f64,
}

impl Point {
    pub(crate) const fn new(x: f64, y: f64) -> Point {
        Point { x, y }
    }
}

/// An axis-aligned rectangle given by its edges (`RouterRect`).
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub(crate) struct RouterRect {
    pub left: f64,
    pub right: f64,
    pub top: f64,
    pub bottom: f64,
}

/// A side of a node or group (`GridSide`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum GridSide {
    Left,
    Right,
    Top,
    Bottom,
}

impl GridSide {
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            GridSide::Left => "left",
            GridSide::Right => "right",
            GridSide::Top => "top",
            GridSide::Bottom => "bottom",
        }
    }

    pub(crate) fn parse(s: &str) -> Option<GridSide> {
        Some(match s {
            "left" => GridSide::Left,
            "right" => GridSide::Right,
            "top" => GridSide::Top,
            "bottom" => GridSide::Bottom,
            _ => return None,
        })
    }

    /// Whether the side is `left` or `right`.
    pub(crate) const fn is_vertical(self) -> bool {
        matches!(self, GridSide::Left | GridSide::Right)
    }
}

/// A node of the layout as the router sees it (a `Node` of `LayoutData`).
///
/// Sizes and positions are the measured, absolute geometry after placement:
/// `x`/`y` are the center. Missing values keep JavaScript's `undefined`
/// semantics (`rectForNode` uses 0 for a missing center and 40 for a missing
/// size).
#[derive(Clone, Debug, Default)]
pub(crate) struct GridNode {
    pub id: String,
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub width: Option<f64>,
    pub height: Option<f64>,
    pub is_group: bool,
    pub parent_id: Option<String>,
    pub group_title_rect: Option<RouterRect>,
    /// An edge-label helper node (`isEdgeLabel`), outside the grid forest.
    pub is_edge_label: bool,
}

/// An edge to route (an `Edge` of `LayoutData`).
#[derive(Clone, Debug, Default)]
pub(crate) struct GridEdge {
    pub id: String,
    pub start: Option<String>,
    pub end: Option<String>,
}

/// `GridContainerLayoutMeta`: a group's (or the root's) measured layout.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct GridContainerLayoutMeta {
    pub id: String,
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
    pub content_left: f64,
    pub content_top: f64,
    pub content_right: f64,
    pub content_bottom: f64,
    pub vertical_corridors: Vec<f64>,
    pub horizontal_corridors: Vec<f64>,
}

/// `GridItemLayoutMeta`: a placed item's cell and the corridors around it.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct GridItemLayoutMeta {
    /// The item (node or group) id: the `itemMeta` map key.
    pub id: String,
    pub container_id: String,
    pub row: f64,
    pub column: f64,
    pub cell_left: f64,
    pub cell_top: f64,
    pub cell_width: f64,
    pub cell_height: f64,
    pub left_corridor_x: f64,
    pub right_corridor_x: f64,
    pub top_corridor_y: f64,
    pub bottom_corridor_y: f64,
}

/// `GridLabelSpanRequirement` (`labelGeometry.ts`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct GridLabelSpanRequirement {
    pub along: f64,
    pub cross: f64,
    pub start_inset: f64,
    pub end_inset: f64,
    pub required_along_span: f64,
}

pub(crate) const GRID_LABEL_CLEARANCE: f64 = 6.0;
pub(crate) const GRID_EDGE_END_MARKER_CLEARANCE: f64 = 12.0;
pub(crate) const GRID_LABEL_SPAN_MARGIN: f64 = 2.0;

/// `GridErrorCode`, for the errors the router reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GridErrorCode {
    InvalidContainment,
    MissingEndpoint,
    RouteNotFound,
}

impl GridErrorCode {
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            GridErrorCode::InvalidContainment => "GRID_INVALID_CONTAINMENT",
            GridErrorCode::MissingEndpoint => "GRID_MISSING_ENDPOINT",
            GridErrorCode::RouteNotFound => "GRID_ROUTE_NOT_FOUND",
        }
    }
}

/// A routing failure. Mermaid throws these out of the layout, so the
/// diagram fails to render.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum GridRouteError {
    /// A `gridError(code, message)`; `message` is the JavaScript
    /// `error.message` (`"CODE: text"`).
    Grid {
        code: GridErrorCode,
        message: String,
    },
    /// A plain `Error` (malformed geometry, such as a zero-area node).
    Other(String),
}

impl GridRouteError {
    pub(crate) fn message(&self) -> &str {
        match self {
            GridRouteError::Grid { message, .. } | GridRouteError::Other(message) => message,
        }
    }
}

impl std::fmt::Display for GridRouteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.message())
    }
}
