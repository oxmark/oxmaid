//! `CrossingsCounter`: counts crossings with a binary indexed tree, between
//! two layers, within a layer side, and between north/south port edges.
//!
//! The port position array (`portPositions`, indexed by `LPort.id`) is shared
//! with other counters in Java, so it is passed to each method here.

use std::collections::BTreeMap;

use super::binary_indexed_tree::BinaryIndexedTree;
use super::cross_min_util::{in_north_south_east_west_order, port_side_view};
use crate::elk::layered::graph::{Arena, EdgeId, NodeId, PortId};
use crate::elk::layered::options::{NodeType, PortSide};
use crate::elk::layered::props::{InLayerLayoutUnit, Origin, OriginProp, PortDummy};

/// `CrossingsCounter`.
#[derive(Clone, Debug)]
pub(crate) struct CrossingsCounter {
    index_tree: BinaryIndexedTree,
    node_cardinalities: Vec<i32>,
}

impl Default for CrossingsCounter {
    fn default() -> Self {
        Self::new()
    }
}

fn position_of(a: &Arena, pp: &[i32], p: PortId) -> i32 {
    pp[a[p].id as usize]
}

fn other_end_of(a: &Arena, e: EdgeId, from: PortId) -> PortId {
    if Some(from) == a[e].source {
        a.target(e)
    } else {
        a.source(e)
    }
}

fn is_in_layer(a: &Arena, e: EdgeId) -> bool {
    a[a.source_node(e)].layer == a[a.target_node(e)].layer
}

fn is_port_self_loop(a: &Arena, e: EdgeId) -> bool {
    a[e].source == a[e].target
}

/// The origin port of a dummy's port (`(LPort) getProperty(ORIGIN)`).
pub(crate) fn origin_port(props: &crate::elk::layered::props::Props) -> PortId {
    match props.get::<OriginProp>() {
        Some(Origin::Port(p)) => p,
        o => panic!("origin is not a port: {o:?}"),
    }
}

/// `CrossingsCounter.getPorts`: east ports top-down are in port order,
/// west ports top-down reversed (and the opposite bottom-up).
fn get_ports(a: &Arena, n: NodeId, side: PortSide, top_down: bool) -> Vec<PortId> {
    let mut v = port_side_view(a, n, side);
    if side == PortSide::East {
        if !top_down {
            v.reverse();
        }
    } else if top_down {
        v.reverse();
    }
    v
}

impl CrossingsCounter {
    /// `new CrossingsCounter(portPositions)`.
    pub fn new() -> Self {
        CrossingsCounter {
            index_tree: BinaryIndexedTree::new(0),
            node_cardinalities: Vec::new(),
        }
    }

    // ----- public API ------------------------------------------------------

    /// `countCrossingsBetweenLayers`.
    pub fn count_crossings_between_layers(
        &mut self,
        a: &Arena,
        pp: &mut [i32],
        left: &[NodeId],
        right: &[NodeId],
    ) -> i32 {
        let ports = self.init_port_positions_counter_clockwise(a, pp, left, right);
        self.index_tree = BinaryIndexedTree::new(ports.len());
        self.count_crossings_on_ports(a, pp, &ports)
    }

    /// `countInLayerCrossingsOnSide`.
    pub fn count_in_layer_crossings_on_side(
        &mut self,
        a: &Arena,
        pp: &mut [i32],
        nodes: &[NodeId],
        side: PortSide,
    ) -> i32 {
        let ports = self.init_port_positions_for_in_layer_crossings(a, pp, nodes, side);
        self.count_in_layer_crossings_on_ports(a, pp, &ports)
    }

    /// `countNorthSouthPortCrossingsInLayer`.
    pub fn count_north_south_port_crossings_in_layer(
        &mut self,
        a: &Arena,
        pp: &mut [i32],
        layer: &[NodeId],
    ) -> i32 {
        let ports = self.init_positions_for_north_south_counting(a, pp, layer);
        self.index_tree = BinaryIndexedTree::new(ports.len());
        self.count_north_south_crossings_on_ports(a, pp, &ports)
    }

    /// `countCrossingsBetweenPortsInBothOrders`.
    pub fn count_crossings_between_ports_in_both_orders(
        &mut self,
        a: &Arena,
        pp: &mut [i32],
        upper: PortId,
        lower: PortId,
    ) -> (i32, i32) {
        let mut ports = self.connected_ports_sorted_by_position(a, pp, upper, lower);
        let upper_lower = self.count_crossings_on_ports(a, pp, &ports);
        self.index_tree.clear();
        Self::switch_ports(a, pp, upper, lower);
        ports.sort_by_key(|&x| position_of(a, pp, x));
        let lower_upper = self.count_crossings_on_ports(a, pp, &ports);
        self.index_tree.clear();
        Self::switch_ports(a, pp, lower, upper);
        (upper_lower, lower_upper)
    }

    /// `countInLayerCrossingsBetweenNodesInBothOrders`.
    pub fn count_in_layer_crossings_between_nodes_in_both_orders(
        &mut self,
        a: &Arena,
        pp: &mut [i32],
        upper: NodeId,
        lower: NodeId,
        side: PortSide,
    ) -> (i32, i32) {
        let mut ports = self.connected_in_layer_ports_sorted_by_position(a, pp, upper, lower, side);
        let upper_lower = self.count_in_layer_crossings_on_ports(a, pp, &ports);
        self.switch_nodes(a, pp, upper, lower, side);
        self.index_tree.clear();
        ports.sort_by_key(|&x| position_of(a, pp, x));
        let lower_upper = self.count_in_layer_crossings_on_ports(a, pp, &ports);
        self.switch_nodes(a, pp, lower, upper, side);
        self.index_tree.clear();
        (upper_lower, lower_upper)
    }

    /// `initForCountingBetween`.
    pub fn init_for_counting_between(
        &mut self,
        a: &Arena,
        pp: &mut [i32],
        left: &[NodeId],
        right: &[NodeId],
    ) {
        let ports = self.init_port_positions_counter_clockwise(a, pp, left, right);
        self.index_tree = BinaryIndexedTree::new(ports.len());
    }

    /// `initPortPositionsForInLayerCrossings`.
    pub fn init_port_positions_for_in_layer_crossings(
        &mut self,
        a: &Arena,
        pp: &mut [i32],
        nodes: &[NodeId],
        side: PortSide,
    ) -> Vec<PortId> {
        let mut ports = Vec::new();
        self.init_positions(a, pp, nodes, &mut ports, side, true, true);
        self.index_tree = BinaryIndexedTree::new(ports.len());
        ports
    }

    /// `switchPorts`.
    pub fn switch_ports(a: &Arena, pp: &mut [i32], top: PortId, bottom: PortId) {
        let (t, b) = (a[top].id as usize, a[bottom].id as usize);
        pp.swap(t, b);
    }

    /// `switchNodes`.
    pub fn switch_nodes(
        &mut self,
        a: &Arena,
        pp: &mut [i32],
        was_upper: NodeId,
        was_lower: NodeId,
        side: PortSide,
    ) {
        for p in in_north_south_east_west_order(a, was_upper, side) {
            pp[a[p].id as usize] =
                position_of(a, pp, p) + self.node_cardinalities[a[was_lower].id as usize];
        }
        for p in in_north_south_east_west_order(a, was_lower, side) {
            pp[a[p].id as usize] =
                position_of(a, pp, p) - self.node_cardinalities[a[was_upper].id as usize];
        }
    }

    // ----- private API -----------------------------------------------------

    fn connected_in_layer_ports_sorted_by_position(
        &self,
        a: &Arena,
        pp: &[i32],
        upper: NodeId,
        lower: NodeId,
        side: PortSide,
    ) -> Vec<PortId> {
        // TreeSet ordered by position: the first port of a position wins.
        let mut ports: BTreeMap<i32, PortId> = BTreeMap::new();
        for node in [upper, lower] {
            for port in in_north_south_east_west_order(a, node, side) {
                for e in a.port_connected_edges(port) {
                    if !a.is_self_loop(e) {
                        ports.entry(position_of(a, pp, port)).or_insert(port);
                        if is_in_layer(a, e) {
                            let o = other_end_of(a, e, port);
                            ports.entry(position_of(a, pp, o)).or_insert(o);
                        }
                    }
                }
            }
        }
        ports.into_values().collect()
    }

    fn connected_ports_sorted_by_position(
        &self,
        a: &Arena,
        pp: &[i32],
        upper: PortId,
        lower: PortId,
    ) -> Vec<PortId> {
        let mut ports: BTreeMap<i32, PortId> = BTreeMap::new();
        for port in [upper, lower] {
            ports.entry(position_of(a, pp, port)).or_insert(port);
            for e in a.port_connected_edges(port) {
                if !is_port_self_loop(a, e) {
                    let o = other_end_of(a, e, port);
                    ports.entry(position_of(a, pp, o)).or_insert(o);
                }
            }
        }
        ports.into_values().collect()
    }

    fn count_crossings_on_ports(&mut self, a: &Arena, pp: &[i32], ports: &[PortId]) -> i32 {
        let mut crossings = 0;
        let mut ends: Vec<i32> = Vec::new();
        for &port in ports {
            self.index_tree.remove_all(position_of(a, pp, port));
            for e in a.port_connected_edges(port) {
                let end = position_of(a, pp, other_end_of(a, e, port));
                if end > position_of(a, pp, port) {
                    crossings += self.index_tree.rank(end);
                    ends.push(end);
                }
            }
            while let Some(end) = ends.pop() {
                self.index_tree.add(end);
            }
        }
        crossings
    }

    fn count_in_layer_crossings_on_ports(
        &mut self,
        a: &Arena,
        pp: &[i32],
        ports: &[PortId],
    ) -> i32 {
        let mut crossings = 0;
        let mut ends: Vec<i32> = Vec::new();
        for &port in ports {
            self.index_tree.remove_all(position_of(a, pp, port));
            let mut num_between_layer_edges = 0;
            for e in a.port_connected_edges(port) {
                if is_in_layer(a, e) {
                    let end = position_of(a, pp, other_end_of(a, e, port));
                    if end > position_of(a, pp, port) {
                        crossings += self.index_tree.rank(end);
                        ends.push(end);
                    }
                } else {
                    num_between_layer_edges += 1;
                }
            }
            crossings += self.index_tree.size() * num_between_layer_edges;
            while let Some(end) = ends.pop() {
                self.index_tree.add(end);
            }
        }
        crossings
    }

    fn count_north_south_crossings_on_ports(
        &mut self,
        a: &Arena,
        pp: &[i32],
        ports: &[PortId],
    ) -> i32 {
        let mut crossings = 0;
        let mut ends: Vec<i32> = Vec::new();
        let mut targets_and_degrees: Vec<(PortId, i32)> = Vec::new();
        for &port in ports {
            self.index_tree.remove_all(position_of(a, pp, port));
            targets_and_degrees.clear();
            let node = a.port_node(port);
            match a[node].ty {
                NodeType::Normal => {
                    let dummy = a[port].props.get::<PortDummy>().expect("port dummy");
                    for &p in &a[dummy].ports {
                        targets_and_degrees.push((p, a.port_degree(p) as i32));
                    }
                }
                NodeType::LongEdge => {
                    if let Some(&p) = a[node].ports.iter().find(|&&p| p != port) {
                        targets_and_degrees.push((p, a.port_degree(p) as i32));
                    }
                }
                NodeType::NorthSouthPort => {
                    let dummy_port = origin_port(&a[port].props);
                    targets_and_degrees.push((dummy_port, a.port_degree(port) as i32));
                }
                _ => {}
            }
            for &(target, degree) in &targets_and_degrees {
                let end = position_of(a, pp, target);
                if end > position_of(a, pp, port) {
                    crossings += self.index_tree.rank(end) * degree;
                    ends.push(end);
                }
            }
            while let Some(end) = ends.pop() {
                self.index_tree.add(end);
            }
        }
        crossings
    }

    #[allow(clippy::too_many_arguments)]
    fn init_positions(
        &mut self,
        a: &Arena,
        pp: &mut [i32],
        nodes: &[NodeId],
        ports: &mut Vec<PortId>,
        side: PortSide,
        top_down: bool,
        get_cardinalities: bool,
    ) {
        let mut num_ports = ports.len() as i32;
        if get_cardinalities {
            self.node_cardinalities = vec![0; nodes.len()];
        }
        let order: Vec<usize> = if top_down {
            (0..nodes.len()).collect()
        } else {
            (0..nodes.len()).rev().collect()
        };
        for i in order {
            let node = nodes[i];
            let node_ports = get_ports(a, node, side, top_down);
            if get_cardinalities {
                self.node_cardinalities[a[node].id as usize] = node_ports.len() as i32;
            }
            for &p in &node_ports {
                pp[a[p].id as usize] = num_ports;
                num_ports += 1;
            }
            ports.extend(node_ports);
        }
    }

    fn init_port_positions_counter_clockwise(
        &mut self,
        a: &Arena,
        pp: &mut [i32],
        left: &[NodeId],
        right: &[NodeId],
    ) -> Vec<PortId> {
        let mut ports = Vec::new();
        self.init_positions(a, pp, left, &mut ports, PortSide::East, true, false);
        self.init_positions(a, pp, right, &mut ports, PortSide::West, false, false);
        ports
    }

    fn init_positions_for_north_south_counting(
        &mut self,
        a: &Arena,
        pp: &mut [i32],
        nodes: &[NodeId],
    ) -> Vec<PortId> {
        const INDEXING_SIDE: PortSide = PortSide::West;
        const STACK_SIDE: PortSide = PortSide::East;
        let mut ports: Vec<PortId> = Vec::new();
        let mut stack: Vec<NodeId> = Vec::new();
        let mut last_layout_unit: Option<NodeId> = None;
        let mut index = 0;
        for &current in nodes {
            if is_layout_unit_changed(a, last_layout_unit, current) {
                index = empty_stack(a, pp, &mut stack, &mut ports, STACK_SIDE, index);
            }
            if a[current].props.has::<InLayerLayoutUnit>() {
                last_layout_unit = a[current].props.get::<InLayerLayoutUnit>();
            }
            match a[current].ty {
                NodeType::Normal => {
                    for p in north_south_ports_with_incident_edges(a, current, PortSide::North) {
                        pp[a[p].id as usize] = index;
                        index += 1;
                        ports.push(p);
                    }
                    index = empty_stack(a, pp, &mut stack, &mut ports, STACK_SIDE, index);
                    for p in north_south_ports_with_incident_edges(a, current, PortSide::South) {
                        pp[a[p].id as usize] = index;
                        index += 1;
                        ports.push(p);
                    }
                }
                NodeType::NorthSouthPort => {
                    let v = port_side_view(a, current, INDEXING_SIDE);
                    if !v.is_empty() {
                        let p = v[0];
                        pp[a[p].id as usize] = index;
                        index += 1;
                        ports.push(p);
                    }
                    if !port_side_view(a, current, STACK_SIDE).is_empty() {
                        stack.push(current);
                    }
                }
                NodeType::LongEdge => {
                    for p in port_side_view(a, current, PortSide::West) {
                        pp[a[p].id as usize] = index;
                        index += 1;
                        ports.push(p);
                    }
                    for _ in port_side_view(a, current, PortSide::East) {
                        stack.push(current);
                    }
                }
                _ => {}
            }
        }
        empty_stack(a, pp, &mut stack, &mut ports, STACK_SIDE, index);
        ports
    }
}

fn empty_stack(
    a: &Arena,
    pp: &mut [i32],
    stack: &mut Vec<NodeId>,
    ports: &mut Vec<PortId>,
    side: PortSide,
    start: i32,
) -> i32 {
    let mut index = start;
    while let Some(dummy) = stack.pop() {
        let p = port_side_view(a, dummy, side)[0];
        pp[a[p].id as usize] = index;
        index += 1;
        ports.push(p);
    }
    index
}

fn north_south_ports_with_incident_edges(a: &Arena, n: NodeId, side: PortSide) -> Vec<PortId> {
    port_side_view(a, n, side)
        .into_iter()
        .filter(|&p| a[p].props.has::<PortDummy>())
        .collect()
}

fn is_layout_unit_changed(a: &Arena, last_unit: Option<NodeId>, node: NodeId) -> bool {
    let Some(last) = last_unit else {
        return false;
    };
    if last == node || !a[node].props.has::<InLayerLayoutUnit>() {
        return false;
    }
    a[node].props.get::<InLayerLayoutUnit>() != Some(last)
}
