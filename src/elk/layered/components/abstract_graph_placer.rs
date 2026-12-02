//! `AbstractGraphPlacer`: moves the nodes of component graphs.

use crate::elk::layered::graph::{Arena, GraphId};
use crate::elk::layered::props::*;
use crate::elk::layered::transform::node_label_and_size_calculator::get_stored;
use crate::elk::math::KVector;

/// Offsets the outgoing edges of a node: bend points, junction points (the
/// `getProperty` stores the default empty chain) and labels.
fn offset_node(a: &mut Arena, n: crate::elk::layered::graph::NodeId, offset: KVector) {
    a[n].pos += offset;
    for p in a[n].ports.clone() {
        for e in a[p].outgoing.clone() {
            for b in a[e].bends.iter_mut() {
                *b += offset;
            }
            let junction_points = get_stored::<JunctionPoints>(&mut a[e].props);
            if let Some(mut jp) = junction_points {
                for v in jp.iter_mut() {
                    *v += offset;
                }
                a[e].props.set::<JunctionPoints>(Some(jp));
            }
            for l in a[e].labels.clone() {
                a[l].pos += offset;
            }
        }
    }
}

/// `moveGraphs(destGraph, sourceGraphs, offsetx, offsety)`.
pub(crate) fn move_graphs(
    a: &mut Arena,
    dest: GraphId,
    sources: &[GraphId],
    offsetx: f64,
    offsety: f64,
    placed: Option<GraphId>,
) {
    for &source in sources {
        move_graph(a, dest, source, offsetx, offsety, placed == Some(source));
    }
}

/// `moveGraph(destGraph, sourceGraph, offsetx, offsety)`.
/// With `placed`, the coordinates are already final (oracle replay).
pub(crate) fn move_graph(
    a: &mut Arena,
    dest: GraphId,
    source: GraphId,
    offsetx: f64,
    offsety: f64,
    placed: bool,
) {
    a[source].offset += KVector::new(offsetx, offsety);
    let graph_offset = a[source].offset;
    for n in a[source].layerless.clone() {
        if !placed {
            offset_node(a, n, graph_offset);
        }
        a[dest].layerless.push(n);
        a[n].graph = Some(dest);
    }
}

/// `offsetGraph(graph, offsetx, offsety)`.
pub(crate) fn offset_graph(a: &mut Arena, g: GraphId, offsetx: f64, offsety: f64) {
    let graph_offset = KVector::new(offsetx, offsety);
    for n in a[g].layerless.clone() {
        offset_node(a, n, graph_offset);
    }
}
