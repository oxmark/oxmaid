//! `EdgeAndLayerConstraintEdgeReverser`: reverses the edges of nodes with
//! layer constraints so that FIRST nodes have only outgoing and LAST nodes only
//! incoming edges, and turns around feedback nodes with fixed port sides.

use crate::elk::layered::graph::{Arena, EdgeId, GraphId, NodeId};
use crate::elk::layered::options::{EdgeConstraint, LayerConstraint, NodeType, PortSide, PortType};
use crate::elk::layered::props::*;
use crate::elk::layered::util::reverse_edge;

/// `EdgeAndLayerConstraintEdgeReverser.process`.
pub(crate) fn process(a: &mut Arena, g: GraphId) {
    let remaining = handle_outer_nodes(a, g);
    handle_inner_nodes(a, g, &remaining);
}

/// The edge constraint a layer constraint asks for.
fn edge_constraint_for(lc: LayerConstraint) -> Option<EdgeConstraint> {
    match lc {
        LayerConstraint::First | LayerConstraint::FirstSeparate => {
            Some(EdgeConstraint::OutgoingOnly)
        }
        LayerConstraint::Last | LayerConstraint::LastSeparate => Some(EdgeConstraint::IncomingOnly),
        LayerConstraint::None => None,
    }
}

/// Sets the edge constraint and reverses edges; `false` if there is no constraint.
fn apply_constraint(a: &mut Arena, g: GraphId, node: NodeId, lc: LayerConstraint) -> bool {
    let Some(ec) = edge_constraint_for(lc) else {
        return false;
    };
    // Java sets OUTGOING_ONLY whatever the constraint.
    a[node]
        .props
        .set::<EdgeConstraintProp>(EdgeConstraint::OutgoingOnly);
    if ec == EdgeConstraint::IncomingOnly {
        reverse_edges(a, g, node, lc, PortType::Input);
    } else {
        reverse_edges(a, g, node, lc, PortType::Output);
    }
    true
}

fn handle_outer_nodes(a: &mut Arena, g: GraphId) -> Vec<NodeId> {
    let mut remaining = Vec::new();
    for node in a[g].layerless.clone() {
        let lc = a[node].props.get::<LayeringLayerConstraint>();
        if !apply_constraint(a, g, node, lc) {
            remaining.push(node);
        }
    }
    remaining
}

fn handle_inner_nodes(a: &mut Arena, g: GraphId, remaining: &[NodeId]) {
    for &node in remaining {
        let lc = a[node].props.get::<LayeringLayerConstraint>();
        if apply_constraint(a, g, node, lc) {
            continue;
        }
        // Fixed port sides with all ports reversed: probably a feedback node,
        // so reverse all its edges to make it a regular node.
        if a[node].props.get::<PortConstraintsProp>().is_side_fixed() && !a[node].ports.is_empty() {
            let mut all_ports_reversed = true;
            for &port in &a[node].ports {
                let flow = a.port_net_flow(port);
                let side = a[port].side;
                if !(side == PortSide::East && flow > 0 || side == PortSide::West && flow < 0) {
                    all_ports_reversed = false;
                    break;
                }
                for &e in &a[port].outgoing {
                    let lc = a[a.target_node(e)].props.get::<LayeringLayerConstraint>();
                    if lc == LayerConstraint::Last || lc == LayerConstraint::LastSeparate {
                        all_ports_reversed = false;
                        break;
                    }
                }
                for &e in &a[port].incoming {
                    let lc = a[a.source_node(e)].props.get::<LayeringLayerConstraint>();
                    if lc == LayerConstraint::First || lc == LayerConstraint::FirstSeparate {
                        all_ports_reversed = false;
                        break;
                    }
                }
            }
            if all_ports_reversed {
                reverse_edges(a, g, node, lc, PortType::Undefined);
            }
        }
    }
}

fn reverse_edges(
    a: &mut Arena,
    _g: GraphId,
    node: NodeId,
    node_layer_constraint: LayerConstraint,
    target_port_type: PortType,
) {
    for port in a[node].ports.clone() {
        if matches!(target_port_type, PortType::Input | PortType::Undefined) {
            for edge in a[port].outgoing.clone() {
                if can_reverse_outgoing_edge(a, node_layer_constraint, edge) {
                    reverse_edge(a, edge, true);
                }
            }
        }
        if matches!(target_port_type, PortType::Output | PortType::Undefined) {
            for edge in a[port].incoming.clone() {
                if can_reverse_incoming_edge(a, node_layer_constraint, edge) {
                    reverse_edge(a, edge, true);
                }
            }
        }
    }
}

fn can_reverse_outgoing_edge(a: &Arena, source_lc: LayerConstraint, edge: EdgeId) -> bool {
    if a[edge].props.get::<Reversed>() {
        return false;
    }
    let target = a.target_node(edge);
    if source_lc == LayerConstraint::Last && a[target].ty == NodeType::Label {
        return false;
    }
    a[target].props.get::<LayeringLayerConstraint>() != LayerConstraint::LastSeparate
}

fn can_reverse_incoming_edge(a: &Arena, target_lc: LayerConstraint, edge: EdgeId) -> bool {
    if a[edge].props.get::<Reversed>() {
        return false;
    }
    let source = a.source_node(edge);
    if target_lc == LayerConstraint::First && a[source].ty == NodeType::Label {
        return false;
    }
    a[source].props.get::<LayeringLayerConstraint>() != LayerConstraint::FirstSeparate
}
