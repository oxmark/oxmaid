//! `ModelOrderNodeComparator`: orders the nodes of a layer by the model
//! order and by the nodes of the previous layer they connect to. It remembers
//! its decisions transitively, so results depend on the comparison order.

use std::collections::{HashMap, HashSet};

use super::cm_group_model_order_calculator::calculate_model_order_or_group_model_order as calc;
use super::model_order_port_comparator::{update_associations, ModelOrderPortComparator};
use crate::elk::layered::graph::{Arena, GraphId, NodeId, PortId};
use crate::elk::layered::options::{
    GroupOrderStrategy, LongEdgeOrderingStrategy, NodeType, OrderingStrategy,
};
use crate::elk::layered::props::{MaxModelOrderNodes, ModelOrder};

/// `ModelOrderNodeComparator`.
pub(crate) struct ModelOrderNodeComparator {
    previous_layer: Vec<NodeId>,
    graph: GraphId,
    ordering_strategy: OrderingStrategy,
    group_order_strategy: GroupOrderStrategy,
    bigger_than: HashMap<NodeId, HashSet<NodeId>>,
    smaller_than: HashMap<NodeId, HashSet<NodeId>>,
    long_edge_node_order: LongEdgeOrderingStrategy,
    before_ports: bool,
}

/// `LongEdgeOrderingStrategy.returnValue()`.
fn return_value(s: LongEdgeOrderingStrategy) -> i32 {
    match s {
        LongEdgeOrderingStrategy::DummyNodeOver => i32::MAX,
        LongEdgeOrderingStrategy::DummyNodeUnder => i32::MIN,
        LongEdgeOrderingStrategy::Equal => 0,
    }
}

impl ModelOrderNodeComparator {
    /// `new ModelOrderNodeComparator(graph, previousLayer, orderingStrategy,
    /// longEdgeOrderingStrategy, groupOrderStrategy, beforePorts)`.
    pub fn new(
        graph: GraphId,
        previous_layer: Vec<NodeId>,
        ordering_strategy: OrderingStrategy,
        long_edge_ordering_strategy: LongEdgeOrderingStrategy,
        group_order_strategy: GroupOrderStrategy,
        before_ports: bool,
    ) -> Self {
        ModelOrderNodeComparator {
            previous_layer,
            graph,
            ordering_strategy,
            group_order_strategy,
            bigger_than: HashMap::new(),
            smaller_than: HashMap::new(),
            long_edge_node_order: long_edge_ordering_strategy,
            before_ports,
        }
    }

    fn layer_id(a: &Arena, n: NodeId) -> i32 {
        a[a[n].layer.expect("node without layer")].id
    }

    /// The source port of the first incoming edge of the first port of `n`
    /// whose first incoming edge comes from the previous layer.
    fn source_in_previous_layer(a: &Arena, n: NodeId) -> Option<PortId> {
        for &p in &a[n].ports {
            if let Some(&e) = a[p].incoming.first() {
                let src = a.source(e);
                if Self::layer_id(a, a.port_node(src)) == Self::layer_id(a, n) - 1 {
                    return Some(src);
                }
            }
        }
        None
    }

    /// `compare(n1, n2)`.
    pub fn compare(&mut self, a: &Arena, n1: NodeId, n2: NodeId) -> i32 {
        match self.bigger_than.get(&n1) {
            None => {
                self.bigger_than.insert(n1, HashSet::new());
            }
            Some(s) if s.contains(&n2) => return 1,
            _ => {}
        }
        match self.bigger_than.get(&n2) {
            None => {
                self.bigger_than.insert(n2, HashSet::new());
            }
            Some(s) if s.contains(&n1) => return -1,
            _ => {}
        }
        match self.smaller_than.get(&n1) {
            None => {
                self.smaller_than.insert(n1, HashSet::new());
            }
            Some(s) if s.contains(&n2) => return -1,
            _ => {}
        }
        match self.smaller_than.get(&n2) {
            None => {
                self.smaller_than.insert(n2, HashSet::new());
            }
            // Java checks biggerThan here.
            Some(_) if self.bigger_than[&n2].contains(&n1) => return 1,
            _ => {}
        }

        if self.ordering_strategy == OrderingStrategy::PreferEdges
            || !a[n1].props.has::<ModelOrder>()
            || !a[n2].props.has::<ModelOrder>()
        {
            let p1_source = Self::source_in_previous_layer(a, n1);
            let p2_source = Self::source_in_previous_layer(a, n2);

            if let (Some(s1), Some(s2)) = (p1_source, p2_source) {
                let p1_node = a.port_node(s1);
                let p2_node = a.port_node(s2);
                if p1_node == p2_node {
                    for &port in &a[p1_node].ports {
                        if port == s1 {
                            self.update(n2, n1);
                            return -1;
                        } else if port == s2 {
                            self.update(n1, n2);
                            return 1;
                        }
                    }
                    let o1 = self.model_order_from_connected_edges(a, n1);
                    let o2 = self.model_order_from_connected_edges(a, n2);
                    if o1 > o2 {
                        self.update(n1, n2);
                        return 1;
                    } else {
                        self.update(n2, n1);
                        return -1;
                    }
                }
                for i in 0..self.previous_layer.len() {
                    let prev = self.previous_layer[i];
                    if prev == p1_node {
                        self.update(n2, n1);
                        return -1;
                    } else if prev == p2_node {
                        self.update(n1, n2);
                        return 1;
                    }
                }
            }

            if p1_source.is_some() != p2_source.is_some() {
                let r = self.handle_helper_dummy_nodes(a, n1, n2);
                if r != 0 {
                    if r > 0 {
                        self.update(n1, n2);
                    } else {
                        self.update(n2, n1);
                    }
                    return r;
                }
                if !a[n1].props.has::<ModelOrder>() || !a[n2].props.has::<ModelOrder>() {
                    let o1 = self.model_order_from_connected_edges(a, n1);
                    let o2 = self.model_order_from_connected_edges(a, n2);
                    if o1 > o2 {
                        self.update(n1, n2);
                        return 1;
                    } else {
                        self.update(n2, n1);
                        return -1;
                    }
                }
            }

            if p1_source.is_none() && p2_source.is_none() {
                let r = self.handle_helper_dummy_nodes(a, n1, n2);
                if r != 0 {
                    if r > 0 {
                        self.update(n1, n2);
                    } else {
                        self.update(n2, n1);
                    }
                    return r;
                }
            }
        }

        if a[n1].props.has::<ModelOrder>() && a[n2].props.has::<ModelOrder>() {
            let max = a[self.graph]
                .props
                .get::<MaxModelOrderNodes>()
                .expect("maxModelOrderNodes");
            let o1 = calc(&a[n1].props, &a[n2].props, a, self.graph, max);
            let o2 = calc(&a[n2].props, &a[n1].props, a, self.graph, max);
            if o1 > o2 {
                self.update(n1, n2);
                1
            } else {
                self.update(n2, n1);
                -1
            }
        } else {
            self.update(n2, n1);
            -1
        }
    }

    /// `getModelOrderFromConnectedEdges`.
    fn model_order_from_connected_edges(&self, a: &Arena, n: NodeId) -> i32 {
        if let Some(&p) = a[n].ports.iter().find(|&&p| !a[p].incoming.is_empty()) {
            let e = a[p].incoming[0];
            return a[e].props.get::<ModelOrder>().expect("edge model order");
        }
        return_value(self.long_edge_node_order)
    }

    fn update(&mut self, bigger: NodeId, smaller: NodeId) {
        update_associations(
            &mut self.bigger_than,
            &mut self.smaller_than,
            bigger,
            smaller,
        );
    }

    fn first_incoming_source_port(a: &Arena, n: NodeId) -> PortId {
        let p = a[n]
            .ports
            .iter()
            .copied()
            .find(|&p| !a[p].incoming.is_empty())
            .expect("incoming port");
        a.source(a[p].incoming[0])
    }

    fn first_outgoing_target_port(a: &Arena, n: NodeId) -> PortId {
        let p = a[n]
            .ports
            .iter()
            .copied()
            .find(|&p| !a[p].outgoing.is_empty())
            .expect("outgoing port");
        a.target(a[p].outgoing[0])
    }

    /// `handleHelperDummyNodes`.
    fn handle_helper_dummy_nodes(&mut self, a: &Arena, n1: NodeId, n2: NodeId) -> i32 {
        let (t1, t2) = (a[n1].ty, a[n2].ty);
        let lid = |n: NodeId| Self::layer_id(a, n);
        if t1 == NodeType::LongEdge && t2 == NodeType::Normal {
            let src = a.port_node(Self::first_incoming_source_port(a, n1));
            let tgt = a.port_node(Self::first_outgoing_target_port(a, n1));
            let dl = lid(n1);
            if lid(src) != dl && lid(tgt) != dl {
                return 0;
            }
            if src == n2 {
                self.update(n1, n2);
                1
            } else {
                if tgt == n2 {
                    self.update(n1, n2);
                    return 1;
                }
                self.compare(a, src, n2)
            }
        } else if t1 == NodeType::Normal && t2 == NodeType::LongEdge {
            let src = a.port_node(Self::first_incoming_source_port(a, n2));
            let tgt = a.port_node(Self::first_outgoing_target_port(a, n2));
            let dl = lid(n1);
            if lid(src) != dl && lid(tgt) != dl {
                return 0;
            }
            if src == n1 {
                self.update(n2, n1);
                -1
            } else {
                if tgt == n1 {
                    self.update(n2, n1);
                    return -1;
                }
                self.compare(a, n1, src)
            }
        } else if t1 == NodeType::LongEdge && t2 == NodeType::LongEdge {
            let n1_src_port = Self::first_incoming_source_port(a, n1);
            let n1_tgt_port = Self::first_outgoing_target_port(a, n1);
            let n1_src = a.port_node(n1_src_port);
            let n1_tgt = a.port_node(n1_tgt_port);
            let n1_layer = lid(n1);
            let mut n1_source_fb = false;
            let mut n1_target_fb = false;
            let n2_src_port = Self::first_incoming_source_port(a, n2);
            let n2_tgt_port = Self::first_outgoing_target_port(a, n2);
            let n2_src = a.port_node(n2_src_port);
            let n2_tgt = a.port_node(n2_tgt_port);
            let n2_layer = lid(n2);
            let mut n2_source_fb = false;
            let mut n2_target_fb = false;
            let mut n1_ref = n1;
            let mut n2_ref = n2;
            if lid(n1_src) == n1_layer {
                n1_source_fb = true;
                n1_ref = n1_src;
            } else if lid(n1_tgt) == n1_layer {
                n1_target_fb = true;
                n1_ref = n1_tgt;
            }
            if lid(n2_src) == n2_layer {
                n2_source_fb = true;
                n2_ref = n2_src;
            } else if lid(n2_tgt) == n2_layer {
                n2_target_fb = true;
                n2_ref = n2_tgt;
            }
            if n1_ref == n2_ref {
                if self.before_ports {
                    if n1_source_fb && n2_source_fb {
                        let r = ModelOrderPortComparator::new(
                            self.graph,
                            self.previous_layer.clone(),
                            self.ordering_strategy,
                            None,
                            n2_target_fb,
                        )
                        .compare(a, n1_src_port, n2_src_port);
                        if r > 0 {
                            self.update(n2, n1);
                            return 1;
                        } else {
                            self.update(n1, n2);
                            return -1;
                        }
                    } else if n1_source_fb && n2_target_fb {
                        self.update(n2, n1);
                        return 1;
                    } else if n1_target_fb && n2_source_fb {
                        self.update(n1, n2);
                        return -1;
                    } else if n1_target_fb && n2_target_fb {
                        return 0;
                    }
                } else {
                    for &port in &a[n1_ref].ports {
                        if n1_src_port == port {
                            self.update(n2, n1);
                            return -1;
                        } else if n2_src_port == port {
                            self.update(n1, n2);
                            return 1;
                        }
                    }
                }
            }
            self.compare(a, n1_ref, n2_ref)
        } else {
            0
        }
    }

    /// `clearTransitiveOrdering`.
    pub fn clear_transitive_ordering(&mut self) {
        self.bigger_than = HashMap::new();
        self.smaller_than = HashMap::new();
    }

    /// The group order strategy given at construction.
    pub fn group_order_strategy(&self) -> GroupOrderStrategy {
        self.group_order_strategy
    }
}
