//! `BarycenterHeuristic`: orders a free layer by the barycenters of the port
//! ranks its nodes connect to in the fixed neighbouring layer.

use std::cmp::Ordering;

use super::abstract_barycenter_port_distributor::{
    java_double_compare, AbstractBarycenterPortDistributor,
};
use super::forster_constraint_resolver::ForsterConstraintResolver;
use crate::elk::layered::graph::{Arena, NodeId};
use crate::elk::layered::options::{NodeType, PortType};
use crate::elk::layered::props::{BarycenterAssociates, CrossingMinimizationForceNodeModelOrder};
use crate::elk::random::JavaRandom;

/// `BarycenterState`.
#[derive(Clone, Debug)]
pub(crate) struct BarycenterState {
    pub node: NodeId,
    pub summed_weight: f64,
    pub degree: i32,
    pub barycenter: Option<f64>,
    pub visited: bool,
}

impl BarycenterState {
    pub fn new(node: NodeId) -> Self {
        BarycenterState {
            node,
            summed_weight: 0.0,
            degree: 0,
            barycenter: None,
            visited: false,
        }
    }
}

/// `RANDOM_AMOUNT = 0.07f` and its half, as GWT emits the float constants.
const RANDOM_AMOUNT: f64 = 0.07000000029802322;
const RANDOM_AMOUNT_HALF: f64 = 0.03500000014901161;

/// `BarycenterHeuristic`. The constraint resolver owns the barycenter states;
/// the port ranks are read from the port distributor passed to each call.
#[derive(Clone, Debug)]
pub(crate) struct BarycenterHeuristic {
    pub constraint_resolver: ForsterConstraintResolver,
}

impl BarycenterHeuristic {
    pub fn new(constraint_resolver: ForsterConstraintResolver) -> Self {
        BarycenterHeuristic {
            constraint_resolver,
        }
    }

    fn state_of(&mut self, a: &Arena, node: NodeId) -> &mut BarycenterState {
        let li = a[a[node].layer.expect("layer")].id as usize;
        &mut self.constraint_resolver.barycenter_states[li][a[node].id as usize]
    }

    fn barycenter_of(&self, a: &Arena, node: NodeId) -> Option<f64> {
        let li = a[a[node].layer.expect("layer")].id as usize;
        self.constraint_resolver.barycenter_states[li][a[node].id as usize].barycenter
    }

    /// `minimizeCrossings(layer, preOrdered, randomize, forward)`.
    #[allow(clippy::too_many_arguments)]
    fn minimize_crossings_layer(
        &mut self,
        a: &mut Arena,
        layer: &mut Vec<NodeId>,
        pre_ordered: bool,
        randomize: bool,
        forward: bool,
        port_ranks: &[f64],
        random: &mut JavaRandom,
    ) {
        if randomize {
            self.randomize_barycenters(a, layer, random);
        } else {
            self.calculate_barycenters(a, layer, forward, port_ranks, random);
            self.fill_in_unknown_barycenters(a, layer, pre_ordered, random);
        }
        if layer.len() > 1 {
            let g = a.node_graph(layer[0]).expect("graph");
            if a[g].props.get::<CrossingMinimizationForceNodeModelOrder>() {
                todo!("ModelOrderBarycenterHeuristic.insertionSort");
            }
            layer.sort_by(|&n1, &n2| self.compare_states(a, n1, n2));
            self.constraint_resolver.process_constraints(a, layer);
        }
    }

    /// `barycenterStateComparator`.
    fn compare_states(&self, a: &Arena, n1: NodeId, n2: NodeId) -> Ordering {
        match (self.barycenter_of(a, n1), self.barycenter_of(a, n2)) {
            (Some(b1), Some(b2)) => java_double_compare(b1, b2),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => Ordering::Equal,
        }
    }

    fn randomize_barycenters(&mut self, a: &Arena, nodes: &[NodeId], random: &mut JavaRandom) {
        for &node in nodes {
            let v = random.next_double();
            let s = self.state_of(a, node);
            s.barycenter = Some(v);
            s.summed_weight = v;
            s.degree = 1;
        }
    }

    fn fill_in_unknown_barycenters(
        &mut self,
        a: &Arena,
        nodes: &[NodeId],
        pre_ordered: bool,
        random: &mut JavaRandom,
    ) {
        if pre_ordered {
            let mut last_value = -1.0;
            for (i, &node) in nodes.iter().enumerate() {
                let mut value = self.barycenter_of(a, node);
                if value.is_none() {
                    let mut next_value = last_value + 1.0;
                    for &next in &nodes[i + 1..] {
                        if let Some(x) = self.barycenter_of(a, next) {
                            next_value = x;
                            break;
                        }
                    }
                    let v = (last_value + next_value) / 2.0;
                    value = Some(v);
                    let s = self.state_of(a, node);
                    s.barycenter = Some(v);
                    s.summed_weight = v;
                    s.degree = 1;
                }
                last_value = value.expect("barycenter");
            }
        } else {
            let mut max_bary: f64 = 0.0;
            for &node in nodes {
                if let Some(b) = self.barycenter_of(a, node) {
                    max_bary = super::abstract_barycenter_port_distributor::java_max(max_bary, b);
                }
            }
            max_bary += 2.0;
            for &node in nodes {
                if self.barycenter_of(a, node).is_none() {
                    let value = random.next_float() * max_bary - 1.0;
                    let s = self.state_of(a, node);
                    s.barycenter = Some(value);
                    s.summed_weight = value;
                    s.degree = 1;
                }
            }
        }
    }

    fn calculate_barycenters(
        &mut self,
        a: &Arena,
        nodes: &[NodeId],
        forward: bool,
        port_ranks: &[f64],
        random: &mut JavaRandom,
    ) {
        for &node in nodes {
            self.state_of(a, node).visited = false;
        }
        for &node in nodes {
            self.calculate_barycenter(a, node, forward, port_ranks, random);
        }
    }

    fn calculate_barycenter(
        &mut self,
        a: &Arena,
        node: NodeId,
        forward: bool,
        port_ranks: &[f64],
        random: &mut JavaRandom,
    ) {
        if self.state_of(a, node).visited {
            return;
        }
        {
            let s = self.state_of(a, node);
            s.visited = true;
            s.degree = 0;
            s.summed_weight = 0.0;
            s.barycenter = None;
        }
        for &free_port in &a[node].ports {
            let fixed_ports = if forward {
                a.predecessor_ports(free_port)
            } else {
                a.successor_ports(free_port)
            };
            for fixed_port in fixed_ports {
                let fixed_node = a.port_node(fixed_port);
                if a[fixed_node].layer == a[node].layer {
                    if fixed_node != node {
                        self.calculate_barycenter(a, fixed_node, forward, port_ranks, random);
                        let (d, w) = {
                            let f = self.state_of(a, fixed_node);
                            (f.degree, f.summed_weight)
                        };
                        let s = self.state_of(a, node);
                        s.degree += d;
                        s.summed_weight += w;
                    }
                } else {
                    let r = port_ranks[a[fixed_port].id as usize];
                    let s = self.state_of(a, node);
                    s.summed_weight += r;
                    s.degree += 1;
                }
            }
        }
        if let Some(associates) = a[node]
            .props
            .get_ref::<BarycenterAssociates>()
            .and_then(|v| v.as_ref())
        {
            for &associate in associates {
                if a[node].layer == a[associate].layer {
                    self.calculate_barycenter(a, associate, forward, port_ranks, random);
                    let (d, w) = {
                        let f = self.state_of(a, associate);
                        (f.degree, f.summed_weight)
                    };
                    let s = self.state_of(a, node);
                    s.degree += d;
                    s.summed_weight += w;
                }
            }
        }
        if self.state_of(a, node).degree > 0 {
            let perturbation = random.next_float() * RANDOM_AMOUNT - RANDOM_AMOUNT_HALF;
            let s = self.state_of(a, node);
            s.summed_weight += perturbation;
            s.barycenter = Some(s.summed_weight / s.degree as f64);
        }
    }

    /// `minimizeCrossings(order, freeLayerIndex, forwardSweep, isFirstSweep)`.
    #[allow(clippy::too_many_arguments)]
    pub fn minimize_crossings(
        &mut self,
        a: &mut Arena,
        order: &mut [Vec<NodeId>],
        free_layer_index: usize,
        forward_sweep: bool,
        is_first_sweep: bool,
        port_distributor: &mut AbstractBarycenterPortDistributor,
        random: &mut JavaRandom,
    ) -> bool {
        if !is_first_layer(order.len(), free_layer_index, forward_sweep) {
            let fixed = if forward_sweep {
                free_layer_index - 1
            } else {
                free_layer_index + 1
            };
            port_distributor.calculate_port_ranks(a, &order[fixed], port_type_for(forward_sweep));
        }
        let first_node = order[free_layer_index][0];
        let pre_ordered = !is_first_sweep || a[first_node].ty == NodeType::ExternalPort;
        let mut nodes = order[free_layer_index].clone();
        self.minimize_crossings_layer(
            a,
            &mut nodes,
            pre_ordered,
            false,
            forward_sweep,
            &port_distributor.port_ranks,
            random,
        );
        for (i, n) in nodes.into_iter().enumerate() {
            order[free_layer_index][i] = n;
        }
        false
    }

    /// `setFirstLayerOrder`.
    pub fn set_first_layer_order(
        &mut self,
        a: &mut Arena,
        order: &mut [Vec<NodeId>],
        is_forward_sweep: bool,
        port_distributor: &AbstractBarycenterPortDistributor,
        random: &mut JavaRandom,
    ) -> bool {
        let start = start_index(is_forward_sweep, order.len());
        let mut nodes = order[start].clone();
        self.minimize_crossings_layer(
            a,
            &mut nodes,
            false,
            true,
            is_forward_sweep,
            &port_distributor.port_ranks,
            random,
        );
        for (i, n) in nodes.into_iter().enumerate() {
            order[start][i] = n;
        }
        false
    }

    // ----- IInitializable --------------------------------------------------

    pub fn init_at_layer_level(&mut self, a: &mut Arena, l: usize, order: &[Vec<NodeId>]) {
        let layer = a[order[l][0]].layer.expect("layer");
        a[layer].id = l as i32;
    }
}

fn port_type_for(forward: bool) -> PortType {
    if forward {
        PortType::Output
    } else {
        PortType::Input
    }
}

fn start_index(forward: bool, length: usize) -> usize {
    if forward {
        0
    } else {
        length.saturating_sub(1)
    }
}

fn is_first_layer(length: usize, current_index: usize, forward: bool) -> bool {
    current_index == start_index(forward, length)
}
