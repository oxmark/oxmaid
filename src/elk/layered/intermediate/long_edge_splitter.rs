//! `LongEdgeSplitter`: splits edges spanning more than one layer into chains
//! of edges through long edge dummy nodes, one per layer crossed.

use crate::elk::layered::graph::{Arena, EdgeId, GraphId, LayerId, NodeId};
use crate::elk::layered::options::{EdgeLabelPlacement, NodeType, PortConstraints, PortSide};
use crate::elk::layered::props::*;

/// `LongEdgeSplitter.process`.
pub(crate) fn process(a: &mut Arena, g: GraphId) {
    let layers = a[g].layers.clone();
    if layers.len() <= 2 {
        return;
    }
    for w in layers.windows(2) {
        let (layer, next_layer) = (w[0], w[1]);
        let mut i = 0;
        while i < a[layer].nodes.len() {
            let node = a[layer].nodes[i];
            for port in a[node].ports.clone() {
                for edge in a[port].outgoing.clone() {
                    let target_layer = a[a.target_node(edge)].layer;
                    if target_layer != Some(layer) && target_layer != Some(next_layer) {
                        let dummy = create_dummy_node(a, g, next_layer, edge);
                        split_edge(a, edge, dummy);
                    }
                }
            }
            i += 1;
        }
    }
}

fn create_dummy_node(a: &mut Arena, g: GraphId, target_layer: LayerId, edge: EdgeId) -> NodeId {
    let dummy = a.new_node(g);
    a[dummy].ty = NodeType::LongEdge;
    a[dummy].props.set::<OriginProp>(Some(Origin::Edge(edge)));
    a[dummy]
        .props
        .set::<PortConstraintsProp>(PortConstraints::FixedPos);
    a.set_layer(dummy, Some(target_layer));
    dummy
}

/// `LongEdgeSplitter.splitEdge`: lets `edge` end at a new input port of
/// `dummy` and returns the new edge from its new output port to the old target.
pub(crate) fn split_edge(a: &mut Arena, edge: EdgeId, dummy: NodeId) -> EdgeId {
    let old_edge_target = a.target(edge);

    let mut thickness = a[edge].props.get::<EdgeThickness>();
    if thickness < 0.0 {
        thickness = 0.0;
        a[edge].props.set::<EdgeThickness>(thickness);
    }
    a[dummy].size.y = thickness;
    let port_pos = (thickness / 2.0).floor();

    let dummy_input = a.new_port();
    a.set_side(dummy_input, PortSide::West);
    a.set_node(dummy_input, Some(dummy));
    a[dummy_input].pos.y = port_pos;

    let dummy_output = a.new_port();
    a.set_side(dummy_output, PortSide::East);
    a.set_node(dummy_output, Some(dummy));
    a[dummy_output].pos.y = port_pos;

    a.set_target(edge, Some(dummy_input));

    let dummy_edge = a.new_edge();
    let props = a[edge].props.clone();
    a[dummy_edge].props.copy_from(&props);
    a[dummy_edge].props.remove::<JunctionPoints>();
    a.set_source(dummy_edge, Some(dummy_output));
    a.set_target(dummy_edge, Some(old_edge_target));

    set_dummy_node_properties(a, dummy, edge, dummy_edge);
    move_head_labels(a, edge, dummy_edge);
    dummy_edge
}

fn set_dummy_node_properties(a: &mut Arena, dummy: NodeId, in_edge: EdgeId, out_edge: EdgeId) {
    let in_source = a.source_node(in_edge);
    let out_target = a.target_node(out_edge);
    if a[in_source].ty == NodeType::LongEdge {
        let (s, t, h) = (
            a[in_source].props.get::<LongEdgeSource>(),
            a[in_source].props.get::<LongEdgeTarget>(),
            a[in_source].props.get::<LongEdgeHasLabelDummies>(),
        );
        let p = &mut a[dummy].props;
        p.set::<LongEdgeSource>(s);
        p.set::<LongEdgeTarget>(t);
        p.set::<LongEdgeHasLabelDummies>(h);
    } else if a[in_source].ty == NodeType::Label || a[out_target].ty == NodeType::Label {
        let from = if a[in_source].ty == NodeType::Label {
            in_source
        } else {
            out_target
        };
        let (s, t) = (
            a[from].props.get::<LongEdgeSource>(),
            a[from].props.get::<LongEdgeTarget>(),
        );
        let p = &mut a[dummy].props;
        p.set::<LongEdgeSource>(s);
        p.set::<LongEdgeTarget>(t);
        p.set::<LongEdgeHasLabelDummies>(true);
    } else {
        let (s, t) = (a[in_edge].source, a[out_edge].target);
        let p = &mut a[dummy].props;
        p.set::<LongEdgeSource>(s);
        p.set::<LongEdgeTarget>(t);
    }
}

fn move_head_labels(a: &mut Arena, old_edge: EdgeId, new_edge: EdgeId) {
    let mut i = 0;
    while i < a[old_edge].labels.len() {
        let label = a[old_edge].labels[i];
        if a[label].props.get::<EdgeLabelsPlacement>() == EdgeLabelPlacement::Head {
            a[old_edge].labels.remove(i);
            a[new_edge].labels.push(label);
            if !a[label].props.has::<EndLabelEdge>() {
                a[label].props.set::<EndLabelEdge>(Some(old_edge));
            }
        } else {
            i += 1;
        }
    }
}
