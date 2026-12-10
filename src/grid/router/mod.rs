//! The grid edge router: a port of Mermaid 12.4.1's `routeGridEdges`
//! (`rendering-util/layout-algorithms/grid/router*.ts`).
//!
//! # API
//!
//! [`route_grid_edges`] routes every edge of a placed grid layout and
//! returns one orthogonal polyline per edge, in input order, or the error
//! Mermaid throws (the diagram then fails to render). It takes what
//! Mermaid's `routeGridEdges(layout, result)` reads, as plain data
//! ([`GridRouteInput`]):
//!
//! - `nodes`: every node of `LayoutData` in order (groups, edge-label
//!   helpers included), with absolute centers and sizes;
//! - `edges`: the edges of `LayoutData` in order;
//! - `containers`: `result.containers` (groups and the root), in insertion
//!   order;
//! - `items`: `result.itemMeta`, in insertion order;
//! - `self_loop_labels`: `result.labelRequirements.selfLoops`.
//!
//! Mermaid also stores `curve` and `cornerRadius` from the grid config on
//! each routed edge; callers copy those themselves. Mermaid's routing
//! instrumentation and test-only options (caps, dual-route comparison) are
//! not ported: the production path passes none of them.

mod compat;
mod constraint;
mod ctx;
mod geom;
mod occupancy;
mod planning;
mod search;
mod session;
mod topology;
pub(crate) mod types;

#[cfg(test)]
mod tests;

pub(crate) use types::*;

/// The routing inputs (see the module docs).
#[derive(Clone, Copy)]
pub(crate) struct GridRouteInput<'a> {
    pub nodes: &'a [GridNode],
    pub edges: &'a [GridEdge],
    pub containers: &'a [GridContainerLayoutMeta],
    pub items: &'a [GridItemLayoutMeta],
    pub self_loop_labels: &'a [(String, GridLabelSpanRequirement)],
}

/// `routeGridEdges`: the routed points of every edge, in `edges` order.
pub(crate) fn route_grid_edges(input: GridRouteInput) -> Result<Vec<Vec<Point>>, GridRouteError> {
    session::route(input).map_err(|e| match e {
        RouteErr::Grid { code, message, .. } => GridRouteError::Grid { code, message },
        RouteErr::Other(message) => GridRouteError::Other(message),
        // Resource limits are always recovered from inside the router.
        RouteErr::Limit { reason, .. } => {
            GridRouteError::Other(format!("Grid routing {} exceeded", reason.as_str()))
        }
    })
}

/// `GridRoutingFallbackReason` for the resource limits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LimitReason {
    Vertex,
    Adjacency,
    EstimatedMemory,
    SearchState,
}

impl LimitReason {
    fn as_str(self) -> &'static str {
        match self {
            LimitReason::Vertex => "vertex_cap",
            LimitReason::Adjacency => "adjacency_cap",
            LimitReason::EstimatedMemory => "estimated_memory_cap",
            LimitReason::SearchState => "search_state_cap",
        }
    }
}

/// Errors inside the router.
#[derive(Clone, Debug)]
pub(crate) enum RouteErr {
    /// `GridRoutingResourceLimitError`; `invocation` is the search-state
    /// scope.
    Limit {
        reason: LimitReason,
        invocation: bool,
    },
    /// `gridError(...)`; `pair_separation` is `details.reason ===
    /// 'pair-separation'`.
    Grid {
        code: GridErrorCode,
        message: String,
        pair_separation: bool,
    },
    Other(String),
}

impl RouteErr {
    pub(crate) fn grid(code: GridErrorCode, message: &str) -> RouteErr {
        RouteErr::Grid {
            code,
            message: format!("{}: {}", code.as_str(), message),
            pair_separation: false,
        }
    }

    pub(crate) fn other(message: &str) -> RouteErr {
        RouteErr::Other(message.to_string())
    }
}
