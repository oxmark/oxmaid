//! `LayerConstraintPostprocessor`: moves FIRST and LAST nodes to the first
//! and last layers and restores the nodes hidden by
//! `LayerConstraintPreprocessor` in separate layers.

use crate::elk::layered::graph::{Arena, GraphId, LayerId, NodeId};
use crate::elk::layered::options::{LayerConstraint, NodeType};
use crate::elk::layered::props::*;

/// `LayerConstraintPostprocessor.process`.
pub(crate) fn process(a: &mut Arena, g: GraphId) {
    if !a[g].layers.is_empty() {
        let first_layer = a[g].layers[0];
        let last_layer = *a[g].layers.last().unwrap();
        let first_label_layer = a.new_layer(g);
        let last_label_layer = a.new_layer(g);
        move_first_and_last_nodes(
            a,
            g,
            first_layer,
            last_layer,
            first_label_layer,
            last_label_layer,
        );
        if !a[first_label_layer].nodes.is_empty() {
            a[g].layers.insert(0, first_label_layer);
        }
        if !a[last_label_layer].nodes.is_empty() {
            a[g].layers.push(last_label_layer);
        }
    }

    if a[g].props.has::<HiddenNodes>() {
        let first_separate = a.new_layer(g);
        let last_separate = a.new_layer(g);
        restore_hidden_nodes(a, g, first_separate, last_separate);
        if !a[first_separate].nodes.is_empty() {
            a[g].layers.insert(0, first_separate);
        }
        if !a[last_separate].nodes.is_empty() {
            a[g].layers.push(last_separate);
        }
    }
}

fn move_first_and_last_nodes(
    a: &mut Arena,
    g: GraphId,
    first_layer: LayerId,
    last_layer: LayerId,
    first_label_layer: LayerId,
    last_label_layer: LayerId,
) {
    for layer in a[g].layers.clone() {
        for node in a[layer].nodes.clone() {
            match a[node].props.get::<LayeringLayerConstraint>() {
                LayerConstraint::First => {
                    throw_up_unless_no_incoming_edges(a, node);
                    a.set_layer(node, Some(first_layer));
                    move_labels_to_label_layer(a, node, true, first_label_layer);
                }
                LayerConstraint::Last => {
                    throw_up_unless_no_outgoing_edges(a, node);
                    a.set_layer(node, Some(last_layer));
                    move_labels_to_label_layer(a, node, false, last_label_layer);
                }
                _ => {}
            }
        }
    }
    let layers = std::mem::take(&mut a[g].layers);
    a[g].layers = layers
        .into_iter()
        .filter(|&l| !a[l].nodes.is_empty())
        .collect();
}

fn move_labels_to_label_layer(a: &mut Arena, node: NodeId, incoming: bool, label_layer: LayerId) {
    let edges = if incoming {
        a.incoming_edges(node)
    } else {
        a.outgoing_edges(node)
    };
    for edge in edges {
        let possible_label_dummy = if incoming {
            a.source_node(edge)
        } else {
            a.target_node(edge)
        };
        if a[possible_label_dummy].ty == NodeType::Label {
            a.set_layer(possible_label_dummy, Some(label_layer));
        }
    }
}

fn restore_hidden_nodes(
    a: &mut Arena,
    g: GraphId,
    first_separate: LayerId,
    last_separate: LayerId,
) {
    let hidden = a[g].props.get::<HiddenNodes>().unwrap_or_default();
    for hidden_node in hidden {
        match a[hidden_node].props.get::<LayeringLayerConstraint>() {
            LayerConstraint::FirstSeparate => a.set_layer(hidden_node, Some(first_separate)),
            LayerConstraint::LastSeparate => a.set_layer(hidden_node, Some(last_separate)),
            _ => {}
        }
        for edge in a.connected_edges(hidden_node) {
            if a[edge].source.is_some() && a[edge].target.is_some() {
                continue;
            }
            let is_outgoing = a[edge].target.is_none();
            let opposite = a[edge].props.get::<OriginalOppositePort>();
            if is_outgoing {
                a.set_target(edge, opposite);
            } else {
                a.set_source(edge, opposite);
            }
        }
    }
}

fn throw_up_unless_no_incoming_edges(a: &Arena, node: NodeId) {
    for e in a.incoming_edges(node) {
        assert!(
            a[a.source_node(e)].ty == NodeType::Label,
            "a FIRST node has an incoming edge that does not come from a FIRST_SEPARATE node"
        );
    }
}

fn throw_up_unless_no_outgoing_edges(a: &Arena, node: NodeId) {
    for e in a.outgoing_edges(node) {
        assert!(
            a[a.target_node(e)].ty == NodeType::Label,
            "a LAST node has an outgoing edge that does not go to a LAST_SEPARATE node"
        );
    }
}
