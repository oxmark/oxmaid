//! `OrthogonalEdgeRouter`: phase 5, places the layers horizontally and routes
//! the edges between them orthogonally.

use super::orthogonal::direction::routing_direction::RoutingDirection;
use super::orthogonal::orthogonal_routing_generator::OrthogonalRoutingGenerator;
use crate::elk::layered::graph::{Arena, GraphId, NodeId};
use crate::elk::layered::options::{NodeType, PortSide};
use crate::elk::layered::props::{
    ExtPortSide, SpacingEdgeEdgeBetweenLayers, SpacingEdgeNodeBetweenLayers,
    SpacingNodeNodeBetweenLayers,
};
use crate::elk::layered::util::place_nodes_horizontally;

/// `PolylineEdgeRouter.PRED_EXTERNAL_WEST_OR_EAST_PORT`.
pub(crate) fn is_external_west_or_east_port(a: &Arena, node: NodeId) -> bool {
    let ext_port_side = a[node].props.get::<ExtPortSide>();
    a[node].ty == NodeType::ExternalPort
        && (ext_port_side == PortSide::West || ext_port_side == PortSide::East)
}

/// `OrthogonalEdgeRouter.process`.
pub(crate) fn process(a: &mut Arena, g: GraphId) {
    let node_node_spacing = a[g].props.get::<SpacingNodeNodeBetweenLayers>();
    let edge_edge_spacing = a[g].props.get::<SpacingEdgeEdgeBetweenLayers>();
    let edge_node_spacing = a[g].props.get::<SpacingEdgeNodeBetweenLayers>();

    let mut routing_generator =
        OrthogonalRoutingGenerator::new(RoutingDirection::WestToEast, edge_edge_spacing);
    // Java keeps this a float; elkjs computes in doubles.
    let mut xpos = 0.0f64;
    let layers = a[g].layers.clone();
    let mut layer_iter = layers.iter();
    let mut left_layer = None;
    let mut left_layer_nodes: Option<Vec<NodeId>> = None;

    loop {
        let right_layer = layer_iter.next().copied();
        let right_layer_nodes = right_layer.map(|l| a[l].nodes.clone());

        if let Some(l) = left_layer {
            place_nodes_horizontally(a, l, xpos);
            xpos += a[l].size.x;
        }

        let start_pos = if left_layer.is_none() {
            xpos
        } else {
            xpos + edge_node_spacing
        };
        let slots_count = routing_generator.route_edges(
            a,
            g,
            left_layer_nodes.as_deref(),
            right_layer_nodes.as_deref(),
            start_pos,
        );

        let is_left_layer_external = left_layer_nodes
            .as_ref()
            .is_none_or(|ns| ns.iter().all(|&n| is_external_west_or_east_port(a, n)));
        let is_right_layer_external = right_layer_nodes
            .as_ref()
            .is_none_or(|ns| ns.iter().all(|&n| is_external_west_or_east_port(a, n)));

        if slots_count > 0 {
            let mut routing_width = (slots_count - 1) as f64 * edge_edge_spacing;
            if left_layer.is_some() {
                routing_width += edge_node_spacing;
            }
            if right_layer.is_some() {
                routing_width += edge_node_spacing;
            }
            if routing_width < node_node_spacing
                && !is_left_layer_external
                && !is_right_layer_external
            {
                routing_width = node_node_spacing;
            }
            xpos += routing_width;
        } else if !is_left_layer_external && !is_right_layer_external {
            xpos += node_node_spacing;
        }

        left_layer = right_layer;
        left_layer_nodes = right_layer_nodes;
        if right_layer.is_none() {
            break;
        }
    }

    a[g].size.x = xpos;
}
