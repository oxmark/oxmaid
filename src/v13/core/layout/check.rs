//! Ports `packages/core/src/layout/check.ts` of Mermaid 13.0.0: the input
//! check the `compass`, `swimlane` and `tree` engines share (`layered` keeps
//! its own, in `layered/mod.rs`, as in TypeScript).

use super::js_number;
use super::types::{LayoutEdge, LayoutError, LayoutGraph, LayoutGroup, LayoutNode};
use std::collections::HashSet;

/// Fails unless `v` is a finite number of at least 0.
pub(crate) fn finite(v: f64, what: impl FnOnce() -> String) -> Result<(), LayoutError> {
    if !v.is_finite() || v < 0.0 {
        return Err(LayoutError::new(format!(
            "layout: {} must be a finite number >= 0, got {}",
            what(),
            js_number(v)
        )));
    }
    Ok(())
}

/// A node's optional `span` and `anchorY`, when given, are finite and at least 0.
pub(crate) fn check_node_span(n: &LayoutNode) -> Result<(), LayoutError> {
    if let Some(s) = n.span {
        finite(s, || format!("span of node '{}'", n.id))?;
    }
    if let Some(a) = n.anchor_y {
        finite(a, || format!("anchorY of node '{}'", n.id))?;
    }
    Ok(())
}

/// A group's title, when it has one, is finite and at least 0 each way.
pub(crate) fn check_group_title(g: &LayoutGroup) -> Result<(), LayoutError> {
    if let Some(t) = g.title {
        finite(t.width, || format!("title width of group '{}'", g.id))?;
        finite(t.height, || format!("title height of group '{}'", g.id))?;
    }
    Ok(())
}

/// The width and height of an edge's label and of its start and end labels.
pub(crate) fn check_label_sizes(e: &LayoutEdge) -> Result<(), LayoutError> {
    for s in [e.label, e.start_label, e.end_label].into_iter().flatten() {
        finite(s.width, || format!("label width of edge '{}'", e.id))?;
        finite(s.height, || format!("label height of edge '{}'", e.id))?;
    }
    Ok(())
}

type Each<'a, T> = Option<&'a dyn Fn(&T) -> Result<(), LayoutError>>;

/// What an engine checks beyond the shared fields; each runs after the
/// shared check of its item.
#[derive(Default)]
pub(crate) struct Extra<'a> {
    pub node: Each<'a, LayoutNode>,
    pub group: Each<'a, LayoutGroup>,
    pub edge: Each<'a, LayoutEdge>,
    /// Also check `spacing.edge` and `headRoom`.
    pub routed: bool,
}

/// Fails on the first fault, in this order: each node (id, box), each group
/// (id, padding), each edge (id, ends), then `spacing` and `diagramPadding`.
pub(crate) fn check_graph(graph: &LayoutGraph, extra: &Extra) -> Result<(), LayoutError> {
    let mut ids: HashSet<&str> = HashSet::with_capacity(graph.nodes.len() + graph.groups.len());
    let dup =
        |id: &str, what: &str| LayoutError::new(format!("layout: duplicate {what} id '{id}'"));
    for n in &graph.nodes {
        if !ids.insert(&n.id) {
            return Err(dup(&n.id, "node"));
        }
        finite(n.width, || format!("width of node '{}'", n.id))?;
        finite(n.height, || format!("height of node '{}'", n.id))?;
        if let Some(f) = extra.node {
            f(n)?;
        }
    }
    for g in &graph.groups {
        if !ids.insert(&g.id) {
            return Err(dup(&g.id, "group"));
        }
        let p = g.padding;
        for v in [p.top, p.right, p.bottom, p.left] {
            finite(v, || format!("padding of group '{}'", g.id))?;
        }
        if let Some(f) = extra.group {
            f(g)?;
        }
    }
    let mut seen: HashSet<&str> = HashSet::with_capacity(graph.edges.len());
    for e in &graph.edges {
        if !seen.insert(&e.id) {
            return Err(LayoutError::new(format!(
                "layout: duplicate edge id '{}'",
                e.id
            )));
        }
        if !ids.contains(e.source.as_str()) {
            return Err(LayoutError::new(format!(
                "layout: edge '{}' has unknown source '{}'",
                e.id, e.source
            )));
        }
        if !ids.contains(e.target.as_str()) {
            return Err(LayoutError::new(format!(
                "layout: edge '{}' has unknown target '{}'",
                e.id, e.target
            )));
        }
        if let Some(f) = extra.edge {
            f(e)?;
        }
    }
    finite(graph.spacing.node, || "spacing.node".into())?;
    finite(graph.spacing.rank, || "spacing.rank".into())?;
    if extra.routed {
        finite(graph.spacing.edge, || "spacing.edge".into())?;
    }
    finite(graph.diagram_padding.unwrap_or(0.0), || {
        "diagramPadding".into()
    })?;
    if extra.routed {
        if let Some(h) = graph.head_room {
            finite(h, || "headRoom".into())?;
        }
    }
    Ok(())
}
