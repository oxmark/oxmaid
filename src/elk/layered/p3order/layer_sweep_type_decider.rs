//! `LayerSweepTypeDecider`: decides whether a child graph is laid out bottom
//! up or swept into hierarchically.

use super::counting::cross_min_util::{port_side_range, port_side_view};
use crate::elk::layered::graph::{Arena, GraphId, NodeId};
use crate::elk::layered::options::{NodeType, PortSide};
use crate::elk::layered::p3order::counting::crossings_counter::origin_port;
use crate::elk::layered::props::{
    CrossingMinimizationHierarchicalSweepiness, PortConstraintsProp, PortDummy,
};

/// `NodeInfo`.
#[derive(Clone, Copy, Debug, Default)]
struct NodeInfo {
    connected_edges: i32,
    hierarchical_influence: i32,
    random_influence: i32,
}

impl NodeInfo {
    fn transfer(&mut self, o: NodeInfo) {
        self.hierarchical_influence += o.hierarchical_influence;
        self.random_influence += o.random_influence;
        self.connected_edges += o.connected_edges;
    }
}

/// `LayerSweepTypeDecider`.
#[derive(Clone, Debug)]
pub(crate) struct LayerSweepTypeDecider {
    node_info: Vec<Vec<NodeInfo>>,
}

impl LayerSweepTypeDecider {
    pub fn new(num_layers: usize) -> Self {
        LayerSweepTypeDecider {
            node_info: vec![Vec::new(); num_layers],
        }
    }

    // ----- IInitializable --------------------------------------------------

    pub fn init_at_layer_level(&mut self, a: &mut Arena, l: usize, order: &[Vec<NodeId>]) {
        let layer = a[order[l][0]].layer.expect("layer");
        a[layer].id = l as i32;
        self.node_info[l] = vec![NodeInfo::default(); order[l].len()];
    }

    pub fn init_at_node_level(&mut self, a: &mut Arena, l: usize, n: usize, order: &[Vec<NodeId>]) {
        a[order[l][n]].id = n as i32;
        self.node_info[l][n] = NodeInfo::default();
    }

    fn info(&mut self, a: &Arena, n: NodeId) -> &mut NodeInfo {
        let l = a[a[n].layer.expect("layer")].id as usize;
        &mut self.node_info[l][a[n].id as usize]
    }

    fn transfer_info_to(&mut self, a: &Arena, current: NodeInfo, target: NodeId) {
        let t = self.info(a, target);
        t.transfer(current);
        t.connected_edges += 1;
    }

    /// `useBottomUp`.
    pub fn use_bottom_up(
        &mut self,
        a: &Arena,
        graph: GraphId,
        order: &[Vec<NodeId>],
        parent: Option<NodeId>,
        cross_min_deterministic: bool,
    ) -> bool {
        let boundary = a[graph]
            .props
            .get::<CrossingMinimizationHierarchicalSweepiness>();
        let bottom_up_forced = boundary < -1.0;
        let root_node = parent.is_none();
        if bottom_up_forced || root_node {
            return true;
        }
        let parent = parent.expect("parent");
        let fixed_port_order = a[parent]
            .props
            .get::<PortConstraintsProp>()
            .is_order_fixed();
        let fewer_than_two = port_side_range(a, parent, PortSide::East).len() < 2
            && port_side_range(a, parent, PortSide::West).len() < 2;
        if fixed_port_order || fewer_than_two {
            return true;
        }
        if cross_min_deterministic {
            return false;
        }
        let mut paths_to_random = 0;
        let mut paths_to_hierarchical = 0;
        let mut ns_port_dummies: Vec<NodeId> = Vec::new();
        for layer in order {
            for &node in layer {
                if a[node].ty == NodeType::NorthSouthPort {
                    ns_port_dummies.push(node);
                    continue;
                }
                if a[node].ty == NodeType::ExternalPort {
                    self.info(a, node).hierarchical_influence = 1;
                    if a[origin_port(&a[node].props)].side == PortSide::East {
                        paths_to_hierarchical += self.info(a, node).connected_edges;
                    }
                } else if has_no_ports_with_edges(a, node, PortSide::West) {
                    self.info(a, node).random_influence = 1;
                } else if has_no_ports_with_edges(a, node, PortSide::East) {
                    paths_to_random += self.info(a, node).connected_edges;
                }
                for e in a.outgoing_edges(node) {
                    let current = *self.info(a, node);
                    paths_to_random += current.random_influence;
                    paths_to_hierarchical += current.hierarchical_influence;
                    self.transfer_info_to(a, current, a.target_node(e));
                }
                let mut ns_ports = port_side_view(a, node, PortSide::North);
                ns_ports.extend(port_side_view(a, node, PortSide::South));
                for port in ns_ports {
                    if let Some(ns_dummy) = a[port].props.get::<PortDummy>() {
                        let current = *self.info(a, node);
                        paths_to_random += current.random_influence;
                        paths_to_hierarchical += current.hierarchical_influence;
                        self.transfer_info_to(a, current, ns_dummy);
                    }
                }
            }
            for &node in &ns_port_dummies {
                for e in a.outgoing_edges(node) {
                    let current = *self.info(a, node);
                    paths_to_random += current.random_influence;
                    paths_to_hierarchical += current.hierarchical_influence;
                    self.transfer_info_to(a, current, a.target_node(e));
                }
            }
            ns_port_dummies.clear();
        }
        let all_paths = (paths_to_random + paths_to_hierarchical) as f64;
        let normalized = if all_paths == 0.0 {
            f64::INFINITY
        } else {
            (paths_to_random - paths_to_hierarchical) as f64 / all_paths
        };
        normalized >= boundary
    }
}

/// `hasNoWesternPorts` / `hasNoEasternPorts`.
fn has_no_ports_with_edges(a: &Arena, node: NodeId, side: PortSide) -> bool {
    let ports = port_side_view(a, node, side);
    ports.is_empty() || !ports.iter().any(|&p| a.port_degree(p) > 0)
}
