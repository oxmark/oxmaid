//! `nestedEdgeOrder.ts`: the order to hand ELK the edges in, so that an edge
//! from inside a subgraph does not cross the edge from that subgraph's border.

use super::find_common_ancestor::TreeData;
use super::subgraph_feedback_edges::EdgeEnds;

/// `isInside`: whether `id` sits inside the subgraph `ancestor_id`, at any depth.
fn is_inside(id: &str, ancestor_id: &str, tree: &TreeData) -> bool {
    let mut current = tree.parent_by_id.get(id);
    while let Some(c) = current {
        if c == ancestor_id {
            return true;
        }
        current = tree.parent_by_id.get(c);
    }
    false
}

/// `orderNestedEdgeEnds`: the edge indexes in the order to hand them to ELK.
pub(crate) fn order_nested_edge_ends(edges: &[EdgeEnds], tree: &TreeData) -> Vec<usize> {
    let mut order: Vec<usize> = (0..edges.len()).collect();
    for (index, EdgeEnds { source, target }) in edges.iter().enumerate() {
        let from = order.iter().position(|&i| i == index).unwrap();
        let to = order.iter().enumerate().position(|(position, &other)| {
            let earlier = &edges[other];
            position < from
                && ((&earlier.target == target && is_inside(source, &earlier.source, tree))
                    || (&earlier.source == source && is_inside(target, &earlier.target, tree)))
        });
        if let Some(to) = to {
            order.remove(from);
            order.insert(to, index);
        }
    }
    order
}
