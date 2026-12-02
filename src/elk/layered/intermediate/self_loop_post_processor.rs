//! `SelfLoopPostProcessor`: reconnects the hidden self loops, moves their
//! bend points to absolute coordinates and places their labels.

use super::loops::self_loop_holder::SelfLoopHolderProp;
use crate::elk::layered::graph::{Arena, GraphId};
use crate::elk::layered::options::NodeType;

/// `SelfLoopPostProcessor.process`.
pub(crate) fn process(a: &mut Arena, g: GraphId) {
    for n in a.layered_nodes(g) {
        if a[n].ty != NodeType::Normal || !a[n].props.has::<SelfLoopHolderProp>() {
            continue;
        }
        let h = a[n]
            .props
            .get::<SelfLoopHolderProp>()
            .expect("self loop holder");
        let pos = a[n].pos;
        for l in &h.sl_hyper_loops {
            for &e in &l.sl_edges {
                let se = &h.sl_edges[e];
                a.set_source(se.l_edge, Some(h.l_port(se.sl_source)));
                a.set_target(se.l_edge, Some(h.l_port(se.sl_target)));
                for b in &mut a[se.l_edge].bends {
                    *b += pos;
                }
            }
        }
        for l in &h.sl_hyper_loops {
            if let Some(labels) = &l.sl_labels {
                labels.apply_placement(a, pos);
            }
        }
    }
}
