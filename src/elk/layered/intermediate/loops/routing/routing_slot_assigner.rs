//! `RoutingSlotAssigner`: assigns routing slots to each self hyper loop for
//! each port side it spans, minimizing crossings between self loops.

use super::super::self_loop_holder::SelfLoopHolder;
use super::hyper_edge_cycle_detector::SegmentGraph;
use crate::elk::layered::graph::Arena;
use crate::elk::layered::options::PortSide;
use crate::elk::layered::props::Random;

struct Assigner {
    /// One segment per hyper loop, with the same index.
    graph: SegmentGraph,
    /// Per loop, indexed by port id: whether the loop runs along the port.
    activity: Vec<Vec<bool>>,
}

/// `assignRoutingSlots(slHolder)`.
pub(crate) fn assign_routing_slots(a: &mut Arena, h: &mut SelfLoopHolder) {
    let label_crossing_matrix = compute_label_crossing_matrix(h);
    let mut s = Assigner {
        graph: SegmentGraph::default(),
        activity: Vec::new(),
    };
    s.create_crossing_graph(a, h, &label_crossing_matrix);
    let g = a.node_graph(h.l_node).expect("graph");
    let mut random = a[g].props.get_mut::<Random>().take();
    s.graph
        .break_non_critical_cycles(random.as_mut().expect("random"));
    a[g].props.set::<Random>(random);
    s.do_assign_routing_slots(a, h, &label_crossing_matrix);
}

fn compute_label_crossing_matrix(h: &mut SelfLoopHolder) -> Vec<Vec<bool>> {
    let mut label_id = 0;
    for lp in &mut h.sl_hyper_loops {
        if let Some(l) = lp.sl_labels.as_mut() {
            l.id = label_id;
            label_id += 1;
        }
    }
    let n = label_id as usize;
    let mut m = vec![vec![false; n]; n];
    let loops = &h.sl_hyper_loops;
    for i1 in 0..loops.len() {
        if let Some(l1) = &loops[i1].sl_labels {
            for (i2, lp2) in loops.iter().enumerate().skip(i1 + 1) {
                if let Some(l2) = &lp2.sl_labels {
                    let overlap = labels_overlap(h, i1, i2);
                    m[l1.id as usize][l2.id as usize] = overlap;
                    m[l2.id as usize][l1.id as usize] = overlap;
                }
            }
        }
    }
    m
}

/// `labelsOverlap(slLoop1, slLoop2)`.
fn labels_overlap(h: &SelfLoopHolder, l1: usize, l2: usize) -> bool {
    let (Some(s1), Some(s2)) = (
        &h.sl_hyper_loops[l1].sl_labels,
        &h.sl_hyper_loops[l2].sl_labels,
    ) else {
        return false;
    };
    if s1.side != s2.side || s1.side == Some(PortSide::East) || s1.side == Some(PortSide::West) {
        return false;
    }
    let start1 = s1.position.x;
    let end1 = start1 + s1.size.x;
    let start2 = s2.position.x;
    let end2 = start2 + s2.size.x;
    start1 <= end2 && end1 >= start2
}

impl Assigner {
    fn create_crossing_graph(&mut self, a: &Arena, h: &SelfLoopHolder, m: &[Vec<bool>]) {
        for _ in &h.sl_hyper_loops {
            self.graph.add_segment();
        }
        self.compute_loop_activity(a, h);
        let n = h.sl_hyper_loops.len();
        for first in 0..n.saturating_sub(1) {
            for second in first + 1..n {
                self.create_dependencies(a, h, first, second, m);
            }
        }
    }

    fn compute_loop_activity(&mut self, a: &Arena, h: &SelfLoopHolder) {
        let count = a[h.l_node].ports.len() as i32;
        for lp in &h.sl_hyper_loops {
            let mut act = vec![false; count as usize];
            let mut idx = a[h.l_port(lp.leftmost_port.expect("leftmost"))].id - 1;
            let target = a[h.l_port(lp.rightmost_port.expect("rightmost"))].id;
            while idx != target {
                idx = (idx + 1) % count;
                act[idx as usize] = true;
            }
            self.activity.push(act);
        }
    }

    fn create_dependencies(
        &mut self,
        a: &Arena,
        h: &SelfLoopHolder,
        l1: usize,
        l2: usize,
        m: &[Vec<bool>],
    ) {
        let first_above = self.count_crossings(a, h, l1, l2);
        let second_above = self.count_crossings(a, h, l2, l1);
        if first_above < second_above {
            self.graph
                .create_and_add_regular(l1, l2, second_above - first_above);
        } else if second_above < first_above {
            self.graph
                .create_and_add_regular(l2, l1, first_above - second_above);
        } else if first_above != 0 || labels_overlap_matrix(h, l1, l2, m) {
            self.graph.create_and_add_regular(l1, l2, 0);
            self.graph.create_and_add_regular(l2, l1, 0);
        }
    }

    fn count_crossings(&self, a: &Arena, h: &SelfLoopHolder, upper: usize, lower: usize) -> i32 {
        let act = &self.activity[lower];
        h.sl_hyper_loops[upper]
            .sl_ports
            .iter()
            .filter(|&&p| act[a[h.l_port(p)].id as usize])
            .count() as i32
    }

    fn do_assign_routing_slots(&mut self, a: &Arena, h: &mut SelfLoopHolder, m: &[Vec<bool>]) {
        self.assign_raw_routing_slots_to_segments();
        self.assign_raw_routing_slots_to_loops(h);
        self.shift_towards_node(a, h, m);
    }

    fn assign_raw_routing_slots_to_segments(&mut self) {
        let g = &mut self.graph;
        let mut sinks = std::collections::VecDeque::new();
        for s in 0..g.segments.len() {
            let seg = &mut g.segments[s];
            seg.in_weight = seg.incoming.len() as i32;
            seg.out_weight = seg.outgoing.len() as i32;
            if seg.out_weight == 0 {
                seg.routing_slot = 0;
                sinks.push_back(s);
            }
        }
        while let Some(s) = sinks.pop_front() {
            let next = g.segments[s].routing_slot + 1;
            for i in 0..g.segments[s].incoming.len() {
                let d = g.segments[s].incoming[i];
                let src = g.deps[d].source.expect("source");
                let ss = &mut g.segments[src];
                ss.routing_slot = ss.routing_slot.max(next);
                ss.out_weight -= 1;
                if ss.out_weight == 0 {
                    sinks.push_back(src);
                }
            }
        }
    }

    fn assign_raw_routing_slots_to_loops(&self, h: &mut SelfLoopHolder) {
        for l in 0..h.sl_hyper_loops.len() {
            let slot = self.graph.segments[l].routing_slot;
            for side in h.sl_hyper_loops[l].occupied_port_sides.iter() {
                h.set_routing_slot(l, side, slot);
            }
        }
    }

    fn shift_towards_node(&self, a: &Arena, h: &mut SelfLoopHolder, m: &[Vec<bool>]) {
        let mut next_free = vec![0i32; a[h.l_node].ports.len()];
        for side in [
            PortSide::North,
            PortSide::East,
            PortSide::South,
            PortSide::West,
        ] {
            self.shift_towards_node_on_side(a, h, side, &mut next_free, m);
        }
    }

    fn shift_towards_node_on_side(
        &self,
        a: &Arena,
        h: &mut SelfLoopHolder,
        side: PortSide,
        next_free: &mut [i32],
        m: &[Vec<bool>],
    ) {
        let mut loops: Vec<usize> = (0..h.sl_hyper_loops.len())
            .filter(|&l| h.sl_hyper_loops[l].occupied_port_sides.contains(side))
            .collect();
        loops.sort_by_key(|&l| h.sl_hyper_loops[l].routing_slot(side));

        let mut min_idx = i32::MAX;
        let mut max_idx = i32::MIN;
        for &p in &a[h.l_node].ports {
            if a[p].side == side {
                min_idx = min_idx.min(a[p].id);
                max_idx = max_idx.max(a[p].id);
            }
        }

        if min_idx == i32::MAX {
            for (i, &l) in loops.iter().enumerate() {
                h.set_routing_slot(l, side, i as i32);
            }
        } else {
            let mut slot_assigned_to_label = vec![-1i32; m.len()];
            for &l in &loops {
                let active = &self.activity[l];
                let mut lowest = 0;
                for pi in min_idx..=max_idx {
                    if active[pi as usize] {
                        lowest = lowest.max(next_free[pi as usize]);
                    }
                }
                if let Some(labels) = &h.sl_hyper_loops[l].sl_labels {
                    let ours = labels.id as usize;
                    let conflicts: Vec<i32> = (0..m.len())
                        .filter(|&o| m[ours][o])
                        .map(|o| slot_assigned_to_label[o])
                        .collect();
                    while conflicts.contains(&lowest) {
                        lowest += 1;
                    }
                }
                h.set_routing_slot(l, side, lowest);
                for pi in min_idx..=max_idx {
                    if active[pi as usize] {
                        next_free[pi as usize] = lowest + 1;
                    }
                }
                if let Some(labels) = &h.sl_hyper_loops[l].sl_labels {
                    slot_assigned_to_label[labels.id as usize] = lowest;
                }
            }
        }
    }
}

/// `labelsOverlap(slLoop1, slLoop2, labelCrossingMatrix)`.
fn labels_overlap_matrix(h: &SelfLoopHolder, l1: usize, l2: usize, m: &[Vec<bool>]) -> bool {
    match (
        &h.sl_hyper_loops[l1].sl_labels,
        &h.sl_hyper_loops[l2].sl_labels,
    ) {
        (Some(a), Some(b)) => m[a.id as usize][b.id as usize],
        _ => false,
    }
}
