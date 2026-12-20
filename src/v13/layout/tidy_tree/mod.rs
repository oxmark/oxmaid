//! Ports `packages/layout-tidy-tree/src` (Mermaid 13.0.0): the `tidy-tree` layout.

use crate::v13::core::config::Value;
use crate::v13::core::layout::types::{LayoutError, LayoutGraph, LayoutModel, LayoutWarning};

/// Whether `tidy-tree` lays out (while it is not ported, the diagram's own engine draws).
pub(crate) const PORTED: bool = false;

/// `tidyTreeEngine(graph, ctx)`, with `ctx.config.tidyTree.orientation`.
pub(crate) fn tidy_tree(
    graph: &LayoutGraph,
    _orientation: Option<&Value>,
    _warnings: &mut Vec<LayoutWarning>,
) -> Result<LayoutModel, LayoutError> {
    crate::v13::core::layout::layered::layered(graph)
}
