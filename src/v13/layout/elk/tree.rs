//! Ports `packages/layout-elk/src/tree.ts` (Mermaid 13.0.0): the group tree of a `LayoutGraph`
//! as v12 develop's ELK adapter reads it (`find-common-ancestor.ts`, `nestedEdgeOrder.ts`).

use std::collections::{HashMap, HashSet};

/// The ELK root's id. Not a valid node or group id, so it never collides with one.
pub(crate) const ROOT: &str = "";

/// Parent group of each node and group id; an id at the top level has no entry.
pub(crate) type Tree<'a> = HashMap<&'a str, &'a str>;

/// The ends of an edge, as ELK is given them.
#[derive(Clone, Copy, Debug)]
pub(crate) struct EdgeEnds<'a> {
    pub source: &'a str,
    pub target: &'a str,
}

/// `findCommonAncestor`: the innermost group holding both `a` and `b`, or `ROOT`. A self edge
/// gives its parent, an edge between a group and something inside it the group itself. The
/// tree must be loop free (`checkTree`).
pub(crate) fn find_common_ancestor<'a>(a: &'a str, b: &'a str, tree: &Tree<'a>) -> &'a str {
    if a == b {
        return tree.get(a).copied().unwrap_or(ROOT);
    }
    let mut seen: HashSet<&str> = HashSet::new();
    let mut id = Some(a);
    while let Some(i) = id {
        if i == b {
            return i;
        }
        seen.insert(i);
        id = tree.get(i).copied();
    }
    let mut id = Some(b);
    while let Some(i) = id {
        if seen.contains(i) {
            return i;
        }
        id = tree.get(i).copied();
    }
    ROOT
}

/// `isInside`: whether `id` sits inside the group `ancestor`, at any depth.
pub(crate) fn is_inside(id: &str, ancestor: &str, tree: &Tree<'_>) -> bool {
    let mut p = tree.get(id).copied();
    while let Some(i) = p {
        if i == ancestor {
            return true;
        }
        p = tree.get(i).copied();
    }
    false
}

/// `orderNestedEdgeEnds`: the order to hand ELK the edges in (edge indexes), so that an edge
/// from inside a group does not cross the edge from that group's border.
pub(crate) fn order_nested_edge_ends(edges: &[EdgeEnds<'_>], tree: &Tree<'_>) -> Vec<usize> {
    let mut order: Vec<usize> = (0..edges.len()).collect();
    for (index, e) in edges.iter().enumerate() {
        let Some(from) = order.iter().position(|&o| o == index) else {
            continue;
        };
        let to = order[..from].iter().position(|&other| {
            let earlier = &edges[other];
            (earlier.target == e.target && is_inside(e.source, earlier.source, tree))
                || (earlier.source == e.source && is_inside(e.target, earlier.target, tree))
        });
        if let Some(to) = to {
            order.remove(from);
            order.insert(to, index);
        }
    }
    order
}
