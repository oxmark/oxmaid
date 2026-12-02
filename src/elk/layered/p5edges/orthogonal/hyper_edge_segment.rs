//! `HyperEdgeSegment`: the "trunk" of a hyperedge (the vertical segment in
//! left-to-right layouts), with the coordinates where incoming and outgoing
//! connections enter and leave it.
//!
//! Java links segments and their dependencies by reference; here both live in
//! a [`SegmentArena`] and are addressed by [`SegId`] and [`DepId`].

use std::collections::HashMap;

use super::direction::base_routing_direction_strategy as strategy;
use super::direction::routing_direction::RoutingDirection;
use super::hyper_edge_segment_dependency::{DepId, HyperEdgeSegmentDependency};
use crate::elk::layered::graph::{Arena, PortId};

/// A [`HyperEdgeSegment`] in a [`SegmentArena`].
pub(crate) type SegId = usize;

/// `HyperEdgeSegment`.
#[derive(Clone, Debug)]
pub(crate) struct HyperEdgeSegment {
    /// The routing direction (Java keeps the routing strategy).
    pub direction: RoutingDirection,
    /// Ports represented by this hypernode.
    pub ports: Vec<PortId>,
    /// Mark value used for cycle breaking (also `compareTo`/`equals`).
    pub mark: i32,
    pub routing_slot: i32,
    pub start_position: f64,
    pub end_position: f64,
    /// Sorted coordinates where incoming connections enter this segment.
    pub incoming_connection_coordinates: Vec<f64>,
    /// Sorted coordinates where outgoing connections leave this segment.
    pub outgoing_connection_coordinates: Vec<f64>,
    pub outgoing_segment_dependencies: Vec<DepId>,
    pub out_dep_weight: i32,
    pub critical_out_dep_weight: i32,
    pub incoming_segment_dependencies: Vec<DepId>,
    pub in_dep_weight: i32,
    pub critical_in_dep_weight: i32,
    /// The other segment if this one results from a split.
    pub split_partner: Option<SegId>,
    /// The segment that caused this one to be split, if any.
    pub split_by: Option<SegId>,
}

impl HyperEdgeSegment {
    /// `new HyperEdgeSegment(routingStrategy)`.
    fn new(direction: RoutingDirection) -> Self {
        HyperEdgeSegment {
            direction,
            ports: Vec::new(),
            mark: 0,
            routing_slot: 0,
            start_position: f64::NAN,
            end_position: f64::NAN,
            incoming_connection_coordinates: Vec::new(),
            outgoing_connection_coordinates: Vec::new(),
            outgoing_segment_dependencies: Vec::new(),
            out_dep_weight: 0,
            critical_out_dep_weight: 0,
            incoming_segment_dependencies: Vec::new(),
            in_dep_weight: 0,
            critical_in_dep_weight: 0,
            split_partner: None,
            split_by: None,
        }
    }

    /// `getLength()`.
    pub fn get_length(&self) -> f64 {
        self.end_position - self.start_position
    }

    /// `representsHyperedge()`: whether this segment connects more than two ports.
    pub fn represents_hyperedge(&self) -> bool {
        self.incoming_connection_coordinates.len() + self.outgoing_connection_coordinates.len() > 2
    }

    /// `isDummy()`: whether this segment was introduced while splitting another one.
    pub fn is_dummy(&self) -> bool {
        self.split_partner.is_some() && self.split_by.is_none()
    }

    /// `recomputeExtent()`.
    pub fn recompute_extent(&mut self) {
        self.start_position = f64::NAN;
        self.end_position = f64::NAN;
        let inc = std::mem::take(&mut self.incoming_connection_coordinates);
        self.recompute_extent_of(&inc);
        self.incoming_connection_coordinates = inc;
        let out = std::mem::take(&mut self.outgoing_connection_coordinates);
        self.recompute_extent_of(&out);
        self.outgoing_connection_coordinates = out;
    }

    fn recompute_extent_of(&mut self, positions: &[f64]) {
        if let (Some(&first), Some(&last)) = (positions.first(), positions.last()) {
            self.start_position = if self.start_position.is_nan() {
                first
            } else {
                java_min(self.start_position, first)
            };
            self.end_position = if self.end_position.is_nan() {
                last
            } else {
                java_max(self.end_position, last)
            };
        }
    }
}

/// `Math.min` (NaN-propagating, unlike `f64::min`).
pub(crate) fn java_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a <= b {
        if a == b && a == 0.0 && (a.is_sign_negative() || b.is_sign_negative()) {
            -0.0
        } else {
            a
        }
    } else {
        b
    }
}

/// `Math.max` (NaN-propagating, unlike `f64::max`).
pub(crate) fn java_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a >= b {
        if a == b && a == 0.0 && (a.is_sign_positive() || b.is_sign_positive()) {
            0.0
        } else {
            a
        }
    } else {
        b
    }
}

/// `insertSorted`: inserts `value` unless an equal value is present.
fn insert_sorted(list: &mut Vec<f64>, value: f64) {
    let mut i = 0;
    while i < list.len() {
        // Java reads `floatValue()` here; GWT keeps it a double.
        let next = list[i];
        if next == value {
            return;
        } else if next > value {
            break;
        }
        i += 1;
    }
    list.insert(i, value);
}

/// The segments and dependencies of one routing run.
#[derive(Clone, Debug, Default)]
pub(crate) struct SegmentArena {
    pub segs: Vec<HyperEdgeSegment>,
    pub deps: Vec<HyperEdgeSegmentDependency>,
}

impl SegmentArena {
    /// `new HyperEdgeSegment(routingStrategy)`.
    pub fn new_segment(&mut self, direction: RoutingDirection) -> SegId {
        self.segs.push(HyperEdgeSegment::new(direction));
        self.segs.len() - 1
    }

    /// `addPortPositions(port, hyperEdgeSegmentMap)`: adds the positions of
    /// `port` and all ports connected to it.
    pub fn add_port_positions(
        &mut self,
        a: &Arena,
        s: SegId,
        port: PortId,
        map: &mut HashMap<PortId, SegId>,
    ) {
        map.insert(port, s);
        self.segs[s].ports.push(port);
        let direction = self.segs[s].direction;
        let port_pos = strategy::get_port_position_on_hyper_node(direction, a, port);

        if a[port].side == strategy::get_source_port_side(direction) {
            insert_sorted(&mut self.segs[s].incoming_connection_coordinates, port_pos);
        } else {
            insert_sorted(&mut self.segs[s].outgoing_connection_coordinates, port_pos);
        }

        self.segs[s].recompute_extent();

        for other in a.connected_ports(port) {
            if !map.contains_key(&other) {
                self.add_port_positions(a, s, other, map);
            }
        }
    }

    /// `simulateSplit()`: two new segments simulating this one and its split
    /// partner after a split, without the linking coordinates.
    pub fn simulate_split(&mut self, s: SegId) -> (SegId, SegId) {
        let direction = self.segs[s].direction;
        let new_split = self.new_segment(direction);
        let new_split_partner = self.new_segment(direction);

        let inc = self.segs[s].incoming_connection_coordinates.clone();
        let split_by = self.segs[s].split_by;
        let seg = &mut self.segs[new_split];
        seg.incoming_connection_coordinates.extend(inc);
        seg.split_by = split_by;
        seg.split_partner = Some(new_split_partner);
        seg.recompute_extent();

        let out = self.segs[s].outgoing_connection_coordinates.clone();
        let seg = &mut self.segs[new_split_partner];
        seg.outgoing_connection_coordinates.extend(out);
        seg.split_partner = Some(new_split);
        seg.recompute_extent();

        (new_split, new_split_partner)
    }

    /// `splitAt(splitPosition)`: splits the segment, moving its outgoing
    /// coordinates to the new split partner, and clears its dependencies.
    pub fn split_at(&mut self, s: SegId, split_position: f64) -> SegId {
        let direction = self.segs[s].direction;
        let partner = self.new_segment(direction);
        self.segs[s].split_partner = Some(partner);
        self.segs[partner].split_partner = Some(s);

        let out = std::mem::take(&mut self.segs[s].outgoing_connection_coordinates);
        self.segs[partner]
            .outgoing_connection_coordinates
            .extend(out);

        self.segs[s]
            .outgoing_connection_coordinates
            .push(split_position);
        self.segs[partner]
            .incoming_connection_coordinates
            .push(split_position);

        self.segs[s].recompute_extent();
        self.segs[partner].recompute_extent();

        while let Some(&d) = self.segs[s].incoming_segment_dependencies.first() {
            self.remove_dependency(d);
        }
        while let Some(&d) = self.segs[s].outgoing_segment_dependencies.first() {
            self.remove_dependency(d);
        }

        partner
    }
}
