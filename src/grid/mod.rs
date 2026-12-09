//! Mermaid's `layout: grid` (Mermaid 12.4.1,
//! `rendering-util/layout-algorithms/grid/`): nodes go to the cells their
//! `row`/`column` metadata (or the `grid.placements` map) name, edges are
//! routed orthogonally between them, and edge labels become helper nodes
//! placed on their routes.
//!
//! The diagrams hand [`run_grid_layout_core`] the `LayoutData` of
//! [`crate::elk::mermaid`], with measured sizes, after
//! [`prepare_grid_layout`] turned the edge labels into helper nodes.

mod edge_labels;
mod geom;
mod groups;
mod label_spacing;
mod layout_core;
mod placement;
// Wired into the layout separately.
#[allow(dead_code)]
pub(crate) mod router;
mod types;

#[cfg(test)]
mod tests;

pub(crate) use layout_core::{layout_grid, GridLayoutResult};
pub(crate) use types::{Coord, GridError, GridItemMeta, Ltrb};
