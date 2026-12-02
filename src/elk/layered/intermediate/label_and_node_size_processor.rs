//! `LabelAndNodeSizeProcessor`: places node and port labels, sizes nodes
//! and places the labels of external port dummies.

use crate::elk::core::nodespacing::internal::node_context::get_cloneable;
use crate::elk::core::nodespacing::{l_graph_adapters, node_dimension_calculation};
use crate::elk::layered::graph::{Arena, GraphId, NodeId, PortId};
use crate::elk::layered::options::{
    EnumSet, GraphProperties, NodeType, PortLabelPlacement, PortSide,
};
use crate::elk::layered::props::{
    ExtPortSide, GraphPropertiesProp, PortLabelsPlacement, PortLabelsTreatAsGroup,
    SpacingLabelLabel, SpacingLabelPortHorizontal, SpacingLabelPortVertical,
};
use crate::elk::math::ElkRectangle;

/// `LabelAndNodeSizeProcessor.process`.
pub(crate) fn process(a: &mut Arena, g: GraphId) {
    node_dimension_calculation::calculate_label_and_node_sizes(
        a,
        &l_graph_adapters::adapt_filtered(g, true, true, |a, n| a[n].ty == NodeType::Normal),
    );

    // Labels of external port dummies are handled separately
    if get_cloneable::<GraphPropertiesProp>(&mut a[g].props)
        .contains(GraphProperties::ExternalPorts)
    {
        let port_label_placement = get_cloneable::<PortLabelsPlacement>(&mut a[g].props);
        let place_next_to_port =
            port_label_placement.contains(PortLabelPlacement::NextToPortIfPossible);
        let treat_as_group = a[g].props.get::<PortLabelsTreatAsGroup>();

        for layer in a[g].layers.clone() {
            for dummy in a[layer].nodes.clone() {
                if a[dummy].ty == NodeType::ExternalPort {
                    place_external_port_dummy_labels(
                        a,
                        dummy,
                        port_label_placement,
                        place_next_to_port,
                        treat_as_group,
                    );
                }
            }
        }
    }
}

/// Places the labels of an external port dummy so that the node margins
/// computed later reserve enough space for them.
fn place_external_port_dummy_labels(
    a: &mut Arena,
    dummy: NodeId,
    graph_port_label_placement: EnumSet<PortLabelPlacement>,
    place_next_to_port_if_possible: bool,
    treat_as_group: bool,
) {
    let label_port_spacing_horizontal = a[dummy].props.get::<SpacingLabelPortHorizontal>();
    let label_port_spacing_vertical = a[dummy].props.get::<SpacingLabelPortVertical>();
    let label_label_spacing = a[dummy].props.get::<SpacingLabelLabel>();

    let dummy_size = a[dummy].size;

    // External port dummies have exactly one port
    let dummy_port = a[dummy].ports[0];
    let dummy_port_pos = a[dummy_port].pos;

    let Some(mut port_label_box) = compute_port_label_box(a, dummy_port, label_label_spacing)
    else {
        return;
    };
    let first_label_height = |a: &Arena| a[a[dummy_port].labels[0]].size.y;

    if graph_port_label_placement.contains(PortLabelPlacement::Inside) {
        match a[dummy].props.get::<ExtPortSide>() {
            PortSide::North => {
                port_label_box.x = (dummy_size.x - port_label_box.width) / 2.0 - dummy_port_pos.x;
                port_label_box.y = label_port_spacing_vertical;
            }
            PortSide::South => {
                port_label_box.x = (dummy_size.x - port_label_box.width) / 2.0 - dummy_port_pos.x;
                port_label_box.y = -label_port_spacing_vertical - port_label_box.height;
            }
            PortSide::East => {
                if label_next_to_port(a, dummy_port, true, place_next_to_port_if_possible) {
                    let label_height = if treat_as_group {
                        port_label_box.height
                    } else {
                        first_label_height(a)
                    };
                    port_label_box.y = (dummy_size.y - label_height) / 2.0 - dummy_port_pos.y;
                } else {
                    port_label_box.y =
                        dummy_size.y + label_port_spacing_vertical - dummy_port_pos.y;
                }
                port_label_box.x = -label_port_spacing_horizontal - port_label_box.width;
            }
            PortSide::West => {
                if label_next_to_port(a, dummy_port, true, place_next_to_port_if_possible) {
                    let label_height = if treat_as_group {
                        port_label_box.height
                    } else {
                        first_label_height(a)
                    };
                    port_label_box.y = (dummy_size.y - label_height) / 2.0 - dummy_port_pos.y;
                } else {
                    port_label_box.y =
                        dummy_size.y + label_port_spacing_vertical - dummy_port_pos.y;
                }
                port_label_box.x = label_port_spacing_horizontal;
            }
            PortSide::Undefined => {}
        }
    } else if graph_port_label_placement.contains(PortLabelPlacement::Outside) {
        match a[dummy].props.get::<ExtPortSide>() {
            PortSide::North | PortSide::South => {
                port_label_box.x = dummy_port_pos.x + label_port_spacing_horizontal;
            }
            PortSide::East | PortSide::West => {
                if label_next_to_port(a, dummy_port, false, place_next_to_port_if_possible) {
                    let label_height = if treat_as_group {
                        port_label_box.height
                    } else {
                        first_label_height(a)
                    };
                    port_label_box.y = (dummy_size.y - label_height) / 2.0 - dummy_port_pos.y;
                } else {
                    port_label_box.y = dummy_port_pos.y + label_port_spacing_vertical;
                }
            }
            PortSide::Undefined => {}
        }
    }

    // Place the labels
    let mut current_y = port_label_box.y;
    for label in a[dummy_port].labels.clone() {
        a[label].pos.x = port_label_box.x;
        a[label].pos.y = current_y;
        current_y += a[label].size.y + label_label_spacing;
    }
}

/// The space required to place the labels, or `None` without labels.
fn compute_port_label_box(
    a: &Arena,
    dummy_port: PortId,
    label_label_spacing: f64,
) -> Option<ElkRectangle> {
    let labels = &a[dummy_port].labels;
    if labels.is_empty() {
        return None;
    }
    let mut result = ElkRectangle::default();
    for &label in labels {
        let label_size = a[label].size;
        result.width = f64::max(result.width, label_size.x);
        result.height += label_size.y;
    }
    result.height += (labels.len() - 1) as f64 * label_label_spacing;
    Some(result)
}

/// Whether the labels go next to the port rather than below it.
fn label_next_to_port(
    a: &Arena,
    dummy_port: PortId,
    inside_labels: bool,
    place_next_to_port_if_possible: bool,
) -> bool {
    if !place_next_to_port_if_possible {
        false
    } else if inside_labels {
        a[dummy_port].incoming.is_empty() && a[dummy_port].outgoing.is_empty()
    } else {
        !a[dummy_port].connected_to_external_nodes
    }
}
