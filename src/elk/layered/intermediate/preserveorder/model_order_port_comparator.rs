//! `ModelOrderPortComparator`: orders the ports of a node by the model order
//! of their edges and the order of the nodes they connect to. It remembers
//! its decisions transitively, so results depend on the comparison order.

use std::collections::{HashMap, HashSet};

use super::cm_group_model_order_calculator::calculate_model_order_or_group_model_order as calc;
use crate::elk::layered::graph::{Arena, GraphId, NodeId, PortId};
use crate::elk::layered::options::{NodeType, OrderingStrategy, PortSide};
use crate::elk::layered::props::{LongEdgeTargetNode, MaxModelOrderNodes, ModelOrder};

/// `ModelOrderPortComparator`.
pub(crate) struct ModelOrderPortComparator {
    /// The minimal model order of the edges to each target node (`null` in
    /// Java when `None`).
    target_node_model_order: Option<Vec<(NodeId, i32)>>,
    port_model_order: bool,
    previous_layer: Vec<NodeId>,
    graph: GraphId,
    strategy: OrderingStrategy,
    bigger_than: HashMap<PortId, HashSet<PortId>>,
    smaller_than: HashMap<PortId, HashSet<PortId>>,
}

impl ModelOrderPortComparator {
    /// `new ModelOrderPortComparator(graph, previousLayer, strategy, targetNodeModelOrder, portModelOrder)`.
    pub fn new(
        graph: GraphId,
        previous_layer: Vec<NodeId>,
        strategy: OrderingStrategy,
        target_node_model_order: Option<Vec<(NodeId, i32)>>,
        port_model_order: bool,
    ) -> Self {
        ModelOrderPortComparator {
            target_node_model_order,
            port_model_order,
            previous_layer,
            graph,
            strategy,
            bigger_than: HashMap::new(),
            smaller_than: HashMap::new(),
        }
    }

    /// `compare(p1, p2)`.
    pub fn compare(&mut self, a: &Arena, p1: PortId, p2: PortId) -> i32 {
        match self.bigger_than.get(&p1) {
            None => {
                self.bigger_than.insert(p1, HashSet::new());
            }
            Some(s) if s.contains(&p2) => return 1,
            _ => {}
        }
        match self.bigger_than.get(&p2) {
            None => {
                self.bigger_than.insert(p2, HashSet::new());
            }
            Some(s) if s.contains(&p1) => return -1,
            _ => {}
        }
        match self.smaller_than.get(&p1) {
            None => {
                self.smaller_than.insert(p1, HashSet::new());
            }
            Some(s) if s.contains(&p2) => return -1,
            _ => {}
        }
        match self.smaller_than.get(&p2) {
            None => {
                self.smaller_than.insert(p2, HashSet::new());
            }
            // Java checks biggerThan here.
            Some(_) if self.bigger_than[&p2].contains(&p1) => return 1,
            _ => {}
        }

        let (s1, s2) = (a[p1].side, a[p2].side);
        if s1 != s2 {
            let result = (s1 as i32).cmp(&(s2 as i32)) as i32;
            if result > 0 {
                self.update(p1, p2, 1);
            } else {
                self.update(p2, p1, 1);
            }
            return result;
        }
        let mut reverse_order = 1;
        let both = |s: PortSide| s1 == s && s2 == s;

        if !a[p1].incoming.is_empty() && !a[p2].incoming.is_empty() {
            if both(PortSide::West) || both(PortSide::North) || both(PortSide::South) {
                reverse_order = -reverse_order;
            }
            let p1_source = a.source(a[p1].incoming[0]);
            let p2_source = a.source(a[p2].incoming[0]);
            let p1_node = a.port_node(p1_source);
            let p2_node = a.port_node(p2_source);
            if p1_node == p2_node {
                for &port in &a[p1_node].ports {
                    if port == p1_source {
                        self.update(p2, p1, reverse_order);
                        return -reverse_order;
                    } else if port == p2_source {
                        self.update(p1, p2, reverse_order);
                        return reverse_order;
                    }
                }
            }
            let lid = |n: NodeId| a[a[n].layer.expect("layer")].id;
            if a[p1_node].ty == NodeType::LongEdge
                && a[p2_node].ty == NodeType::LongEdge
                && lid(p1_node) == lid(p2_node)
                && lid(p1_node) == lid(a.port_node(p1))
            {
                let prev = a[a[p1_node].layer.expect("layer")].nodes.clone();
                let in_prev = check_reference_layer(&prev, p1_node, p2_node);
                if in_prev != 0 {
                    if both(PortSide::East) {
                        reverse_order = -reverse_order;
                    }
                    if in_prev > 0 {
                        self.update(p1, p2, reverse_order);
                        return reverse_order;
                    } else {
                        self.update(p2, p1, reverse_order);
                        return -reverse_order;
                    }
                }
            }
            let in_prev = check_reference_layer(&self.previous_layer, p1_node, p2_node);
            if in_prev != 0 {
                if in_prev > 0 {
                    self.update(p1, p2, reverse_order);
                    return reverse_order;
                } else {
                    self.update(p2, p1, reverse_order);
                    return -reverse_order;
                }
            }
            if self.port_model_order {
                let result = self.check_port_model_order(a, p1, p2);
                if result != 0 {
                    if result > 0 {
                        self.update(p1, p2, reverse_order);
                        return reverse_order;
                    } else {
                        self.update(p2, p1, reverse_order);
                        return -reverse_order;
                    }
                }
            }
        }

        if !a[p1].outgoing.is_empty() && !a[p2].outgoing.is_empty() {
            if both(PortSide::West) || both(PortSide::South) {
                reverse_order = -reverse_order;
            }
            let p1_target = a[p1].props.get::<LongEdgeTargetNode>();
            let p2_target = a[p2].props.get::<LongEdgeTargetNode>();

            if self.strategy == OrderingStrategy::PreferNodes {
                if let (Some(t1), Some(t2)) = (p1_target, p2_target) {
                    if a[t1].props.has::<ModelOrder>() && a[t2].props.has::<ModelOrder>() {
                        let max = a[self.graph]
                            .props
                            .get::<MaxModelOrderNodes>()
                            .expect("maxModelOrderNodes");
                        let p1_mo = calc(&a[t1].props, &a[t2].props, a, self.graph, max);
                        let p2_mo = calc(&a[t2].props, &a[t1].props, a, self.graph, max);
                        if p1_mo > p2_mo {
                            self.update(p1, p2, reverse_order);
                            return reverse_order;
                        } else {
                            self.update(p2, p1, reverse_order);
                            return -reverse_order;
                        }
                    }
                }
            }

            if self.port_model_order {
                let result = self.check_port_model_order(a, p1, p2);
                if result != 0 {
                    if result > 0 {
                        self.update(p1, p2, reverse_order);
                        return reverse_order;
                    } else {
                        self.update(p2, p1, reverse_order);
                        return -reverse_order;
                    }
                }
            }

            let e1 = a[p1].outgoing[0];
            let e2 = a[p2].outgoing[0];
            let mut p1_order = 0;
            let mut p2_order = 0;
            if a[e1].props.has::<ModelOrder>() {
                let off = (a[p1].outgoing.len() + a[p1].incoming.len()) as i32;
                p1_order = calc(&a[e1].props, &a[e2].props, a, self.graph, off);
            }
            if a[e2].props.has::<ModelOrder>() {
                let off = (a[p2].outgoing.len() + a[p2].incoming.len()) as i32;
                p2_order = calc(&a[e2].props, &a[e1].props, a, self.graph, off);
            }

            if p1_target.is_some() && p1_target == p2_target {
                if p1_order > p2_order {
                    self.update(p1, p2, reverse_order);
                    return reverse_order;
                } else {
                    self.update(p2, p1, reverse_order);
                    return -reverse_order;
                }
            }
            if let Some(map) = &self.target_node_model_order {
                // `containsKey(null)` is false: null is never a key.
                if let Some(&(_, v)) = map.iter().find(|(k, _)| Some(*k) == p1_target) {
                    p1_order = v;
                }
                if let Some(&(_, v)) = map.iter().find(|(k, _)| Some(*k) == p2_target) {
                    p2_order = v;
                }
            }
            if p1_order > p2_order {
                self.update(p1, p2, reverse_order);
                return reverse_order;
            } else {
                self.update(p2, p1, reverse_order);
                return -reverse_order;
            }
        }

        if !a[p1].incoming.is_empty() && !a[p2].outgoing.is_empty() {
            self.update(p1, p2, reverse_order);
            1
        } else if !a[p1].outgoing.is_empty() && !a[p2].incoming.is_empty() {
            self.update(p2, p1, reverse_order);
            -1
        } else if a[p1].props.has::<ModelOrder>() && a[p2].props.has::<ModelOrder>() {
            let n = a[a.port_node(p1)].ports.len() as i32;
            let p1_mo = calc(&a[p1].props, &a[p2].props, a, self.graph, n);
            let p2_mo = calc(&a[p2].props, &a[p1].props, a, self.graph, n);
            if both(PortSide::West) || both(PortSide::South) {
                reverse_order = -reverse_order;
            }
            if p1_mo > p2_mo {
                self.update(p1, p2, reverse_order);
                reverse_order
            } else {
                self.update(p2, p1, reverse_order);
                -reverse_order
            }
        } else {
            self.update(p2, p1, reverse_order);
            -reverse_order
        }
    }

    /// `checkPortModelOrder`.
    pub fn check_port_model_order(&self, a: &Arena, p1: PortId, p2: PortId) -> i32 {
        let n = a[a.port_node(p1)].ports.len() as i32;
        if a[p1].props.has::<ModelOrder>() && a[p2].props.has::<ModelOrder>() {
            let o1 = calc(&a[p1].props, &a[p2].props, a, self.graph, n);
            let o2 = calc(&a[p2].props, &a[p1].props, a, self.graph, n);
            return o1.cmp(&o2) as i32;
        }
        0
    }

    /// `updateBiggerAndSmallerAssociations`.
    fn update(&mut self, bigger_ori: PortId, smaller_ori: PortId, reverse_order: i32) {
        let (bigger, smaller) = if reverse_order < 0 {
            (smaller_ori, bigger_ori)
        } else {
            (bigger_ori, smaller_ori)
        };
        update_associations(
            &mut self.bigger_than,
            &mut self.smaller_than,
            bigger,
            smaller,
        );
    }

    /// `clearTransitiveOrdering`.
    pub fn clear_transitive_ordering(&mut self) {
        self.bigger_than = HashMap::new();
        self.smaller_than = HashMap::new();
    }
}

/// The shared body of `updateBiggerAndSmallerAssociations` (sets are only
/// queried for membership, so their iteration order does not matter).
pub(crate) fn update_associations<K: Copy + Eq + std::hash::Hash>(
    bigger_than: &mut HashMap<K, HashSet<K>>,
    smaller_than: &mut HashMap<K, HashSet<K>>,
    bigger: K,
    smaller: K,
) {
    bigger_than.get_mut(&bigger).unwrap().insert(smaller);
    smaller_than.get_mut(&smaller).unwrap().insert(bigger);
    // Java iterates the live set `biggerThan[smaller]`, which the loop does not change
    // (unless bigger == smaller); `biggerPortSmallerThan` is read live in `addAll`.
    for very_small in bigger_than[&smaller].clone() {
        bigger_than.get_mut(&bigger).unwrap().insert(very_small);
        let bst: Vec<K> = smaller_than[&bigger].iter().copied().collect();
        let s = smaller_than.get_mut(&very_small).unwrap();
        s.insert(bigger);
        s.extend(bst);
    }
    for very_big in smaller_than[&bigger].clone() {
        smaller_than.get_mut(&smaller).unwrap().insert(very_big);
        let sbt: Vec<K> = bigger_than[&smaller].iter().copied().collect();
        let s = bigger_than.get_mut(&very_big).unwrap();
        s.insert(smaller);
        s.extend(sbt);
    }
}

/// `checkReferenceLayer`.
fn check_reference_layer(layer: &[NodeId], p1_node: NodeId, p2_node: NodeId) -> i32 {
    for &n in layer {
        if n == p1_node {
            return -1;
        } else if n == p2_node {
            return 1;
        }
    }
    0
}
