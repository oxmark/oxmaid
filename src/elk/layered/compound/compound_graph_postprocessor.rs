//! `CompoundGraphPostprocessor`: joins the segments of cross-hierarchy edges
//! back into the original edges, using the `CROSS_HIERARCHY_MAP` built by the
//! `CompoundGraphPreprocessor`.

use super::cross_hierarchy_edge::{CrossHierarchyEdge, CrossHierarchyMapProp};
use super::cross_hierarchy_edge_comparator;
use crate::elk::layered::graph::{Arena, EdgeId, GraphId};
use crate::elk::layered::props::*;
use crate::elk::layered::util::{change_coord_system, is_descendant};
use crate::elk::math::{KVector, KVectorChain};

/// `OrthogonalRoutingGenerator.TOLERANCE`.
const TOLERANCE: f64 = 1e-3;

/// `CompoundGraphPostprocessor.process`.
pub(crate) fn process(a: &mut Arena, graph: GraphId) {
    // whether bend points should be added whenever crossing a hierarchy boundary
    let add_unnecessary_bendpoints = a[graph].props.get::<UnnecessaryBendpoints>();

    // restore the cross-hierarchy map that was built by the preprocessor
    let cross_hierarchy_map = a[graph]
        .props
        .get::<CrossHierarchyMapProp>()
        .expect("cross hierarchy map");

    // all dummy edges we encounter; these need to be removed at the end
    let mut dummy_edges: Vec<EdgeId> = Vec::new();

    for orig_edge in cross_hierarchy_map.keys() {
        // the segments of the original edge, from source to target
        let mut cross_hierarchy_edges = cross_hierarchy_map.get(orig_edge);
        cross_hierarchy_edge_comparator::sort(a, graph, &mut cross_hierarchy_edges);

        // the original source and target ports
        let source_port = cross_hierarchy_edges[0].actual_source(a);
        let target_port = cross_hierarchy_edges[cross_hierarchy_edges.len() - 1].actual_target(a);

        // the reference graph for all bend points
        let reference_node = a.port_node(source_port);
        let reference_graph = if is_descendant(a, a.port_node(target_port), reference_node) {
            a[reference_node].nested.expect("nested graph")
        } else {
            a.node_graph(reference_node).expect("node graph")
        };

        // check whether there are any junction points
        let mut junction_points = clear_junction_points(a, orig_edge, &cross_hierarchy_edges);

        // reset bend points (we have computed new ones anyway)
        a[orig_edge].bends.clear();

        // apply the computed layouts to the cross-hierarchy edge
        let mut last_point: Option<KVector> = None;
        for ch_edge in &cross_hierarchy_edges {
            // transform all coordinates from the graph of the dummy edge to the reference graph
            let mut offset = KVector::default();
            change_coord_system(a, &mut offset, ch_edge.graph, reference_graph);

            let ledge = ch_edge.new_edge;
            let bend_points: KVectorChain = a[ledge].bends.iter().map(|&b| b + offset).collect();

            let source_point = a.absolute_anchor(a.source(ledge)) + offset;
            let target_point = a.absolute_anchor(a.target(ledge)) + offset;

            if let Some(last) = last_point {
                let next_point = bend_points.first().copied().unwrap_or(target_point);

                // add the source point as a bend point to connect the hierarchy levels
                let x_diff_enough = (last.x - next_point.x).abs() > TOLERANCE;
                let y_diff_enough = (last.y - next_point.y).abs() > TOLERANCE;

                if (!add_unnecessary_bendpoints && x_diff_enough && y_diff_enough)
                    || (add_unnecessary_bendpoints && (x_diff_enough || y_diff_enough))
                {
                    a[orig_edge].bends.push(source_point);
                }
            }

            a[orig_edge].bends.extend(bend_points.iter().copied());

            last_point = Some(bend_points.last().copied().unwrap_or(source_point));

            // copy junction points
            copy_junction_points(a, ledge, &mut junction_points, offset);
            if let Some((true, jps)) = &junction_points {
                a[orig_edge].props.set::<JunctionPoints>(Some(jps.clone()));
            }

            // add offset to target port with a special property
            if ch_edge.actual_target(a) == target_port {
                let target_graph = a.node_graph(a.port_node(target_port));
                if target_graph != Some(ch_edge.graph) {
                    // the target port is in a different coordinate system
                    offset = KVector::default();
                    change_coord_system(
                        a,
                        &mut offset,
                        target_graph.expect("node graph"),
                        reference_graph,
                    );
                }
                a[orig_edge].props.set::<TargetOffset>(Some(offset));
            }

            // copy labels back to the original edge
            copy_labels_back(a, ledge, orig_edge, reference_graph);

            // remember the dummy edge for later removal
            if !dummy_edges.contains(&ledge) {
                dummy_edges.push(ledge);
            }
        }

        // restore the original source port and target port
        a.set_source(orig_edge, Some(source_port));
        a.set_target(orig_edge, Some(target_port));
    }

    // remove the dummy edges from the graph (dummy ports and dummy nodes are retained)
    for dummy_edge in dummy_edges {
        a.set_source(dummy_edge, None);
        a.set_target(dummy_edge, None);
    }
}

/// `edge.getProperty(JUNCTION_POINTS)`: the stored chain, or the default
/// (an empty chain), which Java stores on first access.
fn junction_points_of(a: &mut Arena, e: EdgeId) -> Option<KVectorChain> {
    let jp = a[e].props.get_mut::<JunctionPoints>();
    jp.clone()
}

/// `HAS_JUNCTION_POINTS_PREDICATE`.
fn has_junction_points(a: &mut Arena, ch_edge: &CrossHierarchyEdge) -> bool {
    junction_points_of(a, ch_edge.new_edge).is_some_and(|jps| !jps.is_empty())
}

/// `clearJunctionPoints`: clears the original edge's junction points and
/// returns them as `(attached, chain)`: when `attached`, the chain is the
/// edge's property value (Java returns the very object), otherwise a chain
/// detached from the edge. `None` stands for Java's `null`.
fn clear_junction_points(
    a: &mut Arena,
    orig_edge: EdgeId,
    cross_hierarchy_edges: &[CrossHierarchyEdge],
) -> Option<(bool, KVectorChain)> {
    let junction_points = junction_points_of(a, orig_edge);
    // Iterables.any stops at the first match.
    let mut any = false;
    for ch_edge in cross_hierarchy_edges {
        if has_junction_points(a, ch_edge) {
            any = true;
            break;
        }
    }
    if any {
        // make sure the original edge has an empty non-null junction point list
        a[orig_edge].props.set::<JunctionPoints>(Some(Vec::new()));
        Some((true, Vec::new()))
    } else {
        if junction_points.is_some() {
            a[orig_edge].props.remove::<JunctionPoints>();
        }
        junction_points.map(|jps| (false, jps))
    }
}

/// `copyJunctionPoints`: appends the junction points of `source`, moved by
/// `offset`, to `target`.
fn copy_junction_points(
    a: &mut Arena,
    source: EdgeId,
    target: &mut Option<(bool, KVectorChain)>,
    offset: KVector,
) {
    if let Some(ledge_jps) = junction_points_of(a, source) {
        let jp_copies = ledge_jps.iter().map(|&v| v + offset);
        match target {
            Some((_, t)) => t.extend(jp_copies),
            None => assert!(ledge_jps.is_empty(), "junction points of a null chain"),
        }
    }
}

/// `copyLabelsBack`: moves the labels of the original edge from a segment
/// back to the original edge.
fn copy_labels_back(
    a: &mut Arena,
    hierarchy_segment: EdgeId,
    orig_edge: EdgeId,
    reference_graph: GraphId,
) {
    let mut i = 0;
    while i < a[hierarchy_segment].labels.len() {
        let curr_label = a[hierarchy_segment].labels[i];
        if a[curr_label].props.get::<OriginalLabelEdge>() != Some(orig_edge) {
            i += 1;
            continue;
        }
        let g = a
            .node_graph(a.source_node(hierarchy_segment))
            .expect("node graph");
        let mut pos = a[curr_label].pos;
        change_coord_system(a, &mut pos, g, reference_graph);
        a[curr_label].pos = pos;
        a[hierarchy_segment].labels.remove(i);
        a[orig_edge].labels.push(curr_label);
    }
}
