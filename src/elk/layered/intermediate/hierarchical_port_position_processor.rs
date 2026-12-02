//! `HierarchicalPortPositionProcessor`: sets the y coordinate of external
//! port dummies representing eastern or western hierarchical ports.

use crate::elk::layered::graph::{Arena, GraphId, LayerId};
use crate::elk::layered::options::{NodeType, PortConstraints, PortSide};
use crate::elk::layered::props::*;

/// `HierarchicalPortPositionProcessor.process`.
pub(crate) fn process(a: &mut Arena, layered_graph: GraphId) {
    let layers = a[layered_graph].layers.clone();

    // EAST and WEST external port dummies can only be in the first or last layer
    if !layers.is_empty() {
        fix_coordinates(a, layers[0], layered_graph);
    }
    if layers.len() > 1 {
        fix_coordinates(a, layers[layers.len() - 1], layered_graph);
    }
}

/// `fixCoordinates`: fixes the y coordinates of external port dummies in `layer`.
fn fix_coordinates(a: &mut Arena, layer: LayerId, layered_graph: GraphId) {
    let port_constraints = a[layered_graph].props.get::<PortConstraintsProp>();
    if !(port_constraints.is_ratio_fixed() || port_constraints.is_pos_fixed()) {
        // if coordinates are free to be set, we're done
        return;
    }

    let graph_height = a.graph_actual_size(layered_graph).y;

    for node in a[layer].nodes.clone() {
        if a[node].ty != NodeType::ExternalPort {
            continue;
        }
        let ext_port_side = a[node].props.get::<ExtPortSide>();
        if ext_port_side != PortSide::East && ext_port_side != PortSide::West {
            continue;
        }

        let mut final_y_coordinate = a[node].props.get::<PortRatioOrPosition>();
        if port_constraints == PortConstraints::FixedRatio {
            // a ratio that must be multiplied with the graph's height
            final_y_coordinate *= graph_height;
        }

        // apply the node's new y coordinate
        let anchor = a[node].props.get::<PortAnchor>().expect("port anchor");
        a[node].pos.y = final_y_coordinate - anchor.y;
        a.border_to_content_area(node, false, true);
    }
}
