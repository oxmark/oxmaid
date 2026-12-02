//! `AbstractBarycenterPortDistributor`: orders the ports of each node by the
//! barycenter of the port ranks they connect to. The rank assignment is
//! given by the concrete distributor ([`NodeRelativePortDistributor`] or
//! [`LayerTotalPortDistributor`]).
//!
//! Java `float` values are kept as `f64` (GWT does the same).
//!
//! [`NodeRelativePortDistributor`]: super::node_relative_port_distributor
//! [`LayerTotalPortDistributor`]: super::layer_total_port_distributor

use std::cmp::Ordering;

use super::{layer_total_port_distributor, node_relative_port_distributor};
use crate::elk::layered::graph::{Arena, NodeId, PortId};
use crate::elk::layered::options::{JavaEnum, PortSide, PortType};
use crate::elk::layered::props::{Origin, OriginProp, PortConstraintsProp, PortDummy};

/// The concrete barycenter port distributor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    NodeRelative,
    LayerTotal,
}

/// `AbstractBarycenterPortDistributor`.
#[derive(Clone, Debug)]
pub(crate) struct AbstractBarycenterPortDistributor {
    pub kind: Kind,
    pub port_ranks: Vec<f64>,
    min_barycenter: f64,
    max_barycenter: f64,
    node_positions: Vec<Vec<i32>>,
    port_barycenter: Vec<f64>,
    in_layer_ports: Vec<PortId>,
    n_ports: i32,
}

/// `Double.compare` (`Float.compare` in GWT).
pub(crate) fn java_double_compare(x: f64, y: f64) -> Ordering {
    if x < y {
        Ordering::Less
    } else if x > y {
        Ordering::Greater
    } else if x == y {
        if x == 0.0 {
            // -0.0 < 0.0
            (x.is_sign_negative() as u8)
                .cmp(&(y.is_sign_negative() as u8))
                .reverse()
        } else {
            Ordering::Equal
        }
    } else {
        match (x.is_nan(), y.is_nan()) {
            (true, true) => Ordering::Equal,
            (true, false) => Ordering::Greater,
            _ => Ordering::Less,
        }
    }
}

/// `Math.min` for doubles (NaN and signed zeros like Java).
pub(crate) fn java_min(x: f64, y: f64) -> f64 {
    if x.is_nan() {
        x
    } else if y.is_nan() {
        y
    } else if x == 0.0 && y == 0.0 {
        if x.is_sign_negative() {
            x
        } else {
            y
        }
    } else if x < y {
        x
    } else {
        y
    }
}

/// `Math.max` for doubles (NaN and signed zeros like Java).
pub(crate) fn java_max(x: f64, y: f64) -> f64 {
    if x.is_nan() {
        x
    } else if y.is_nan() {
        y
    } else if x == 0.0 && y == 0.0 {
        if x.is_sign_negative() {
            y
        } else {
            x
        }
    } else if x > y {
        x
    } else {
        y
    }
}

impl AbstractBarycenterPortDistributor {
    pub fn new(kind: Kind, num_layers: usize) -> Self {
        AbstractBarycenterPortDistributor {
            kind,
            port_ranks: Vec::new(),
            min_barycenter: 0.0,
            max_barycenter: 0.0,
            node_positions: vec![Vec::new(); num_layers],
            port_barycenter: Vec::new(),
            in_layer_ports: Vec::new(),
            n_ports: 0,
        }
    }

    // ----- port rank assignment ---------------------------------------------

    /// `distributePortsWhileSweeping`.
    pub fn distribute_ports_while_sweeping(
        &mut self,
        a: &mut Arena,
        order: &[Vec<NodeId>],
        current_index: usize,
        is_forward_sweep: bool,
    ) -> bool {
        self.update_node_positions(a, order, current_index);
        let free_layer = &order[current_index];
        let side = if is_forward_sweep {
            PortSide::West
        } else {
            PortSide::East
        };
        if is_not_first_layer(order.len(), current_index, is_forward_sweep) {
            let fixed_layer = if is_forward_sweep {
                &order[current_index - 1]
            } else {
                &order[current_index + 1]
            };
            self.calculate_port_ranks(a, fixed_layer, port_type_for(is_forward_sweep));
            for &node in free_layer {
                self.distribute_ports(a, node, side);
            }
            self.calculate_port_ranks(a, free_layer, port_type_for(!is_forward_sweep));
            for &node in fixed_layer {
                if a[node].nested.is_none() {
                    self.distribute_ports(a, node, side.opposed());
                }
            }
        } else {
            for &node in free_layer {
                self.distribute_ports(a, node, side);
            }
        }
        false
    }

    /// `calculatePortRanks(layer, portType)`.
    pub fn calculate_port_ranks(&mut self, a: &Arena, layer: &[NodeId], port_type: PortType) {
        let mut consumed_rank = 0.0;
        for &node in layer {
            consumed_rank += self.calculate_node_port_ranks(a, node, consumed_rank, port_type);
        }
    }

    /// `calculatePortRanks(node, rankSum, type)` of the concrete distributor.
    fn calculate_node_port_ranks(
        &mut self,
        a: &Arena,
        node: NodeId,
        rank_sum: f64,
        ty: PortType,
    ) -> f64 {
        match self.kind {
            Kind::NodeRelative => node_relative_port_distributor::calculate_port_ranks(
                a,
                &mut self.port_ranks,
                node,
                rank_sum,
                ty,
            ),
            Kind::LayerTotal => layer_total_port_distributor::calculate_port_ranks(
                a,
                &mut self.port_ranks,
                node,
                rank_sum,
                ty,
            ),
        }
    }

    // ----- port distribution ------------------------------------------------

    fn distribute_ports(&mut self, a: &mut Arena, node: NodeId, side: PortSide) {
        if !a[node].props.get::<PortConstraintsProp>().is_order_fixed() {
            let ports = a.ports_on_side(node, side);
            self.distribute_ports_list(a, node, &ports);
            let ports = a.ports_on_side(node, PortSide::South);
            self.distribute_ports_list(a, node, &ports);
            let ports = a.ports_on_side(node, PortSide::North);
            self.distribute_ports_list(a, node, &ports);
            self.sort_ports(a, node);
        }
    }

    fn distribute_ports_list(&mut self, a: &Arena, node: NodeId, ports: &[PortId]) {
        self.in_layer_ports.clear();
        self.iterate_ports_and_collect_in_layer_ports(a, node, ports);
        if !self.in_layer_ports.is_empty() {
            self.calculate_in_layer_ports_barycenter_values(a, node);
        }
    }

    fn iterate_ports_and_collect_in_layer_ports(
        &mut self,
        a: &Arena,
        node: NodeId,
        ports: &[PortId],
    ) {
        self.min_barycenter = 0.0;
        self.max_barycenter = 0.0;
        let layer = a[node].layer;
        let absurdly_large_float = (2 * a[layer.expect("layer")].nodes.len() + 1) as f64;
        'port_iteration: for &port in ports {
            let side = a[port].side;
            let north_south_port = side == PortSide::North || side == PortSide::South;
            let mut sum = 0.0;
            if north_south_port {
                let Some(port_dummy) = a[port].props.get::<PortDummy>() else {
                    continue;
                };
                sum += self.deal_with_north_south_ports(a, absurdly_large_float, port, port_dummy);
            } else {
                for &e in &a[port].outgoing {
                    let connected = a.target(e);
                    if a[a.port_node(connected)].layer == layer {
                        self.in_layer_ports.push(port);
                        continue 'port_iteration;
                    } else {
                        sum += self.port_ranks[a[connected].id as usize];
                    }
                }
                for &e in &a[port].incoming {
                    let connected = a.source(e);
                    if a[a.port_node(connected)].layer == layer {
                        self.in_layer_ports.push(port);
                        continue 'port_iteration;
                    } else {
                        sum -= self.port_ranks[a[connected].id as usize];
                    }
                }
            }
            let degree = a.port_degree(port);
            let id = a[port].id as usize;
            if degree > 0 {
                self.port_barycenter[id] = sum / degree as f64;
                self.min_barycenter = java_min(self.min_barycenter, self.port_barycenter[id]);
                self.max_barycenter = java_max(self.max_barycenter, self.port_barycenter[id]);
            } else if north_south_port {
                self.port_barycenter[id] = sum;
            }
        }
    }

    fn calculate_in_layer_ports_barycenter_values(&mut self, a: &Arena, node: NodeId) {
        let node_index_in_layer = (self.position_of(a, node) + 1) as f64;
        let layer = a[node].layer;
        let layer_size = (a[layer.expect("layer")].nodes.len() + 1) as f64;
        for i in 0..self.in_layer_ports.len() {
            let in_layer_port = self.in_layer_ports[i];
            let mut sum = 0;
            let mut in_layer_connections = 0;
            for connected in a.connected_ports(in_layer_port) {
                let cn = a.port_node(connected);
                if a[cn].layer == layer {
                    sum += self.position_of(a, cn) + 1;
                    in_layer_connections += 1;
                }
            }
            let barycenter = sum as f64 / in_layer_connections as f64;
            let id = a[in_layer_port].id as usize;
            match a[in_layer_port].side {
                PortSide::East => {
                    if barycenter < node_index_in_layer {
                        self.port_barycenter[id] = self.min_barycenter - barycenter;
                    } else {
                        self.port_barycenter[id] = self.max_barycenter + (layer_size - barycenter);
                    }
                }
                PortSide::West => {
                    if barycenter < node_index_in_layer {
                        self.port_barycenter[id] = self.max_barycenter + barycenter;
                    } else {
                        self.port_barycenter[id] = self.min_barycenter - (layer_size - barycenter);
                    }
                }
                _ => {}
            }
        }
    }

    fn deal_with_north_south_ports(
        &self,
        a: &Arena,
        absurdly_large_float: f64,
        port: PortId,
        port_dummy: NodeId,
    ) -> f64 {
        let mut input = false;
        let mut output = false;
        for &dp in &a[port_dummy].ports {
            if a[dp].props.get::<OriginProp>() == Some(Origin::Port(port)) {
                if !a[dp].outgoing.is_empty() {
                    output = true;
                } else if !a[dp].incoming.is_empty() {
                    input = true;
                }
            }
        }
        let mut sum = 0.0;
        if input && input ^ output {
            sum = if a[port].side == PortSide::North {
                -(self.position_of(a, port_dummy) as f64)
            } else {
                absurdly_large_float - self.position_of(a, port_dummy) as f64
            };
        } else if output && input ^ output {
            sum = self.position_of(a, port_dummy) as f64 + 1.0;
        } else if input && output {
            sum = if a[port].side == PortSide::North {
                0.0
            } else {
                absurdly_large_float / 2.0
            };
        }
        sum
    }

    fn position_of(&self, a: &Arena, node: NodeId) -> i32 {
        let l = a[a[node].layer.expect("layer")].id as usize;
        self.node_positions[l][a[node].id as usize]
    }

    fn update_node_positions(&mut self, a: &Arena, order: &[Vec<NodeId>], current_index: usize) {
        for (i, &node) in order[current_index].iter().enumerate() {
            let l = a[a[node].layer.expect("layer")].id as usize;
            self.node_positions[l][a[node].id as usize] = i as i32;
        }
    }

    fn sort_ports(&self, a: &mut Arena, node: NodeId) {
        let mut ports = std::mem::take(&mut a[node].ports);
        ports.sort_by(|&p1, &p2| {
            let (s1, s2) = (a[p1].side, a[p2].side);
            if s1 != s2 {
                s1.ordinal().cmp(&s2.ordinal())
            } else {
                let b1 = self.port_barycenter[a[p1].id as usize];
                let b2 = self.port_barycenter[a[p2].id as usize];
                if b1 == 0.0 && b2 == 0.0 {
                    Ordering::Equal
                } else if b1 == 0.0 {
                    Ordering::Less
                } else if b2 == 0.0 {
                    Ordering::Greater
                } else {
                    java_double_compare(b1, b2)
                }
            }
        });
        a[node].ports = ports;
    }

    // ----- IInitializable --------------------------------------------------

    pub fn init_at_layer_level(&mut self, l: usize, order: &[Vec<NodeId>]) {
        self.node_positions[l] = vec![0; order[l].len()];
    }

    pub fn init_at_node_level(&mut self, a: &mut Arena, l: usize, n: usize, order: &[Vec<NodeId>]) {
        let node = order[l][n];
        a[node].id = n as i32;
        self.node_positions[l][n] = n as i32;
    }

    pub fn init_at_port_level(
        &mut self,
        a: &mut Arena,
        l: usize,
        n: usize,
        p: usize,
        order: &[Vec<NodeId>],
    ) {
        let port = a[order[l][n]].ports[p];
        a[port].id = self.n_ports;
        self.n_ports += 1;
    }

    pub fn init_after_traversal(&mut self) {
        self.port_ranks = vec![0.0; self.n_ports as usize];
        self.port_barycenter = vec![0.0; self.n_ports as usize];
    }
}

fn is_not_first_layer(length: usize, current_index: usize, is_forward_sweep: bool) -> bool {
    if is_forward_sweep {
        current_index != 0
    } else {
        current_index != length - 1
    }
}

fn port_type_for(is_forward_sweep: bool) -> PortType {
    if is_forward_sweep {
        PortType::Output
    } else {
        PortType::Input
    }
}
