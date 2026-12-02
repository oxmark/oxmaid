//! `SelfLoopPreProcessor`: installs a self loop holder on every node with
//! self loops and hides the self loops (and ports with only self loops)
//! from the rest of the algorithm.

use super::loops::self_loop_holder::{SelfLoopHolder, SelfLoopHolderProp};
use crate::elk::layered::graph::{Arena, GraphId, NodeId};
use crate::elk::layered::options::GraphProperties;
use crate::elk::layered::props::{GraphPropertiesProp, PortConstraintsProp};

/// `SelfLoopPreProcessor.process`.
pub(crate) fn process(a: &mut Arena, g: GraphId) {
    for n in a[g].layerless.clone() {
        if SelfLoopHolder::needs_self_loop_processing(a, n) {
            SelfLoopHolder::install(a, n);
            let mut h = a[n]
                .props
                .get::<SelfLoopHolderProp>()
                .expect("self loop holder");
            hide_self_loops(a, &h);
            hide_ports(a, n, &mut h);
            a[n].props.set::<SelfLoopHolderProp>(Some(h));
        }
    }
}

fn hide_self_loops(a: &mut Arena, h: &SelfLoopHolder) {
    for l in &h.sl_hyper_loops {
        for &e in &l.sl_edges {
            let le = h.sl_edges[e].l_edge;
            a.set_source(le, None);
            a.set_target(le, None);
        }
    }
}

fn hide_ports(a: &mut Arena, n: NodeId, h: &mut SelfLoopHolder) {
    let order_fixed = a[n].props.get::<PortConstraintsProp>().is_order_fixed();
    let hierarchy = a[n].nested.is_some_and(|ng| {
        a[ng]
            .props
            .get::<GraphPropertiesProp>()
            .contains(GraphProperties::ExternalPorts)
    });
    if order_fixed || hierarchy {
        return;
    }
    for p in &mut h.sl_ports {
        if p.had_only_self_loops {
            a.set_node(p.l_port, None);
            p.is_hidden = true;
            h.are_ports_hidden = true;
        }
    }
}
