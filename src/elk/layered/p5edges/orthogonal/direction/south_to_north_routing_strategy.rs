//! `SouthToNorthRoutingStrategy`: horizontal segments, routed from bottom to top
//! (for external port dummies).

use super::base_routing_direction_strategy::BaseRoutingDirectionStrategy;
use crate::elk::layered::graph::{Arena, PortId};
use crate::elk::layered::p5edges::orthogonal::hyper_edge_segment::{SegId, SegmentArena};
use crate::elk::layered::p5edges::orthogonal::orthogonal_routing_generator::TOLERANCE;
use crate::elk::math::KVector;

/// `getPortPositionOnHyperNode(port)`: the port's x coordinate.
pub(crate) fn get_port_position_on_hyper_node(a: &Arena, port: PortId) -> f64 {
    let n = a.port_node(port);
    a[n].pos.x + a[port].pos.x + a[port].anchor.x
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

    let segment_y = start_pos - seg.routing_slot as f64 * edge_spacing;

    for &port in &seg.ports {
        let source_x = a.absolute_anchor(port).x;

        for edge in a[port].outgoing.clone() {
            if a.is_self_loop(edge) {
                continue;
            }
            let target = a.target(edge);
            let target_x = a.absolute_anchor(target).x;

            if (source_x - target_x).abs() > TOLERANCE {
                let mut current_y = segment_y;
                let mut current_segment = seg;

                let bend = KVector::new(source_x, current_y);
                a[edge].bends.push(bend);
                strategy.add_junction_point_if_necessary(a, edge, current_segment, bend, false);

                if let Some(partner) = seg.split_partner {
                    let partner = &sa.segs[partner];
                    let split_x = partner.incoming_connection_coordinates[0];

                    let bend = KVector::new(split_x, current_y);
                    a[edge].bends.push(bend);
                    strategy.add_junction_point_if_necessary(a, edge, current_segment, bend, false);

                    current_y = start_pos - partner.routing_slot as f64 * edge_spacing;
                    current_segment = partner;

                    let bend = KVector::new(split_x, current_y);
                    a[edge].bends.push(bend);
                    strategy.add_junction_point_if_necessary(a, edge, current_segment, bend, false);
                }

                let bend = KVector::new(target_x, current_y);
                a[edge].bends.push(bend);
                strategy.add_junction_point_if_necessary(a, edge, current_segment, bend, false);
            }
        }
    }
}
