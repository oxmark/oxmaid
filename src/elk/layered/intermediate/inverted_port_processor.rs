//! `InvertedPortProcessor`: inserts dummy nodes for input ports on the east
//! side and output ports on the west side of nodes with fixed port sides.

use crate::elk::layered::graph::{Arena, EdgeId, GraphId, NodeId, PortId};
use crate::elk::layered::options::{EdgeLabelPlacement, NodeType, PortConstraints, PortSide};
use crate::elk::layered::props::{
    EdgeLabelsPlacement, EndLabelEdge, JunctionPoints, LongEdgeSource, LongEdgeTarget, Origin,
    OriginProp, PortConstraintsProp,
};

/// `InvertedPortProcessor.process`.
pub(crate) fn process(a: &mut Arena, g: GraphId) {
    let layers = a[g].layers.clone();
    let mut current: Option<crate::elk::layered::graph::LayerId> = None;
    let mut unassigned: Vec<NodeId> = Vec::new();
    for &layer in &layers {
        let previous = current;
        current = Some(layer);
        for n in unassigned.drain(..) {
            a.set_layer(n, previous);
        }
        for node in a[layer].nodes.clone() {
            if a[node].ty != NodeType::Normal {
                continue;
            }
            if !a[node].props.get::<PortConstraintsProp>().is_side_fixed() {
                continue;
            }
            // Guava's filtered views are evaluated lazily, port by port.
            for port in a[node].ports.clone() {
                if a[port].side == PortSide::East && !a[port].incoming.is_empty() {
                    for edge in a[port].incoming.clone() {
                        create_east_port_side_dummies(a, g, port, edge, &mut unassigned);
                    }
                }
            }
            for port in a[node].ports.clone() {
                if a[port].side == PortSide::West && !a[port].outgoing.is_empty() {
                    for edge in a[port].outgoing.clone() {
                        create_west_port_side_dummies(a, g, port, edge, &mut unassigned);
                    }
                }
            }
        }
    }
    for n in unassigned {
        a.set_layer(n, current);
    }
}

fn new_dummy(a: &mut Arena, g: GraphId, edge: EdgeId) -> (NodeId, PortId, PortId) {
    let dummy = a.new_node(g);
    a[dummy].ty = NodeType::LongEdge;
    a[dummy].props.set::<OriginProp>(Some(Origin::Edge(edge)));
    a[dummy]
        .props
        .set::<PortConstraintsProp>(PortConstraints::FixedPos);
    let input = a.new_port();
    a.set_node(input, Some(dummy));
    a.set_side(input, PortSide::West);
    let output = a.new_port();
    a.set_node(output, Some(dummy));
    a.set_side(output, PortSide::East);
    (dummy, input, output)
}

fn new_dummy_edge(a: &mut Arena, edge: EdgeId, source: PortId, target: PortId) -> EdgeId {
    let de = a.new_edge();
    let props = a[edge].props.clone();
    a[de].props.copy_from(&props);
    a[de].props.remove::<JunctionPoints>();
    a.set_source(de, Some(source));
    a.set_target(de, Some(target));
    de
}

/// Moves the head labels of `edge` to `dummy_edge`.
fn move_head_labels(a: &mut Arena, edge: EdgeId, dummy_edge: EdgeId) {
    let labels = std::mem::take(&mut a[edge].labels);
    let mut keep = Vec::new();
    for l in labels {
        if a[l].props.get::<EdgeLabelsPlacement>() == EdgeLabelPlacement::Head {
            if !a[l].props.has::<EndLabelEdge>() {
                a[l].props.set::<EndLabelEdge>(Some(edge));
            }
            a[dummy_edge].labels.push(l);
        } else {
            keep.push(l);
        }
    }
    a[edge].labels = keep;
}

fn create_east_port_side_dummies(
    a: &mut Arena,
    g: GraphId,
    eastward_port: PortId,
    edge: EdgeId,
    unassigned: &mut Vec<NodeId>,
) {
    if a.source_node(edge) == a.port_node(eastward_port) {
        return;
    }
    let (dummy, input, output) = new_dummy(a, g, edge);
    unassigned.push(dummy);
    a.set_target(edge, Some(input));
    let de = new_dummy_edge(a, edge, output, eastward_port);
    set_long_edge_source_and_target(a, dummy, input, output);
    move_head_labels(a, edge, de);
}

fn create_west_port_side_dummies(
    a: &mut Arena,
    g: GraphId,
    westward_port: PortId,
    edge: EdgeId,
    unassigned: &mut Vec<NodeId>,
) {
    if a.target_node(edge) == a.port_node(westward_port) {
        return;
    }
    let (dummy, input, output) = new_dummy(a, g, edge);
    unassigned.push(dummy);
    let original_target = a.target(edge);
    a.set_target(edge, Some(input));
    let de = new_dummy_edge(a, edge, output, original_target);
    move_head_labels(a, edge, de);
    set_long_edge_source_and_target(a, dummy, input, output);
}

/// `setLongEdgeSourceAndTarget`.
fn set_long_edge_source_and_target(a: &mut Arena, dummy: NodeId, input: PortId, output: PortId) {
    let source_port = a.source(a[input].incoming[0]);
    let source_node = a.port_node(source_port);
    let target_port = a.target(a[output].outgoing[0]);
    let target_node = a.port_node(target_port);
    let src = if a[source_node].ty == NodeType::LongEdge {
        a[source_node].props.get::<LongEdgeSource>()
    } else {
        Some(source_port)
    };
    match src {
        Some(p) => a[dummy].props.set::<LongEdgeSource>(Some(p)),
        None => {
            a[dummy].props.remove::<LongEdgeSource>();
        }
    }
    let tgt = if a[target_node].ty == NodeType::LongEdge {
        a[target_node].props.get::<LongEdgeTarget>()
    } else {
        Some(target_port)
    };
    match tgt {
        Some(p) => a[dummy].props.set::<LongEdgeTarget>(Some(p)),
        None => {
            a[dummy].props.remove::<LongEdgeTarget>();
        }
    }
}
