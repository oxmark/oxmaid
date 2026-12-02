//! `BaseRoutingDirectionStrategy`: the direction-dependent parts of the
//! orthogonal routing generator.

use super::routing_direction::RoutingDirection;
use super::{
    north_to_south_routing_strategy, south_to_north_routing_strategy, west_to_east_routing_strategy,
};
use crate::elk::layered::graph::{Arena, EdgeId, PortId};
use crate::elk::layered::options::PortSide;
use crate::elk::layered::p5edges::orthogonal::hyper_edge_segment::{SegId, SegmentArena};
use crate::elk::layered::p5edges::orthogonal::orthogonal_routing_generator::TOLERANCE;
use crate::elk::layered::props::JunctionPoints;
use crate::elk::math::KVector;

/// `BaseRoutingDirectionStrategy` with its concrete subclass.
#[derive(Clone, Debug)]
pub(crate) struct BaseRoutingDirectionStrategy {
    pub direction: RoutingDirection,
    /// Junction points created so far (a `HashSet<KVector>`).
    created_junction_points: Vec<KVector>,
}

impl BaseRoutingDirectionStrategy {
    /// `forRoutingDirection(direction)`.
    pub fn for_routing_direction(direction: RoutingDirection) -> Self {
        BaseRoutingDirectionStrategy {
            direction,
            created_junction_points: Vec::new(),
        }
    }

    /// `addJunctionPointIfNecessary`: adds a junction point unless the bend
    /// point is at one of the two ends of the hyperedge segment.
    pub fn add_junction_point_if_necessary(
        &mut self,
        a: &mut Arena,
        edge: EdgeId,
        segment: &crate::elk::layered::p5edges::orthogonal::hyper_edge_segment::HyperEdgeSegment,
        pos: KVector,
        vertical: bool,
    ) {
        let p = if vertical { pos.y } else { pos.x };

        if self.created_junction_points.contains(&pos) {
            return;
        }

        let point_inside_edge_segment = p > segment.start_position && p < segment.end_position;

        let mut point_at_segment_boundary = false;
        let inc = &segment.incoming_connection_coordinates;
        let out = &segment.outgoing_connection_coordinates;
        if let (Some(&inc_first), Some(&out_first), Some(&inc_last), Some(&out_last)) =
            (inc.first(), out.first(), inc.last(), out.last())
        {
            point_at_segment_boundary |=
                (p - inc_first).abs() < TOLERANCE && (p - out_first).abs() < TOLERANCE;
            point_at_segment_boundary |=
                (p - inc_last).abs() < TOLERANCE && (p - out_last).abs() < TOLERANCE;
        }

        if point_inside_edge_segment || point_at_segment_boundary {
            let jps = a[edge].props.get_mut::<JunctionPoints>();
            jps.get_or_insert_with(Vec::new).push(pos);
            self.created_junction_points.push(pos);
        }
    }

    /// `clearCreatedJunctionPoints()`.
    pub fn clear_created_junction_points(&mut self) {
        self.created_junction_points.clear();
    }

    /// `getPortPositionOnHyperNode(port)`.
    pub fn get_port_position_on_hyper_node(&self, a: &Arena, port: PortId) -> f64 {
        get_port_position_on_hyper_node(self.direction, a, port)
    }

    /// `getSourcePortSide()`.
    pub fn get_source_port_side(&self) -> PortSide {
        get_source_port_side(self.direction)
    }

    /// `getTargetPortSide()`.
    pub fn get_target_port_side(&self) -> PortSide {
        get_target_port_side(self.direction)
    }

    /// `calculateBendPoints(segment, startPos, edgeSpacing)`.
    pub fn calculate_bend_points(
        &mut self,
        a: &mut Arena,
        sa: &SegmentArena,
        segment: SegId,
        start_pos: f64,
        edge_spacing: f64,
    ) {
        match self.direction {
            RoutingDirection::WestToEast => west_to_east_routing_strategy::calculate_bend_points(
                self,
                a,
                sa,
                segment,
                start_pos,
                edge_spacing,
            ),
            RoutingDirection::NorthToSouth => {
                north_to_south_routing_strategy::calculate_bend_points(
                    self,
                    a,
                    sa,
                    segment,
                    start_pos,
                    edge_spacing,
                )
            }
            RoutingDirection::SouthToNorth => {
                south_to_north_routing_strategy::calculate_bend_points(
                    self,
                    a,
                    sa,
                    segment,
                    start_pos,
                    edge_spacing,
                )
            }
        }
    }
}

/// `getPortPositionOnHyperNode(port)` of the strategy for `direction`.
pub(crate) fn get_port_position_on_hyper_node(
    direction: RoutingDirection,
    a: &Arena,
    port: PortId,
) -> f64 {
    match direction {
        RoutingDirection::WestToEast => {
            west_to_east_routing_strategy::get_port_position_on_hyper_node(a, port)
        }
        RoutingDirection::NorthToSouth => {
            north_to_south_routing_strategy::get_port_position_on_hyper_node(a, port)
        }
        RoutingDirection::SouthToNorth => {
            south_to_north_routing_strategy::get_port_position_on_hyper_node(a, port)
        }
    }
}

/// `getSourcePortSide()` of the strategy for `direction`.
pub(crate) fn get_source_port_side(direction: RoutingDirection) -> PortSide {
    match direction {
        RoutingDirection::WestToEast => PortSide::East,
        RoutingDirection::NorthToSouth => PortSide::South,
        RoutingDirection::SouthToNorth => PortSide::North,
    }
}

/// `getTargetPortSide()` of the strategy for `direction`.
pub(crate) fn get_target_port_side(direction: RoutingDirection) -> PortSide {
    match direction {
        RoutingDirection::WestToEast => PortSide::West,
        RoutingDirection::NorthToSouth => PortSide::North,
        RoutingDirection::SouthToNorth => PortSide::South,
    }
}
