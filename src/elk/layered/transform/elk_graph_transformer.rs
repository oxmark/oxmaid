//! `ElkGraphTransformer`: imports an [`ElkGraph`] node into a layered graph
//! and applies the layout back.

use crate::elk::graph::{ElkGraph, ElkIndex};
use crate::elk::layered::graph::{Arena, GraphId};

use super::elk_graph_importer::ElkGraphImporter;
use super::elk_graph_layout_transferrer;

/// `importGraph(graph)`.
pub(crate) fn import_graph(elk: &mut ElkGraph, a: &mut Arena, graph: ElkIndex) -> GraphId {
    ElkGraphImporter::new(elk, a).import_graph(graph)
}

/// `applyLayout(layeredGraph)`.
pub(crate) fn apply_layout(elk: &mut ElkGraph, a: &mut Arena, layered_graph: GraphId) {
    elk_graph_layout_transferrer::apply_layout(elk, a, layered_graph);
}
