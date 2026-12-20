//! Ports `packages/layout-grid/src/check.ts` (Mermaid 13.0.0): the grid engine's input check,
//! which throws on the first fault.

use std::collections::HashSet;

use crate::v13::core::layout::js_number;
use crate::v13::core::layout::types::{LayoutEdge, LayoutError, LayoutGraph, LayoutGroup};

fn non_negative(value: f64, label: impl FnOnce() -> String) -> Result<(), LayoutError> {
    if !value.is_finite() || value < 0.0 {
        return Err(LayoutError::new(format!(
            "layout: {} must be a finite number >= 0, got {}",
            label(),
            js_number(value)
        )));
    }
    Ok(())
}

fn validate_group(group: &LayoutGroup) -> Result<(), LayoutError> {
    let p = group.padding;
    for side in [p.top, p.right, p.bottom, p.left] {
        non_negative(side, || format!("padding of group '{}'", group.id))?;
    }
    if let Some(t) = group.title {
        non_negative(t.width, || format!("title width of group '{}'", group.id))?;
        non_negative(t.height, || format!("title height of group '{}'", group.id))?;
    }
    Ok(())
}

fn validate_edge_labels(edge: &LayoutEdge) -> Result<(), LayoutError> {
    for b in [edge.label, edge.start_label, edge.end_label]
        .into_iter()
        .flatten()
    {
        non_negative(b.width, || format!("label width of edge '{}'", edge.id))?;
        non_negative(b.height, || format!("label height of edge '{}'", edge.id))?;
    }
    Ok(())
}

/// `checkGridGraph`: validates a graph before grid layout.
pub(crate) fn check_grid_graph(graph: &LayoutGraph) -> Result<(), LayoutError> {
    let mut seen: HashSet<&str> = HashSet::with_capacity(graph.nodes.len() + graph.groups.len());
    for node in &graph.nodes {
        if !seen.insert(&node.id) {
            return Err(LayoutError::new(format!(
                "layout: duplicate node id '{}'",
                node.id
            )));
        }
        non_negative(node.width, || format!("width of node '{}'", node.id))?;
        non_negative(node.height, || format!("height of node '{}'", node.id))?;
    }
    for group in &graph.groups {
        if !seen.insert(&group.id) {
            return Err(LayoutError::new(format!(
                "layout: duplicate group id '{}'",
                group.id
            )));
        }
        validate_group(group)?;
    }
    let mut edge_ids: HashSet<&str> = HashSet::with_capacity(graph.edges.len());
    for edge in &graph.edges {
        if !edge_ids.insert(&edge.id) {
            return Err(LayoutError::new(format!(
                "layout: duplicate edge id '{}'",
                edge.id
            )));
        }
        if !seen.contains(edge.source.as_str()) {
            return Err(LayoutError::new(format!(
                "layout: edge '{}' has unknown source '{}'",
                edge.id, edge.source
            )));
        }
        if !seen.contains(edge.target.as_str()) {
            return Err(LayoutError::new(format!(
                "layout: edge '{}' has unknown target '{}'",
                edge.id, edge.target
            )));
        }
        validate_edge_labels(edge)?;
    }
    non_negative(graph.spacing.node, || "spacing.node".into())?;
    non_negative(graph.spacing.rank, || "spacing.rank".into())?;
    non_negative(graph.spacing.edge, || "spacing.edge".into())?;
    non_negative(graph.diagram_padding.unwrap_or(0.0), || {
        "diagramPadding".into()
    })?;
    if let Some(h) = graph.head_room {
        non_negative(h, || "headRoom".into())?;
    }
    Ok(())
}
