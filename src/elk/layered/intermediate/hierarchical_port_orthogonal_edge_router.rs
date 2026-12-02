//! `HierarchicalPortOrthogonalEdgeRouter`: routes the edges of northern and
//! southern external port dummies orthogonally and fixes the coordinates of
//! all external port dummies.

use crate::elk::layered::graph::{Arena, GraphId, LayerId, NodeId};
use crate::elk::layered::options::{
    NodeType, PortConstraints, PortLabelPlacement, PortSide, SizeConstraint,
};
use crate::elk::layered::p5edges::orthogonal::direction::routing_direction::RoutingDirection;
use crate::elk::layered::p5edges::orthogonal::orthogonal_routing_generator::OrthogonalRoutingGenerator;
use crate::elk::layered::props::*;
use crate::elk::math::KVector;

/// `HierarchicalPortOrthogonalEdgeRouter.process`.
pub(crate) fn process(a: &mut Arena, g: GraphId) {
    // northernExtPortEdgeRoutingHeight only matters within routeEdges.
    let north_south_dummies = restore_north_south_dummies(a, g);
    set_north_south_dummy_coordinates(a, g, &north_south_dummies);
    route_edges(a, g, &north_south_dummies);
    remove_temporary_north_south_dummies(a, g);
    fix_coordinates(a, g);
    correct_slanted_edge_segments(a, g);
}

// ----- Step 1: restore north / south dummies --------------------------------

/// `restoreNorthSouthDummies`: restores the external port dummies replaced by
/// the `HierarchicalPortConstraintProcessor` and connects them to their
/// replacements.
fn restore_north_south_dummies(a: &mut Arena, g: GraphId) -> Vec<NodeId> {
    let mut restored_dummies = Vec::new();

    if !a[g].props.has::<ExtPortReplacedDummies>() {
        return restored_dummies;
    }

    let replaced = a[g]
        .props
        .get::<ExtPortReplacedDummies>()
        .unwrap_or_default();
    for dummy in replaced {
        restore_dummy(a, dummy, g);
        restored_dummies.push(dummy);
    }

    for node in a.layered_nodes(g) {
        if a[node].ty != NodeType::ExternalPort {
            continue;
        }
        if let Some(replaced_dummy) = a[node].props.get::<ExtPortReplacedDummy>() {
            connect_node_to_dummy(a, node, replaced_dummy);
        }
    }

    let last = *a[g].layers.last().expect("layers");
    for &dummy in &restored_dummies {
        a.set_layer(dummy, Some(last));
    }

    restored_dummies
}

/// `restoreDummy`.
fn restore_dummy(a: &mut Arena, dummy: NodeId, g: GraphId) {
    let port_side = a[dummy].props.get::<ExtPortSide>();
    let dummy_port = a[dummy].ports[0];

    if port_side == PortSide::North {
        a.set_side(dummy_port, PortSide::South);
    } else if port_side == PortSide::South {
        a.set_side(dummy_port, PortSide::North);
    }

    if a[g]
        .props
        .get::<NodeSizeConstraints>()
        .contains(SizeConstraint::PortLabels)
    {
        let port_label_spacing_horizontal = a[dummy].props.get::<SpacingLabelPortHorizontal>();
        let port_label_spacing_vertical = a[dummy].props.get::<SpacingLabelPortVertical>();
        let label_label_spacing = a[dummy].props.get::<SpacingLabelLabel>();

        let port_label_placement = a[g].props.get::<PortLabelsPlacement>();
        if port_label_placement.contains(PortLabelPlacement::Inside) {
            let mut current_y = port_label_spacing_vertical;
            let x_center_relative_to_port = a[dummy].size.x / 2.0 - a[dummy_port].pos.x;
            for l in a[dummy_port].labels.clone() {
                a[l].pos.y = current_y;
                a[l].pos.x = x_center_relative_to_port - a[l].size.x / 2.0;
                current_y += a[l].size.y + label_label_spacing;
            }
        } else if port_label_placement.contains(PortLabelPlacement::Outside) {
            let x = port_label_spacing_horizontal + a[dummy].size.x - a[dummy_port].pos.x;
            for l in a[dummy_port].labels.clone() {
                a[l].pos.x = x;
            }
        }

        // Java runs NodeDimensionCalculation's NodeMarginCalculator on the
        // dummy here. Mermaid never creates northern or southern external
        // port dummies, so this is not ported.
        unimplemented!("HierarchicalPortOrthogonalEdgeRouter: node margins of restored dummies");
    }
}

/// `connectNodeToDummy`: connects `node` to the restored `dummy` through a
/// new port.
fn connect_node_to_dummy(a: &mut Arena, node: NodeId, dummy: NodeId) {
    let out_port = a.new_port();
    a.set_node(out_port, Some(node));
    let ext_port_side = a[node].props.get::<ExtPortSide>();
    a.set_side(out_port, ext_port_side);

    let in_port = a[dummy].ports[0];

    let edge = a.new_edge();
    a.set_source(edge, Some(out_port));
    a.set_target(edge, Some(in_port));
}

// ----- Step 2: north / south dummy coordinates ------------------------------

/// `setNorthSouthDummyCoordinates`.
fn set_north_south_dummy_coordinates(a: &mut Arena, g: GraphId, north_south_dummies: &[NodeId]) {
    let constraints = a[g].props.get::<PortConstraintsProp>();
    let graph_padding = a[g].padding;
    let graph_size = a[g].size;
    let graph_width = graph_size.x + graph_padding.left + graph_padding.right;
    let north_y = 0.0 - graph_padding.top - a[g].offset.y;
    let south_y = graph_size.y + graph_padding.top + graph_padding.bottom - a[g].offset.y;

    let mut northern_dummies = Vec::new();
    let mut southern_dummies = Vec::new();

    for &dummy in north_south_dummies {
        match constraints {
            PortConstraints::Free | PortConstraints::FixedSide | PortConstraints::FixedOrder => {
                calculate_north_south_dummy_positions(a, dummy);
            }
            PortConstraints::FixedRatio => {
                apply_north_south_dummy_ratio(a, dummy, graph_width);
                a.border_to_content_area(dummy, true, false);
            }
            PortConstraints::FixedPos => {
                apply_north_south_dummy_position(a, dummy);
                a.border_to_content_area(dummy, true, false);
                let x = a[dummy].pos.x + a[dummy].size.x / 2.0;
                a[g].size.x = a[g].size.x.max(x);
            }
            _ => {}
        }

        match a[dummy].props.get::<ExtPortSide>() {
            PortSide::North => {
                a[dummy].pos.y = north_y;
                northern_dummies.push(dummy);
            }
            PortSide::South => {
                a[dummy].pos.y = south_y;
                southern_dummies.push(dummy);
            }
            _ => {}
        }
    }

    match constraints {
        PortConstraints::Free | PortConstraints::FixedSide => {
            ensure_unique_positions(a, &northern_dummies, g);
            ensure_unique_positions(a, &southern_dummies, g);
        }
        PortConstraints::FixedOrder => {
            restore_proper_order(a, &northern_dummies, g);
            restore_proper_order(a, &southern_dummies, g);
        }
        _ => {}
    }
}

/// `calculateNorthSouthDummyPositions`: the mean position of the connected ports.
fn calculate_north_south_dummy_positions(a: &mut Arena, dummy: NodeId) {
    let dummy_in_port = a[dummy].ports[0];

    if a.port_degree(dummy_in_port) == 0 {
        a[dummy].pos.x = 0.0;
    } else {
        let mut pos_sum = 0.0;
        for p in a.connected_ports(dummy_in_port) {
            let n = a.port_node(p);
            pos_sum += a[n].pos.x + a[p].pos.x + a[p].anchor.x;
        }
        let offset = a[dummy].props.get::<PortAnchor>().map_or(0.0, |v| v.x);
        a[dummy].pos.x = pos_sum / a.port_degree(dummy_in_port) as f64 - offset;
    }
}

/// `applyNorthSouthDummyRatio`.
fn apply_north_south_dummy_ratio(a: &mut Arena, dummy: NodeId, width: f64) {
    let offset = a[dummy].props.get::<PortAnchor>().map_or(0.0, |v| v.x);
    a[dummy].pos.x = width * a[dummy].props.get::<PortRatioOrPosition>() - offset;
}

/// `applyNorthSouthDummyPosition`.
fn apply_north_south_dummy_position(a: &mut Arena, dummy: NodeId) {
    let offset = a[dummy].props.get::<PortAnchor>().map_or(0.0, |v| v.x);
    a[dummy].pos.x = a[dummy].props.get::<PortRatioOrPosition>() - offset;
}

/// `ensureUniquePositions`.
fn ensure_unique_positions(a: &mut Arena, dummies: &[NodeId], g: GraphId) {
    if dummies.is_empty() {
        return;
    }
    let mut dummy_array = dummies.to_vec();
    dummy_array.sort_by(|&x, &y| java_compare(a[x].pos.x, a[y].pos.x));
    assign_ascending_coordinates(a, &dummy_array, g);
}

/// `restoreProperOrder`.
fn restore_proper_order(a: &mut Arena, dummies: &[NodeId], g: GraphId) {
    if dummies.is_empty() {
        return;
    }
    let mut dummy_array = dummies.to_vec();
    dummy_array.sort_by(|&x, &y| {
        java_compare(
            a[x].props.get::<PortRatioOrPosition>(),
            a[y].props.get::<PortRatioOrPosition>(),
        )
    });
    assign_ascending_coordinates(a, &dummy_array, g);
}

/// `Double.compare`.
fn java_compare(x: f64, y: f64) -> std::cmp::Ordering {
    x.total_cmp(&y)
}

/// `assignAscendingCoordinates`: makes the x coordinates strictly ascending.
fn assign_ascending_coordinates(a: &mut Arena, dummies: &[NodeId], g: GraphId) {
    let spacing = a[g].props.get::<SpacingPortPort>();

    let d0 = dummies[0];
    let mut next_valid_coordinate = a[d0].pos.x + a[d0].size.x + a[d0].margin.right + spacing;

    for &d in &dummies[1..] {
        let current_size = a[d].size;
        let current_margin = a[d].margin;

        let delta = a[d].pos.x - current_margin.left - next_valid_coordinate;
        if delta < 0.0 {
            a[d].pos.x -= delta;
        }

        let x = a[d].pos.x + current_size.x;
        a[g].size.x = a[g].size.x.max(x);

        next_valid_coordinate = a[d].pos.x + current_size.x + current_margin.right + spacing;
    }
}

// ----- Step 3: edge routing -------------------------------------------------

/// `routeEdges`: routes northern and southern hierarchical port edges and
/// adjusts the graph's height and offset.
fn route_edges(a: &mut Arena, g: GraphId, north_south_dummies: &[NodeId]) {
    fn add(set: &mut Vec<NodeId>, n: NodeId) {
        if !set.contains(&n) {
            set.push(n);
        }
    }
    let mut northern_source_layer = Vec::new();
    let mut northern_target_layer = Vec::new();
    let mut southern_source_layer = Vec::new();
    let mut southern_target_layer = Vec::new();

    let node_spacing = a[g].props.get::<SpacingNodeNode>();
    let edge_spacing = a[g].props.get::<SpacingEdgeEdge>();

    for &dummy in north_south_dummies {
        let port_side = a[dummy].props.get::<ExtPortSide>();
        if port_side == PortSide::North {
            add(&mut northern_target_layer, dummy);
            for e in a.incoming_edges(dummy) {
                add(&mut northern_source_layer, a.source_node(e));
            }
        } else if port_side == PortSide::South {
            add(&mut southern_target_layer, dummy);
            for e in a.incoming_edges(dummy) {
                add(&mut southern_source_layer, a.source_node(e));
            }
        }
    }

    if !northern_source_layer.is_empty() {
        let mut routing_generator =
            OrthogonalRoutingGenerator::new(RoutingDirection::SouthToNorth, edge_spacing);
        let start = -node_spacing - a[g].offset.y;
        let slots = routing_generator.route_edges(
            a,
            g,
            Some(&northern_source_layer),
            Some(&northern_target_layer),
            start,
        );
        if slots > 0 {
            let northern_ext_port_edge_routing_height =
                node_spacing + (slots - 1) as f64 * edge_spacing;
            a[g].offset.y += northern_ext_port_edge_routing_height;
            a[g].size.y += northern_ext_port_edge_routing_height;
        }
    }

    if !southern_source_layer.is_empty() {
        let mut routing_generator =
            OrthogonalRoutingGenerator::new(RoutingDirection::NorthToSouth, edge_spacing);
        let start = a[g].size.y + node_spacing - a[g].offset.y;
        let slots = routing_generator.route_edges(
            a,
            g,
            Some(&southern_source_layer),
            Some(&southern_target_layer),
            start,
        );
        if slots > 0 {
            a[g].size.y += node_spacing + (slots - 1) as f64 * edge_spacing;
        }
    }
}

// ----- Step 4: remove temporary dummies -------------------------------------

/// `removeTemporaryNorthSouthDummies`: reconnects the edges of the temporary
/// dummies to the restored ones and removes the temporary dummies.
fn remove_temporary_north_south_dummies(a: &mut Arena, g: GraphId) {
    let mut nodes_to_remove = Vec::new();

    for node in a.layered_nodes(g) {
        if a[node].ty != NodeType::ExternalPort {
            continue;
        }
        if !a[node].props.has::<ExtPortReplacedDummy>() {
            continue;
        }

        let mut node_in_port = None;
        let mut node_out_port = None;
        let mut node_origin_port = None;
        for &p in &a[node].ports {
            match a[p].side {
                PortSide::West => node_in_port = Some(p),
                PortSide::East => node_out_port = Some(p),
                _ => node_origin_port = Some(p),
            }
        }
        let node_in_port = node_in_port.expect("in port");
        let node_out_port = node_out_port.expect("out port");
        let node_origin_port = node_origin_port.expect("origin port");

        let node_to_origin_edge = a[node_origin_port].outgoing[0];

        let mut incoming_edge_bend_points = a[node_to_origin_edge].bends.clone();
        let first_bend_point = a[node_origin_port].pos + a[node].pos;
        incoming_edge_bend_points.insert(0, first_bend_point);

        let mut outgoing_edge_bend_points: Vec<KVector> =
            a[node_to_origin_edge].bends.iter().rev().copied().collect();
        let last_bend_point = a[node_origin_port].pos + a[node].pos;
        outgoing_edge_bend_points.push(last_bend_point);

        let replaced_dummy = a[node]
            .props
            .get::<ExtPortReplacedDummy>()
            .expect("replaced dummy");
        let replaced_dummy_port = a[replaced_dummy].ports[0];

        for e in a[node_in_port].incoming.clone() {
            a.set_target(e, Some(replaced_dummy_port));
            a[e].bends.extend(incoming_edge_bend_points.iter().copied());
        }

        for e in a[node_out_port].outgoing.clone() {
            a.set_source(e, Some(replaced_dummy_port));
            a[e].bends
                .splice(0..0, outgoing_edge_bend_points.iter().copied());
        }

        a.set_source(node_to_origin_edge, None);
        a.set_target(node_to_origin_edge, None);

        nodes_to_remove.push(node);
    }

    for node in nodes_to_remove {
        a.set_layer(node, None);
    }
}

// ----- Step 5: fix dummy coordinates ----------------------------------------

/// `fixCoordinates(graph)`: east dummies are in the first layer, all others
/// in the last one.
fn fix_coordinates(a: &mut Arena, g: GraphId) {
    let constraints = a[g].props.get::<PortConstraintsProp>();
    let first = a[g].layers[0];
    let last = *a[g].layers.last().expect("layers");
    fix_layer_coordinates(a, first, constraints, g);
    fix_layer_coordinates(a, last, constraints, g);
}

/// `fixCoordinates(layer, constraints, graph)`.
fn fix_layer_coordinates(a: &mut Arena, layer: LayerId, constraints: PortConstraints, g: GraphId) {
    let padding = a[g].padding;
    let graph_actual_size = a.graph_actual_size(g);

    let mut new_actual_graph_height = graph_actual_size.y;

    for node in a[layer].nodes.clone() {
        if a[node].ty != NodeType::ExternalPort {
            continue;
        }

        let ext_port_side = a[node].props.get::<ExtPortSide>();
        let ext_port_size = a[node].props.get::<ExtPortSize>();
        let offset = a[g].offset;

        match ext_port_side {
            PortSide::East => a[node].pos.x = a[g].size.x + padding.right - offset.x,
            PortSide::West => a[node].pos.x = -offset.x - padding.left,
            _ => {}
        }

        let mut required_actual_graph_height = 0.0;

        if matches!(ext_port_side, PortSide::East | PortSide::West) {
            if constraints == PortConstraints::FixedRatio {
                let ratio = a[node].props.get::<PortRatioOrPosition>();
                let anchor = a[node].props.get::<PortAnchor>().expect("port anchor");
                a[node].pos.y = graph_actual_size.y * ratio - anchor.y;
                required_actual_graph_height = a[node].pos.y + ext_port_size.y;
                a.border_to_content_area(node, false, true);
            } else if constraints == PortConstraints::FixedPos {
                let anchor = a[node].props.get::<PortAnchor>().expect("port anchor");
                a[node].pos.y = a[node].props.get::<PortRatioOrPosition>() - anchor.y;
                required_actual_graph_height = a[node].pos.y + ext_port_size.y;
                a.border_to_content_area(node, false, true);
            }
        }

        new_actual_graph_height = new_actual_graph_height.max(required_actual_graph_height);
    }

    a[g].size.y += new_actual_graph_height - graph_actual_size.y;

    let offset = a[g].offset;
    for node in a[layer].nodes.clone() {
        if a[node].ty != NodeType::ExternalPort {
            continue;
        }
        match a[node].props.get::<ExtPortSide>() {
            PortSide::North => a[node].pos.y = -offset.y - padding.top,
            PortSide::South => a[node].pos.y = a[g].size.y + padding.bottom - offset.y,
            _ => {}
        }
    }
}

// ----- Step 6: slanted edge segment correction ------------------------------

/// `correctSlantedEdgeSegments(graph)`.
fn correct_slanted_edge_segments(a: &mut Arena, g: GraphId) {
    let first = a[g].layers[0];
    let last = *a[g].layers.last().expect("layers");
    correct_slanted_edge_segments_of(a, first);
    correct_slanted_edge_segments_of(a, last);
}

/// `correctSlantedEdgeSegments(layer)`: straightens the first and last
/// segments of edges incident to eastern and western dummies.
fn correct_slanted_edge_segments_of(a: &mut Arena, layer: LayerId) {
    for node in a[layer].nodes.clone() {
        if a[node].ty != NodeType::ExternalPort {
            continue;
        }
        let ext_port_side = a[node].props.get::<ExtPortSide>();
        if ext_port_side == PortSide::East || ext_port_side == PortSide::West {
            for e in a.connected_edges(node) {
                if a[e].bends.is_empty() {
                    continue;
                }
                let source_port = a.source(e);
                if a.port_node(source_port) == node {
                    let y = a.absolute_anchor(source_port).y;
                    a[e].bends[0].y = y;
                }
                let target_port = a.target(e);
                if a.port_node(target_port) == node {
                    let y = a.absolute_anchor(target_port).y;
                    let last = a[e].bends.len() - 1;
                    a[e].bends[last].y = y;
                }
            }
        }
    }
}
