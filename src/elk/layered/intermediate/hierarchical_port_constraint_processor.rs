//! `HierarchicalPortConstraintProcessor`: honours the port constraints of
//! compound nodes for their external port dummies. Eastern and western
//! dummies get in-layer successor constraints by position; northern and
//! southern dummies are replaced by new dummies in the layers next to the
//! nodes they connect to.

use std::cmp::Ordering;

use crate::elk::layered::graph::{Arena, GraphId, LayerId, NodeId};
use crate::elk::layered::options::{Alignment, NodeType, PortConstraints, PortSide};
use crate::elk::layered::props::*;

/// Index of the input port of a new north / south port dummy.
const DUMMY_INPUT_PORT: usize = 0;
/// Index of the output port of a new north / south port dummy.
const DUMMY_OUTPUT_PORT: usize = 1;

/// `HierarchicalPortConstraintProcessor.process`.
pub(crate) fn process(a: &mut Arena, layered_graph: GraphId) {
    process_eastern_and_western_port_dummies(a, layered_graph);
    process_northern_and_southern_port_dummies(a, layered_graph);
}

// ----- east / west hierarchical port dummies ---------------------------------

/// `NodeComparator` between two external port dummies: by
/// `PORT_RATIO_OR_POSITION`, ascending.
fn compare_positions(a: &Arena, node1: NodeId, node2: NodeId) -> Ordering {
    let node_pos1 = a[node1].props.get::<PortRatioOrPosition>();
    let node_pos2 = a[node2].props.get::<PortRatioOrPosition>();
    if node_pos1 == node_pos2 {
        Ordering::Equal
    } else if node_pos1 < node_pos2 {
        Ordering::Less
    } else {
        Ordering::Greater
    }
}

/// `processEasternAndWesternPortDummies(LGraph)`.
fn process_eastern_and_western_port_dummies(a: &mut Arena, layered_graph: GraphId) {
    // If the port constraints are not at least FIXED_ORDER, there's nothing to be done here
    if !a[layered_graph]
        .props
        .get::<PortConstraintsProp>()
        .is_order_fixed()
    {
        return;
    }
    let layers = a[layered_graph].layers.clone();
    process_eastern_and_western_port_dummies_of_layer(a, layers[0]);
    process_eastern_and_western_port_dummies_of_layer(a, layers[layers.len() - 1]);
}

/// `processEasternAndWesternPortDummies(Layer)`: chains the layer's eastern
/// and western external port dummies by in-layer successor constraints.
fn process_eastern_and_western_port_dummies_of_layer(a: &mut Arena, layer: LayerId) {
    // Java sorts all nodes with a comparator that puts external port dummies
    // first, sorted by position (stably), and stops at the first other node;
    // sorting only the external port dummies gives the same sequence.
    let mut nodes: Vec<NodeId> = a[layer]
        .nodes
        .iter()
        .copied()
        .filter(|&n| a[n].ty == NodeType::ExternalPort)
        .collect();
    nodes.sort_by(|&x, &y| compare_positions(a, x, y));

    let mut last_hierarchical_dummy: Option<NodeId> = None;
    for node in nodes {
        // only process dummies created for eastern or western external ports
        let external_port_side = a[node].props.get::<ExtPortSide>();
        if external_port_side != PortSide::West && external_port_side != PortSide::East {
            continue;
        }
        if let Some(last) = last_hierarchical_dummy {
            a[last]
                .props
                .get_mut::<InLayerSuccessorConstraints>()
                .push(node);
        }
        last_hierarchical_dummy = Some(node);
    }
}

// ----- north / south hierarchical port dummies -------------------------------

/// `processNorthernAndSouthernPortDummies`: replaces northern and southern
/// external port dummies by new dummies in the layers before and after the
/// nodes connected to them.
fn process_northern_and_southern_port_dummies(a: &mut Arena, layered_graph: GraphId) {
    // If the port constraints are not at least FIXED_SIDE, there's nothing to do here
    let port_constraints = a[layered_graph].props.get::<PortConstraintsProp>();
    if !port_constraints.is_side_fixed() {
        return;
    }

    let layers = a[layered_graph].layers.clone();

    // per layer (plus a possible new first and last layer): the dummy nodes
    // created for each original external port dummy's origin, and the list
    // of dummy nodes to add to the layer
    let mut ext_port_to_dummy_node_map: Vec<Vec<(Option<Origin>, NodeId)>> =
        vec![Vec::new(), Vec::new()];
    let mut new_dummy_nodes: Vec<Vec<NodeId>> = vec![Vec::new(), Vec::new()];

    // the original external port dummies (they must be removed from the layers later)
    let mut original_external_port_dummies: Vec<NodeId> = Vec::new();

    fn lookup(map: &[(Option<Origin>, NodeId)], key: Option<Origin>) -> Option<NodeId> {
        map.iter().find(|(k, _)| *k == key).map(|(_, n)| *n)
    }

    for (curr_layer_idx, &current_layer) in layers.iter().enumerate() {
        let prev_idx = curr_layer_idx;
        let next_idx = curr_layer_idx + 1;
        ext_port_to_dummy_node_map.push(Vec::new());
        new_dummy_nodes.push(Vec::new());

        for current_node in a[current_layer].nodes.clone() {
            if is_northern_or_southern_dummy(a, current_node) {
                // schedule for removal and move on to next node
                original_external_port_dummies.push(current_node);
                continue;
            }

            for edge in a.incoming_edges(current_node) {
                let source_node = a.source_node(edge);
                if !is_northern_or_southern_dummy(a, source_node) {
                    continue;
                }
                let origin = a[source_node].props.get::<OriginProp>();
                let prev_layer_dummy = match lookup(&ext_port_to_dummy_node_map[prev_idx], origin) {
                    Some(d) => d,
                    None => {
                        let d = create_dummy(a, layered_graph, source_node);
                        ext_port_to_dummy_node_map[prev_idx].push((origin, d));
                        new_dummy_nodes[prev_idx].push(d);
                        d
                    }
                };
                // reroute the edge
                let p = a[prev_layer_dummy].ports[DUMMY_OUTPUT_PORT];
                a.set_source(edge, Some(p));
            }

            for edge in a.outgoing_edges(current_node) {
                let target_node = a.target_node(edge);
                if !is_northern_or_southern_dummy(a, target_node) {
                    continue;
                }
                let origin = a[target_node].props.get::<OriginProp>();
                let next_layer_dummy = match lookup(&ext_port_to_dummy_node_map[next_idx], origin) {
                    Some(d) => d,
                    None => {
                        let d = create_dummy(a, layered_graph, target_node);
                        ext_port_to_dummy_node_map[next_idx].push((origin, d));
                        new_dummy_nodes[next_idx].push(d);
                        d
                    }
                };
                // reroute the edge
                let p = a[next_layer_dummy].ports[DUMMY_INPUT_PORT];
                a.set_target(edge, Some(p));
            }
        }
    }

    // add the newly created dummy nodes
    for (i, node_list) in new_dummy_nodes.iter().enumerate() {
        if node_list.is_empty() {
            continue;
        }
        let layer = if i == 0 {
            // a new first layer must be created
            let l = a.new_layer(layered_graph);
            a[layered_graph].layers.insert(0, l);
            l
        } else if i == ext_port_to_dummy_node_map.len() - 1 {
            // a new last layer must be created
            let l = a.new_layer(layered_graph);
            a[layered_graph].layers.push(l);
            l
        } else {
            a[layered_graph].layers[i - 1]
        };
        for &dummy in node_list {
            a.set_layer(dummy, Some(layer));
        }
    }

    // remove the original dummies; new dummy nodes have already been created for them
    for &original_dummy in &original_external_port_dummies {
        a.set_layer(original_dummy, None);
    }

    a[layered_graph]
        .props
        .set::<ExtPortReplacedDummies>(Some(original_external_port_dummies));
}

/// `isNorthernOrSouthernDummy`.
fn is_northern_or_southern_dummy(a: &Arena, node: NodeId) -> bool {
    if a[node].ty == NodeType::ExternalPort {
        let port_side = a[node].props.get::<ExtPortSide>();
        return port_side == PortSide::North || port_side == PortSide::South;
    }
    false
}

/// `createDummy`: a dummy standing for `original_dummy`, which its
/// `EXT_PORT_REPLACED_DUMMY` property points to.
fn create_dummy(a: &mut Arena, layered_graph: GraphId, original_dummy: NodeId) -> NodeId {
    let new_dummy = a.new_node(layered_graph);
    let props = a[original_dummy].props.clone();
    a[new_dummy].props.copy_from(&props);
    a[new_dummy]
        .props
        .set::<ExtPortReplacedDummy>(Some(original_dummy));
    a[new_dummy]
        .props
        .set::<PortConstraintsProp>(PortConstraints::FixedPos);
    a[new_dummy].props.set::<AlignmentProp>(Alignment::Center);
    a.set_type(NodeType::ExternalPort, new_dummy);

    let input_port = a.new_port();
    a.set_node(input_port, Some(new_dummy));
    a.set_side(input_port, PortSide::West);

    let output_port = a.new_port();
    a.set_node(output_port, Some(new_dummy));
    a.set_side(output_port, PortSide::East);

    new_dummy
}
