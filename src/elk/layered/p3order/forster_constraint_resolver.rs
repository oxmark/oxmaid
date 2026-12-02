//! `ForsterConstraintResolver`: resolves in-layer ordering constraints after
//! the barycenter sort (Forster's constraint handling), merging nodes into
//! constraint groups when constraints are violated.
//!
//! Constraint groups are objects with identity in Java; here they live in an
//! arena (`groups`) and are referred to by index. The single-node groups are
//! the first entries; merged groups are appended while processing a layer.

use super::barycenter_heuristic::BarycenterState;
use crate::elk::layered::graph::{Arena, NodeId};
use crate::elk::layered::options::NodeType;
use crate::elk::layered::props::{
    InLayerLayoutUnit, InLayerSuccessorConstraints, InLayerSuccessorConstraintsBetweenNonDummies,
};

/// `ConstraintGroup`.
#[derive(Clone, Debug)]
struct ConstraintGroup {
    summed_weight: f64,
    degree: i32,
    nodes: Vec<NodeId>,
    outgoing_constraints: Option<Vec<usize>>,
    incoming_constraints: Option<Vec<usize>>,
    incoming_constraints_count: i32,
}

impl ConstraintGroup {
    fn single(node: NodeId) -> Self {
        ConstraintGroup {
            summed_weight: 0.0,
            degree: 0,
            nodes: vec![node],
            outgoing_constraints: None,
            incoming_constraints: None,
            incoming_constraints_count: 0,
        }
    }

    fn has_outgoing_constraints(&self) -> bool {
        self.outgoing_constraints
            .as_ref()
            .is_some_and(|v| !v.is_empty())
    }

    fn has_incoming_constraints(&self) -> bool {
        self.incoming_constraints
            .as_ref()
            .is_some_and(|v| !v.is_empty())
    }
}

/// `ForsterConstraintResolver`.
#[derive(Clone, Debug)]
pub(crate) struct ForsterConstraintResolver {
    constraints_between_non_dummies: bool,
    /// `LinkedHashMultimap<LNode, LNode>`.
    layout_units: Vec<(NodeId, Vec<NodeId>)>,
    pub barycenter_states: Vec<Vec<BarycenterState>>,
    /// `constraintGroups[layer][node]`: index into `groups`.
    constraint_groups: Vec<Vec<usize>>,
    groups: Vec<ConstraintGroup>,
    /// Number of single-node groups (merged groups come after them).
    base_groups: usize,
}

fn remove_first(v: &mut Vec<usize>, x: usize) -> bool {
    if let Some(i) = v.iter().position(|&y| y == x) {
        v.remove(i);
        true
    } else {
        false
    }
}

impl ForsterConstraintResolver {
    pub fn new(a: &Arena, order: &[Vec<NodeId>]) -> Self {
        let mut between = false;
        if !order.is_empty() && !order[0].is_empty() {
            let g = a.node_graph(order[0][0]).expect("graph");
            between = a[g]
                .props
                .get::<InLayerSuccessorConstraintsBetweenNonDummies>();
        }
        ForsterConstraintResolver {
            constraints_between_non_dummies: between,
            layout_units: Vec::new(),
            barycenter_states: vec![Vec::new(); order.len()],
            constraint_groups: vec![Vec::new(); order.len()],
            groups: Vec::new(),
            base_groups: 0,
        }
    }

    // ----- IInitializable --------------------------------------------------

    pub fn init_at_layer_level(&mut self, l: usize, order: &[Vec<NodeId>]) {
        self.barycenter_states[l] = Vec::with_capacity(order[l].len());
        self.constraint_groups[l] = vec![usize::MAX; order[l].len()];
    }

    pub fn init_at_node_level(&mut self, a: &Arena, l: usize, n: usize, order: &[Vec<NodeId>]) {
        self.init_node(a, order[l][n], true);
    }

    fn init_node(&mut self, a: &Arena, node: NodeId, full_init: bool) {
        let li = a[a[node].layer.expect("layer")].id as usize;
        let ni = a[node].id as usize;
        let gi = self.constraint_groups[li][ni];
        if gi == usize::MAX {
            self.groups.push(ConstraintGroup::single(node));
            self.base_groups = self.groups.len();
            self.constraint_groups[li][ni] = self.groups.len() - 1;
        } else {
            self.groups[gi] = ConstraintGroup::single(node);
        }
        if full_init {
            let states = &mut self.barycenter_states[li];
            if states.len() <= ni {
                states.resize(ni + 1, BarycenterState::new(node));
            }
            states[ni] = BarycenterState::new(node);
            if let Some(unit) = a[node].props.get::<InLayerLayoutUnit>() {
                match self.layout_units.iter_mut().find(|(k, _)| *k == unit) {
                    Some((_, v)) => {
                        if !v.contains(&node) {
                            v.push(node);
                        }
                    }
                    None => self.layout_units.push((unit, vec![node])),
                }
            }
        }
    }

    // ----- constraint processing ---------------------------------------------

    fn state_of(&mut self, a: &Arena, node: NodeId) -> &mut BarycenterState {
        let li = a[a[node].layer.expect("layer")].id as usize;
        &mut self.barycenter_states[li][a[node].id as usize]
    }

    fn group_of(&self, a: &Arena, node: NodeId) -> usize {
        let li = a[a[node].layer.expect("layer")].id as usize;
        self.constraint_groups[li][a[node].id as usize]
    }

    fn barycenter(&self, a: &Arena, g: usize) -> Option<f64> {
        let node = self.groups[g].nodes[0];
        let li = a[a[node].layer.expect("layer")].id as usize;
        self.barycenter_states[li][a[node].id as usize].barycenter
    }

    fn set_barycenter(&mut self, a: &Arena, g: usize, b: Option<f64>) {
        for i in 0..self.groups[g].nodes.len() {
            let node = self.groups[g].nodes[i];
            self.state_of(a, node).barycenter = b;
        }
    }

    /// `processConstraints(nodes)`.
    pub fn process_constraints(&mut self, a: &mut Arena, nodes: &mut Vec<NodeId>) {
        if self.constraints_between_non_dummies {
            self.process_constraints_impl(a, nodes, true);
            for &node in nodes.iter() {
                self.init_node(a, node, false);
            }
        }
        self.process_constraints_impl(a, nodes, false);
    }

    fn process_constraints_impl(
        &mut self,
        a: &mut Arena,
        nodes: &mut Vec<NodeId>,
        only_between_normal_nodes: bool,
    ) {
        // Merged groups of earlier calls are garbage.
        self.groups.truncate(self.base_groups);
        let mut groups: Vec<usize> = nodes.iter().map(|&n| self.group_of(a, n)).collect();
        self.build_constraints_graph(a, &groups, only_between_normal_nodes);
        while let Some((first, second)) = self.find_violated_constraint(a, &groups) {
            self.handle_violated_constraint(a, first, second, &mut groups);
        }
        nodes.clear();
        for &g in &groups {
            let b = self.barycenter(a, g);
            for i in 0..self.groups[g].nodes.len() {
                let node = self.groups[g].nodes[i];
                nodes.push(node);
                self.state_of(a, node).barycenter = b;
            }
        }
    }

    fn outgoing(&mut self, g: usize) -> &mut Vec<usize> {
        self.groups[g]
            .outgoing_constraints
            .get_or_insert_with(Vec::new)
    }

    fn build_constraints_graph(&mut self, a: &mut Arena, groups: &[usize], only_normal: bool) {
        for &g in groups {
            self.groups[g].outgoing_constraints = None;
            self.groups[g].incoming_constraints_count = 0;
        }
        let mut last_non_dummy: Option<NodeId> = None;
        for &g in groups {
            let node = self.groups[g].nodes[0];
            if only_normal && a[node].ty != NodeType::Normal {
                continue;
            }
            // getProperty stores the (cloneable) empty list default
            let succs = a[node]
                .props
                .get_mut::<InLayerSuccessorConstraints>()
                .clone();
            for succ in succs {
                if !only_normal || a[succ].ty == NodeType::Normal {
                    let sg = self.group_of(a, succ);
                    self.outgoing(g).push(sg);
                    self.groups[sg].incoming_constraints_count += 1;
                }
            }
            if !only_normal && a[node].ty == NodeType::Normal {
                if let Some(last) = last_non_dummy {
                    let last_unit = self.unit_nodes(last);
                    let cur_unit = self.unit_nodes(node);
                    for &lu in &last_unit {
                        for &cu in &cur_unit {
                            let lg = self.group_of(a, lu);
                            let cg = self.group_of(a, cu);
                            self.outgoing(lg).push(cg);
                            self.groups[cg].incoming_constraints_count += 1;
                        }
                    }
                }
                last_non_dummy = Some(node);
            }
        }
    }

    fn unit_nodes(&self, key: NodeId) -> Vec<NodeId> {
        self.layout_units
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, v)| v.clone())
            .unwrap_or_default()
    }

    fn find_violated_constraint(&mut self, a: &Arena, groups: &[usize]) -> Option<(usize, usize)> {
        let mut active: Option<Vec<usize>> = None;
        for &g in groups {
            self.groups[g].incoming_constraints = None;
            if self.groups[g].has_outgoing_constraints()
                && self.groups[g].incoming_constraints_count == 0
            {
                active.get_or_insert_with(Vec::new).push(g);
            }
        }
        if let Some(mut active) = active {
            while !active.is_empty() {
                let g = active.remove(0);
                if self.groups[g].has_incoming_constraints() {
                    let preds = self.groups[g]
                        .incoming_constraints
                        .clone()
                        .unwrap_or_default();
                    let gb = self.barycenter(a, g).expect("barycenter");
                    for pred in preds {
                        let pb = self.barycenter(a, pred).expect("barycenter");
                        // GWT's floatValue() keeps the double
                        if pb == gb {
                            let pi = groups.iter().position(|&x| x == pred);
                            let gi = groups.iter().position(|&x| x == g);
                            if pi.map_or(-1, |i| i as i64) > gi.map_or(-1, |i| i as i64) {
                                return Some((pred, g));
                            }
                        } else if pb > gb {
                            return Some((pred, g));
                        }
                    }
                }
                let succs = self.groups[g]
                    .outgoing_constraints
                    .clone()
                    .unwrap_or_default();
                for s in succs {
                    let list = self.groups[s]
                        .incoming_constraints
                        .get_or_insert_with(Vec::new);
                    list.insert(0, g);
                    let n = list.len() as i32;
                    if self.groups[s].incoming_constraints_count == n {
                        active.push(s);
                    }
                }
            }
        }
        None
    }

    fn handle_violated_constraint(
        &mut self,
        a: &Arena,
        first: usize,
        second: usize,
        node_groups: &mut Vec<usize>,
    ) {
        let new_group = self.new_merged_group(a, first, second);
        let new_b = self.barycenter(a, new_group);
        let mut i = 0;
        let mut already_inserted = false;
        while i < node_groups.len() {
            let g = node_groups[i];
            if g == first || g == second {
                node_groups.remove(i);
                continue;
            } else if !already_inserted
                && self.barycenter(a, g).expect("barycenter") > new_b.expect("barycenter")
            {
                node_groups.insert(i, new_group);
                already_inserted = true;
                // the next iteration looks at `g` again
                i += 1;
                continue;
            } else if self.groups[g].has_outgoing_constraints() {
                let out = self.outgoing(g);
                let f = remove_first(out, first);
                let s = remove_first(out, second);
                if f || s {
                    self.outgoing(g).push(new_group);
                    self.groups[new_group].incoming_constraints_count += 1;
                }
            }
            i += 1;
        }
        if !already_inserted {
            node_groups.push(new_group);
        }
    }

    /// `new ConstraintGroup(nodeGroup1, nodeGroup2)`.
    fn new_merged_group(&mut self, a: &Arena, g1: usize, g2: usize) -> usize {
        let mut nodes = self.groups[g1].nodes.clone();
        nodes.extend(self.groups[g2].nodes.iter().copied());
        let mut outgoing: Option<Vec<usize>> = None;
        if let Some(o1) = self.groups[g1].outgoing_constraints.clone() {
            let mut out = o1;
            remove_first(&mut out, g2);
            if let Some(o2) = self.groups[g2].outgoing_constraints.clone() {
                for candidate in o2 {
                    if candidate == g1 {
                        continue;
                    } else if out.contains(&candidate) {
                        self.groups[candidate].incoming_constraints_count -= 1;
                    } else {
                        out.push(candidate);
                    }
                }
            }
            outgoing = Some(out);
        } else if let Some(o2) = self.groups[g2].outgoing_constraints.clone() {
            let mut out = o2;
            remove_first(&mut out, g1);
            outgoing = Some(out);
        }
        let summed_weight = self.groups[g1].summed_weight + self.groups[g2].summed_weight;
        let degree = self.groups[g1].degree + self.groups[g2].degree;
        let ng = self.groups.len();
        self.groups.push(ConstraintGroup {
            summed_weight,
            degree,
            nodes,
            outgoing_constraints: outgoing,
            incoming_constraints: None,
            incoming_constraints_count: 0,
        });
        let b1 = self.barycenter(a, g1);
        let b2 = self.barycenter(a, g2);
        if degree > 0 {
            self.set_barycenter(a, ng, Some(summed_weight / degree as f64));
        } else if let (Some(x), Some(y)) = (b1, b2) {
            self.set_barycenter(a, ng, Some((x + y) / 2.0));
        } else if b1.is_some() {
            self.set_barycenter(a, ng, b1);
        } else if b2.is_some() {
            self.set_barycenter(a, ng, b2);
        }
        ng
    }
}
