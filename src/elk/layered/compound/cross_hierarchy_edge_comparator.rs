//! `CrossHierarchyEdgeComparator`: sorts the segments of a hierarchy-crossing
//! edge from its source to its target.

use std::cmp::Ordering;

use super::cross_hierarchy_edge::CrossHierarchyEdge;
use crate::elk::layered::graph::{Arena, GraphId};
use crate::elk::layered::options::PortType;

/// `compare(edge1, edge2)` for the top-level compound graph `graph`.
pub(crate) fn compare(
    a: &Arena,
    graph: GraphId,
    edge1: &CrossHierarchyEdge,
    edge2: &CrossHierarchyEdge,
) -> Ordering {
    if edge1.ty == PortType::Output && edge2.ty == PortType::Input {
        return Ordering::Less;
    } else if edge1.ty == PortType::Input && edge2.ty == PortType::Output {
        return Ordering::Greater;
    }
    let level1 = hierarchy_level(a, edge1.graph, graph);
    let level2 = hierarchy_level(a, edge2.graph, graph);
    if edge1.ty == PortType::Output {
        // from deeper level to higher level
        level2.cmp(&level1)
    } else {
        // from higher level to deeper level
        level1.cmp(&level2)
    }
}

/// `hierarchyLevel`: how deep `nested_graph` is nested in `top_level_graph`.
fn hierarchy_level(a: &Arena, nested_graph: GraphId, top_level_graph: GraphId) -> i32 {
    let mut current = nested_graph;
    let mut level = 0;
    loop {
        if current == top_level_graph {
            return level;
        }
        let node = a[current]
            .parent
            .expect("the given graph is not nested in the top-level graph");
        current = a.node_graph(node).expect("node graph");
        level += 1;
    }
}

/// `Collections.sort(segments, new CrossHierarchyEdgeComparator(graph))`.
pub(crate) fn sort(a: &Arena, graph: GraphId, segments: &mut [CrossHierarchyEdge]) {
    segments.sort_by(|x, y| compare(a, graph, x, y));
}
