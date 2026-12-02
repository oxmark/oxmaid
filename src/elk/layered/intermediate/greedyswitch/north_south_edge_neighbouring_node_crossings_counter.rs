//! `NorthSouthEdgeNeighbouringNodeCrossingsCounter`: crossings caused by
//! north/south port dummies next to each other or next to long edge dummies.

use std::collections::HashMap;

use crate::elk::layered::graph::{Arena, NodeId, PortId};
use crate::elk::layered::options::{NodeType, PortSide};
use crate::elk::layered::p3order::counting::cross_min_util::{
    in_north_south_east_west_order, port_side_view,
};
use crate::elk::layered::p3order::counting::crossings_counter::origin_port;
use crate::elk::layered::props::{Origin, OriginProp, PortDummy};

/// `NorthSouthEdgeNeighbouringNodeCrossingsCounter`.
#[derive(Clone, Debug)]
pub(crate) struct NorthSouthEdgeNeighbouringNodeCrossingsCounter {
    upper_lower_crossings: i32,
    lower_upper_crossings: i32,
    port_positions: HashMap<PortId, i32>,
}

impl NorthSouthEdgeNeighbouringNodeCrossingsCounter {
    pub fn new(a: &Arena, nodes: &[NodeId]) -> Self {
        let mut c = NorthSouthEdgeNeighbouringNodeCrossingsCounter {
            upper_lower_crossings: 0,
            lower_upper_crossings: 0,
            port_positions: HashMap::new(),
        };
        for &node in nodes {
            c.set_port_ids_on(a, node, PortSide::South);
            c.set_port_ids_on(a, node, PortSide::North);
        }
        c
    }

    fn set_port_ids_on(&mut self, a: &Arena, node: NodeId, side: PortSide) {
        for (i, port) in in_north_south_east_west_order(a, node, side)
            .into_iter()
            .enumerate()
        {
            self.port_positions.insert(port, i as i32);
        }
    }

    /// `countCrossings`.
    pub fn count_crossings(&mut self, a: &Arena, upper: NodeId, lower: NodeId) {
        self.upper_lower_crossings = 0;
        self.lower_upper_crossings = 0;
        self.process_if_two_north_south_nodes(a, upper, lower);
        self.process_if_north_south_long_edge_dummy_crossing(a, upper, lower);
        self.process_if_normal_node_with_ns_ports_and_long_edge_dummy(a, upper, lower);
    }

    fn process_if_two_north_south_nodes(&mut self, a: &Arena, upper: NodeId, lower: NodeId) {
        if is_north_south(a, upper)
            && is_north_south(a, lower)
            && origin_of(a, upper) == origin_of(a, lower)
        {
            if is_north_of_normal_node(a, upper) {
                self.count_crossings_of_two_north_south_dummies(a, upper, lower);
            } else {
                self.count_crossings_of_two_north_south_dummies(a, lower, upper);
            }
        }
    }

    fn count_crossings_of_two_north_south_dummies(
        &mut self,
        a: &Arena,
        further: NodeId,
        closer: NodeId,
    ) {
        let degree_of_first = |n: NodeId, side: PortSide| {
            port_side_view(a, n, side)
                .first()
                .map_or(0, |&p| a.port_degree(p) as i32)
        };
        if self.origin_port_position_of(a, further) > self.origin_port_position_of(a, closer) {
            self.upper_lower_crossings = degree_of_first(closer, PortSide::East);
            self.lower_upper_crossings = degree_of_first(further, PortSide::West);
        } else {
            self.upper_lower_crossings = degree_of_first(closer, PortSide::West);
            self.lower_upper_crossings = degree_of_first(further, PortSide::East);
        }
    }

    fn process_if_north_south_long_edge_dummy_crossing(
        &mut self,
        a: &Arena,
        upper: NodeId,
        lower: NodeId,
    ) {
        if is_north_south(a, upper) && is_long_edge_dummy(a, lower) {
            if is_north_of_normal_node(a, upper) {
                self.upper_lower_crossings = 1;
            } else {
                self.lower_upper_crossings = 1;
            }
        } else if is_north_south(a, lower) && is_long_edge_dummy(a, upper) {
            if is_north_of_normal_node(a, lower) {
                self.lower_upper_crossings = 1;
            } else {
                self.upper_lower_crossings = 1;
            }
        }
    }

    fn process_if_normal_node_with_ns_ports_and_long_edge_dummy(
        &mut self,
        a: &Arena,
        upper: NodeId,
        lower: NodeId,
    ) {
        if is_normal(a, upper) && is_long_edge_dummy(a, lower) {
            self.upper_lower_crossings = number_of_north_south_edges(a, upper, PortSide::South);
            self.lower_upper_crossings = number_of_north_south_edges(a, upper, PortSide::North);
        }
        if is_normal(a, lower) && is_long_edge_dummy(a, upper) {
            self.upper_lower_crossings = number_of_north_south_edges(a, lower, PortSide::North);
            self.lower_upper_crossings = number_of_north_south_edges(a, lower, PortSide::South);
        }
    }

    fn origin_port_position_of(&self, a: &Arena, node: NodeId) -> i32 {
        let origin = origin_port_of(a, node);
        *self
            .port_positions
            .get(&origin)
            .expect("origin port position")
    }

    pub fn upper_lower_crossings(&self) -> i32 {
        self.upper_lower_crossings
    }

    pub fn lower_upper_crossings(&self) -> i32 {
        self.lower_upper_crossings
    }
}

fn number_of_north_south_edges(a: &Arena, node: NodeId, side: PortSide) -> i32 {
    port_side_view(a, node, side)
        .into_iter()
        .filter(|&p| a[p].props.get::<PortDummy>().is_some())
        .count() as i32
}

fn origin_port_of(a: &Arena, node: NodeId) -> PortId {
    origin_port(&a[a[node].ports[0]].props)
}

fn is_north_of_normal_node(a: &Arena, node: NodeId) -> bool {
    a[origin_port_of(a, node)].side == PortSide::North
}

fn origin_of(a: &Arena, node: NodeId) -> Option<NodeId> {
    match a[node].props.get::<OriginProp>() {
        Some(Origin::Node(n)) => Some(n),
        _ => None,
    }
}

fn is_long_edge_dummy(a: &Arena, node: NodeId) -> bool {
    a[node].ty == NodeType::LongEdge
}

fn is_north_south(a: &Arena, node: NodeId) -> bool {
    a[node].ty == NodeType::NorthSouthPort
}

fn is_normal(a: &Arena, node: NodeId) -> bool {
    a[node].ty == NodeType::Normal
}
