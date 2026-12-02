//! `InLayerConstraintProcessor`: moves top-constrained nodes to the top and
//! bottom-constrained nodes to the bottom of their layers.

use crate::elk::layered::graph::{Arena, GraphId};
use crate::elk::layered::options::InLayerConstraint;
use crate::elk::layered::props::InLayerConstraintProp;

/// `InLayerConstraintProcessor.process`.
pub(crate) fn process(a: &mut Arena, g: GraphId) {
    for layer in a[g].layers.clone() {
        let mut top_insertion_index: i32 = -1;
        let mut bottom_constrained_nodes = Vec::new();

        let nodes = a[layer].nodes.clone();
        for (i, &node) in nodes.iter().enumerate() {
            let constraint = a[node].props.get::<InLayerConstraintProp>();

            if top_insertion_index == -1 {
                // See if this node is the first non-top-constrained node
                if constraint != InLayerConstraint::Top {
                    top_insertion_index = i as i32;
                }
            } else if constraint == InLayerConstraint::Top {
                // Move the node to the top insertion point
                a.set_layer(node, None);
                a.set_layer_at(node, top_insertion_index as usize, Some(layer));
                top_insertion_index += 1;
            }

            if constraint == InLayerConstraint::Bottom {
                bottom_constrained_nodes.push(node);
            }
        }

        // Append the bottom-constrained nodes
        for node in bottom_constrained_nodes {
            a.set_layer(node, None);
            a.set_layer(node, Some(layer));
        }
    }
}
