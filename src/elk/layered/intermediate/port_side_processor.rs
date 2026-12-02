//! `PortSideProcessor`: puts input ports on the west and output ports on the
//! east side of nodes whose port sides are not fixed.

use crate::elk::layered::graph::{Arena, GraphId, NodeId, PortId};
use crate::elk::layered::options::{PortConstraints, PortSide};
use crate::elk::layered::props::{ExtPortSide, PortConstraintsProp, PortDummy};

/// `PortSideProcessor.process`.
pub(crate) fn process(a: &mut Arena, g: GraphId) {
    for n in a[g].layerless.clone() {
        process_node(a, n);
    }
    for n in a.layered_nodes(g) {
        process_node(a, n);
    }
}

fn process_node(a: &mut Arena, node: NodeId) {
    if a[node].props.get::<PortConstraintsProp>().is_side_fixed() {
        for p in a[node].ports.clone() {
            if a[p].side == PortSide::Undefined {
                set_port_side(a, p);
            }
        }
    } else {
        for p in a[node].ports.clone() {
            set_port_side(a, p);
        }
        a[node]
            .props
            .set::<PortConstraintsProp>(PortConstraints::FixedSide);
    }
}

/// `PortSideProcessor.setPortSide`.
pub(crate) fn set_port_side(a: &mut Arena, port: PortId) {
    if let Some(dummy) = a[port].props.get::<PortDummy>() {
        let side = a[dummy].props.get::<ExtPortSide>();
        a.set_side(port, side);
    } else if a.port_net_flow(port) < 0 {
        a.set_side(port, PortSide::East);
    } else {
        a.set_side(port, PortSide::West);
    }
}
