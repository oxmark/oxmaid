//! `WestToEastRoutingStrategy`: vertical segments between layers, routed
//! from left to right.

use super::base_routing_direction_strategy::BaseRoutingDirectionStrategy;
use crate::elk::layered::graph::{Arena, PortId};
use crate::elk::layered::p5edges::orthogonal::hyper_edge_segment::{SegId, SegmentArena};
use crate::elk::layered::p5edges::orthogonal::orthogonal_routing_generator::TOLERANCE;
use crate::elk::math::KVector;

/// `getPortPositionOnHyperNode(port)`: the port's y coordinate.
pub(crate) fn get_port_position_on_hyper_node(a: &Arena, port: PortId) -> f64 {
    let n = a.port_node(port);
    a[n].pos.y + a[port].pos.y + a[port].anchor.y
}

/// `calculateBendPoints(segment, startPos, edgeSpacing)`.
pub(crate) fn calculate_bend_points(
    strategy: &mut BaseRoutingDirectionStrategy,
    a: &mut Arena,
    sa: &SegmentArena,
    segment: SegId,
    start_pos: f64,
    edge_spacing: f64,
) {
    let seg = &sa.segs[segment];
    if seg.is_dummy() {
        return;
    }

    let segment_x = start_pos + seg.routing_slot as f64 * edge_spacing;

    for &port in &seg.ports {
        let source_y = a.absolute_anchor(port).y;

        for edge in a[port].outgoing.clone() {
            if a.is_self_loop(edge) {
                continue;
            }
            let target = a.target(edge);
            let target_y = a.absolute_anchor(target).y;

            if (source_y - target_y).abs() > TOLERANCE {
                let mut current_x = segment_x;
                let mut current_segment = seg;

                let bend = KVector::new(current_x, source_y);
                a[edge].bends.push(bend);
                strategy.add_junction_point_if_necessary(a, edge, current_segment, bend, true);

                if let Some(partner) = seg.split_partner {
                    let partner = &sa.segs[partner];
                    let split_y = partner.incoming_connection_coordinates[0];

                    let bend = KVector::new(current_x, split_y);
                    a[edge].bends.push(bend);
                    strategy.add_junction_point_if_necessary(a, edge, current_segment, bend, true);

                    current_x = start_pos + partner.routing_slot as f64 * edge_spacing;
                    current_segment = partner;

                    let bend = KVector::new(current_x, split_y);
                    a[edge].bends.push(bend);
                    strategy.add_junction_point_if_necessary(a, edge, current_segment, bend, true);
                }

                let bend = KVector::new(current_x, target_y);
                a[edge].bends.push(bend);
                strategy.add_junction_point_if_necessary(a, edge, current_segment, bend, true);
            }
        }
    }
}
