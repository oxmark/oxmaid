//! Ports `packages/layout-tidy-tree/src/forest.ts` (Mermaid 13.0.0): the spanning forest, in
//! source order (D285). A node's first incoming edge wins, a cycle breaks at its earliest node,
//! and the nodes left without a parent are the roots.

use crate::v13::core::layout::types::LayoutGraph;
use std::collections::HashMap;

/// `Forest`.
pub(crate) struct Forest {
    /// The edge index of each node's tree edge, `None` for a root.
    pub via: Vec<Option<usize>>,
    /// Each node's parent, `None` for a root.
    pub parent: Vec<Option<usize>>,
    /// Each node's children, in order.
    pub children: Vec<Vec<usize>>,
    /// The roots, in source order.
    pub roots: Vec<usize>,
}

/// `buildForest`.
pub(crate) fn build_forest(graph: &LayoutGraph, node_index: &HashMap<&str, usize>) -> Forest {
    let count = graph.nodes.len();
    let mut parent: Vec<Option<usize>> = vec![None; count];
    let mut via: Vec<Option<usize>> = vec![None; count];
    for (edge_idx, edge) in graph.edges.iter().enumerate() {
        let (Some(&src), Some(&dst)) = (
            node_index.get(edge.source.as_str()),
            node_index.get(edge.target.as_str()),
        ) else {
            continue;
        };
        if src == dst || via[dst].is_some() {
            continue;
        }
        parent[dst] = Some(src);
        via[dst] = Some(edge_idx);
    }

    // `detachCycleFrom`, with generation `idx + 1`.
    let mut visit_mark = vec![0usize; count];
    for idx in 0..count {
        if visit_mark[idx] != 0 {
            continue;
        }
        let generation = idx + 1;
        let mut cursor = Some(idx);
        while let Some(c) = cursor {
            if visit_mark[c] != 0 {
                break;
            }
            visit_mark[c] = generation;
            cursor = parent[c];
        }
        let Some(c) = cursor else { continue };
        if visit_mark[c] != generation {
            continue;
        }
        let mut earliest = c;
        let mut member = parent[c];
        while let Some(m) = member {
            if m == c {
                break;
            }
            earliest = earliest.min(m);
            member = parent[m];
        }
        parent[earliest] = None;
        via[earliest] = None;
    }

    let mut children: Vec<Vec<usize>> = vec![Vec::new(); count];
    let mut child_by_edge: Vec<Option<usize>> = vec![None; graph.edges.len()];
    let mut roots = Vec::new();
    for (idx, v) in via.iter().enumerate() {
        match *v {
            None => roots.push(idx),
            Some(e) => child_by_edge[e] = Some(idx),
        }
    }
    for child in child_by_edge.into_iter().flatten() {
        if let Some(p) = parent[child] {
            children[p].push(child);
        }
    }
    Forest {
        via,
        parent,
        children,
        roots,
    }
}
