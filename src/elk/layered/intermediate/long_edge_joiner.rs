//! `LongEdgeJoiner`: removes long edge dummy nodes, joining the edges they
//! split back together.

use crate::elk::layered::graph::{Arena, GraphId, NodeId};
use crate::elk::layered::options::{NodeType, PortSide};
use crate::elk::layered::props::*;
use crate::elk::math::KVectorChain;

/// `LongEdgeJoiner.process`.
pub(crate) fn process(a: &mut Arena, g: GraphId) {
    let add_unnecessary_bendpoints = a[g].props.get::<UnnecessaryBendpoints>();
    for layer in a[g].layers.clone() {
        let mut i = 0;
        while i < a[layer].nodes.len() {
            let node = a[layer].nodes[i];
            if a[node].ty == NodeType::LongEdge {
                join_at(a, node, add_unnecessary_bendpoints);
                // The node keeps its layer reference, as in Java.
                a[layer].nodes.remove(i);
            } else {
                i += 1;
            }
        }
    }
}

/// `LongEdgeJoiner.joinAt`: joins the edges at `dummy`; the incoming edges
/// survive.
pub(crate) fn join_at(a: &mut Arena, dummy: NodeId, add_unnecessary_bendpoints: bool) {
    let input_port = a.ports_on_side(dummy, PortSide::West)[0];
    let output_port = a.ports_on_side(dummy, PortSide::East)[0];
    let mut edge_count = a[input_port].incoming.len();

    let unnecessary_bendpoint = a.absolute_anchor(a[dummy].ports[0]);

    // Edges with the same index in both lists belong to the same long edge.
    while edge_count > 0 {
        edge_count -= 1;
        let surviving = a[input_port].incoming[0];
        let dropped = a[output_port].outgoing[0];

        // Keep the surviving edge at the dropped edge's index (KIPRA-1670).
        let dropped_target = a.target(dropped);
        let index = a[dropped_target]
            .incoming
            .iter()
            .position(|&e| e == dropped)
            .expect("dropped edge in its target's list");
        a.set_target_at(surviving, Some(dropped_target), index);

        a.set_source(dropped, None);
        a.set_target(dropped, None);

        if add_unnecessary_bendpoints {
            a[surviving].bends.push(unnecessary_bendpoint);
        }
        let dropped_bends = a[dropped].bends.clone();
        a[surviving].bends.extend(dropped_bends);

        let dropped_labels = a[dropped].labels.clone();
        a[surviving].labels.extend(dropped_labels);

        // getProperty stores the (cloneable) default on both edges.
        a[surviving].props.get_mut::<JunctionPoints>();
        let dropped_jps = a[dropped].props.get_mut::<JunctionPoints>().clone();
        if let Some(dropped_jps) = dropped_jps {
            let surviving_jps = a[surviving]
                .props
                .get_mut::<JunctionPoints>()
                .get_or_insert_with(KVectorChain::new);
            surviving_jps.extend(dropped_jps);
        }
    }
}
