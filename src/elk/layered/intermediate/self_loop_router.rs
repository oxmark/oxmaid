//! `SelfLoopRouter`: routes the self loops of each node and places their
//! labels.

use super::loops::routing::{
    label_placer, orthogonal_self_loop_router, routing_director, routing_slot_assigner,
};
use super::loops::self_loop_holder::SelfLoopHolderProp;
use crate::elk::layered::graph::{Arena, GraphId};
use crate::elk::layered::options::{EdgeRouting, NodeType};
use crate::elk::layered::props::EdgeRoutingProp;

/// `SelfLoopRouter.process`. The label manager (`LABEL_MANAGER`) is never set
/// by Mermaid and is not supported.
pub(crate) fn process(a: &mut Arena, g: GraphId) {
    let routing = a[g].props.get::<EdgeRoutingProp>();
    let polyline = match routing {
        EdgeRouting::Polyline => true,
        EdgeRouting::Splines => panic!("SplineSelfLoopRouter is not ported"),
        _ => false,
    };
    for n in a.layered_nodes(g) {
        if a[n].ty != NodeType::Normal || !a[n].props.has::<SelfLoopHolderProp>() {
            continue;
        }
        let mut h = a[n]
            .props
            .get::<SelfLoopHolderProp>()
            .expect("self loop holder");
        routing_director::determine_loop_routes(a, &mut h);
        label_placer::place_labels(a, &mut h);
        routing_slot_assigner::assign_routing_slots(a, &mut h);
        orthogonal_self_loop_router::route_self_loops(a, &mut h, polyline);
        a[n].props.set::<SelfLoopHolderProp>(Some(h));
    }
}
