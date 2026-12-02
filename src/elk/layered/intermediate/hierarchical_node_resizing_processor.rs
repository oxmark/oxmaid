//! `HierarchicalNodeResizingProcessor`: removes the layers of a laid out
//! graph, applies its size constraints and, for a nested graph, transfers its
//! size and external port positions to its parent node.

use crate::elk::layered::graph::{Arena, GraphId, NodeId};
use crate::elk::layered::options::*;
use crate::elk::layered::props::*;
use crate::elk::layered::util::{get_external_port_position, resize_node};
use crate::elk::math::KVector;

/// `ElkUtil.DEFAULT_MIN_WIDTH`.
const DEFAULT_MIN_WIDTH: f64 = 20.0;
/// `ElkUtil.DEFAULT_MIN_HEIGHT`.
const DEFAULT_MIN_HEIGHT: f64 = 20.0;

/// `HierarchicalNodeResizingProcessor.process`.
pub(crate) fn process(a: &mut Arena, graph: GraphId) {
    for layer in a[graph].layers.clone() {
        let nodes = std::mem::take(&mut a[layer].nodes);
        a[graph].layerless.extend(nodes);
    }
    for node in a[graph].layerless.clone() {
        a.set_layer(node, None);
    }
    a[graph].layers.clear();
    resize_graph(a, graph);
    if let Some(parent) = a[graph].parent {
        graph_layout_to_node(a, parent, graph);
    }
}

/// `graphLayoutToNode`: transfers the layout of `lgraph` to its compound node.
fn graph_layout_to_node(a: &mut Arena, node: NodeId, lgraph: GraphId) {
    // process external ports
    for child_node in a[lgraph].layerless.clone() {
        if let Some(Origin::Port(port)) = a[child_node].props.get::<OriginProp>() {
            let size = a[port].size;
            let port_position = get_external_port_position(a, lgraph, child_node, size.x, size.y);
            a[port].pos.x = port_position.x;
            a[port].pos.y = port_position.y;
            let side = a[child_node].props.get::<ExtPortSide>();
            a.set_side(port, side);
        }
    }

    // set up the parent node
    let actual_graph_size = a.graph_actual_size(lgraph);
    if a[lgraph]
        .props
        .get_mut::<GraphPropertiesProp>()
        .contains(GraphProperties::ExternalPorts)
    {
        // ports have positions assigned
        a[node]
            .props
            .set::<PortConstraintsProp>(PortConstraints::FixedPos);
        let g = a.node_graph(node).expect("node graph");
        a[g].props
            .get_mut::<GraphPropertiesProp>()
            .insert(GraphProperties::NonFreePorts);
        resize_node(a, node, actual_graph_size, false, true);
    } else {
        // ports have not been positioned yet - leave this for the next layouter
        resize_node(a, node, actual_graph_size, true, true);
    }
}

/// `resizeGraph`: applies the size constraints of `lgraph`.
fn resize_graph(a: &mut Arena, lgraph: GraphId) {
    let size_constraint = *a[lgraph].props.get_mut::<NodeSizeConstraints>();
    let size_options = *a[lgraph].props.get_mut::<NodeSizeOptions>();

    let calculated_size = a.graph_actual_size(lgraph);
    let mut adjusted_size = calculated_size;

    if size_constraint.contains(SizeConstraint::MinimumSize) {
        let min_size = a[lgraph].props.get_mut::<NodeSizeMinimum>();

        // if minimum width or height are not set, maybe default to default values
        if size_options.contains(SizeOptions::DefaultMinimumSize) {
            if min_size.x <= 0.0 {
                min_size.x = DEFAULT_MIN_WIDTH;
            }
            if min_size.y <= 0.0 {
                min_size.y = DEFAULT_MIN_HEIGHT;
            }
        }
        let min_size = *min_size;

        adjusted_size.x = calculated_size.x.max(min_size.x);
        adjusted_size.y = calculated_size.y.max(min_size.y);
    }

    resize_graph_no_really_i_mean_it(a, lgraph, calculated_size, adjusted_size);
}

/// `resizeGraphNoReallyIMeanIt`: applies a new size to a graph, obeying its
/// content alignment and moving eastern and southern external ports.
fn resize_graph_no_really_i_mean_it(
    a: &mut Arena,
    lgraph: GraphId,
    old_size: KVector,
    new_size: KVector,
) {
    let content_alignment = *a[lgraph].props.get_mut::<ContentAlignmentProp>();

    // horizontal alignment
    if new_size.x > old_size.x {
        if content_alignment.contains(ContentAlignment::HCenter) {
            a[lgraph].offset.x += (new_size.x - old_size.x) / 2.0;
        } else if content_alignment.contains(ContentAlignment::HRight) {
            a[lgraph].offset.x += new_size.x - old_size.x;
        }
    }

    // vertical alignment
    if new_size.y > old_size.y {
        if content_alignment.contains(ContentAlignment::VCenter) {
            a[lgraph].offset.y += (new_size.y - old_size.y) / 2.0;
        } else if content_alignment.contains(ContentAlignment::VBottom) {
            a[lgraph].offset.y += new_size.y - old_size.y;
        }
    }

    // correct the position of eastern and southern hierarchical ports, if necessary
    if a[lgraph]
        .props
        .get_mut::<GraphPropertiesProp>()
        .contains(GraphProperties::ExternalPorts)
        && (new_size.x > old_size.x || new_size.y > old_size.y)
    {
        for node in a[lgraph].layerless.clone() {
            if a[node].ty == NodeType::ExternalPort {
                match a[node].props.get::<ExtPortSide>() {
                    PortSide::East => a[node].pos.x += new_size.x - old_size.x,
                    PortSide::South => a[node].pos.y += new_size.y - old_size.y,
                    _ => {}
                }
            }
        }
    }

    // actually apply the new size
    let padding = a[lgraph].padding;
    a[lgraph].size.x = new_size.x - padding.left - padding.right;
    a[lgraph].size.y = new_size.y - padding.top - padding.bottom;
}
