//! `SelfLoopPortRestorer`: assigns sides to hidden self loop ports and
//! restores them to their nodes.

use super::loops::ordering::{port_restorer, port_side_assigner};
use super::loops::self_loop_holder::{SelfLoopHolder, SelfLoopHolderProp};
use crate::elk::layered::graph::{Arena, GraphId};
use crate::elk::layered::options::{NodeType, PortConstraints};
use crate::elk::layered::props::OriginalPortConstraints;

/// `SelfLoopPortRestorer.process`.
pub(crate) fn process(a: &mut Arena, g: GraphId) {
    for n in a.layered_nodes(g) {
        if a[n].ty != NodeType::Normal || !a[n].props.has::<SelfLoopHolderProp>() {
            continue;
        }
        let mut h = a[n]
            .props
            .get::<SelfLoopHolderProp>()
            .expect("self loop holder");
        process_node(a, &mut h);
        a[n].props.set::<SelfLoopHolderProp>(Some(h));
    }
}

fn process_node(a: &mut Arena, h: &mut SelfLoopHolder) {
    if h.are_ports_hidden {
        match a[h.l_node].props.get::<OriginalPortConstraints>() {
            Some(PortConstraints::Undefined) | Some(PortConstraints::Free) => {
                port_side_assigner::assign_port_sides(a, h);
                compute_self_loop_types(a, h);
                port_restorer::restore_ports(a, h);
            }
            Some(PortConstraints::FixedSide) => {
                compute_self_loop_types(a, h);
                port_restorer::restore_ports(a, h);
            }
            _ => {}
        }
    } else {
        compute_self_loop_types(a, h);
    }
}

fn compute_self_loop_types(a: &Arena, h: &mut SelfLoopHolder) {
    for i in 0..h.sl_hyper_loops.len() {
        h.compute_ports_per_side(a, i);
    }
}
