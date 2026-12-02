//! `HierarchicalPortDummySizeProcessor`: sets the widths of northern and
//! southern hierarchical port dummies so that the vertical segments of their
//! edges are spaced apart.

use crate::elk::layered::graph::{Arena, GraphId, NodeId};
use crate::elk::layered::options::{Alignment, NodeType, PortSide};
use crate::elk::layered::props::*;

/// `HierarchicalPortDummySizeProcessor.process`.
pub(crate) fn process(a: &mut Arena, layered_graph: GraphId) {
    let mut northern_dummies = Vec::new();
    let mut southern_dummies = Vec::new();

    // the width difference (this assumes CENTER node alignment)
    let edge_spacing = a[layered_graph].props.get::<SpacingEdgeEdgeBetweenLayers>();
    let delta = edge_spacing * 2.0;

    for layer in a[layered_graph].layers.clone() {
        northern_dummies.clear();
        southern_dummies.clear();

        // collect northern and southern hierarchical port dummies
        for &node in &a[layer].nodes {
            if a[node].ty == NodeType::ExternalPort {
                match a[node].props.get::<ExtPortSide>() {
                    PortSide::North => northern_dummies.push(node),
                    PortSide::South => southern_dummies.push(node),
                    _ => {}
                }
            }
        }

        set_widths(a, &northern_dummies, true, delta);
        set_widths(a, &southern_dummies, false, delta);
    }
}

/// `setWidths`: widens the nodes with increasing index if `top_down`, and the
/// other way round otherwise, and centers them in their layer.
fn set_widths(a: &mut Arena, nodes: &[NodeId], top_down: bool, delta: f64) {
    let mut current_width = 0.0;
    let mut step = delta;

    if !top_down {
        // start with the widest node, decreasing node size
        current_width = delta * (nodes.len() as f64 - 1.0);
        step *= -1.0;
    }

    for &node in nodes {
        a[node].props.set::<AlignmentProp>(Alignment::Center);
        a[node].size.x = current_width;

        // move eastern ports to the node's right border
        for port in a.ports_on_side(node, PortSide::East) {
            a[port].pos.x = current_width;
        }

        current_width += step;
    }
}
