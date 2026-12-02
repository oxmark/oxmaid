//! `RoutingDirector`: decides, for each self hyper loop, its leftmost and
//! rightmost port (where the loop starts and ends, clockwise).

use super::super::ordering::port_restorer::sorted_two_side_loop_port_sides;
use super::super::self_loop_holder::SelfLoopHolder;
use super::super::self_loop_type::SelfLoopType;
use crate::elk::layered::graph::Arena;
use crate::elk::layered::options::PortSide;

struct Director {
    port_penalties: Option<Vec<i32>>,
}

/// `determineLoopRoutes(slHolder)`.
pub(crate) fn determine_loop_routes(a: &mut Arena, h: &mut SelfLoopHolder) {
    for (i, p) in a[h.l_node].ports.clone().into_iter().enumerate() {
        a[p].id = i as i32;
    }
    for l in 0..h.sl_hyper_loops.len() {
        let mut ports = std::mem::take(&mut h.sl_hyper_loops[l].sl_ports);
        ports.sort_by_key(|&p| a[h.sl_ports[p].l_port].id);
        h.sl_hyper_loops[l].sl_ports = ports;
    }
    let mut d = Director {
        port_penalties: None,
    };
    for l in 0..h.sl_hyper_loops.len() {
        match h.sl_hyper_loops[l].self_loop_type {
            Some(SelfLoopType::OneSide) => {
                let side = a[h.l_port(h.sl_hyper_loops[l].sl_ports[0])].side;
                assign_leftmost_rightmost(a, h, l, side, side);
            }
            Some(SelfLoopType::TwoSidesCorner) => {
                let s = sorted_two_side_loop_port_sides(&h.sl_hyper_loops[l]);
                assign_leftmost_rightmost(a, h, l, s[0], s[1]);
            }
            Some(SelfLoopType::TwoSidesOpposing) => d.two_side_opposing(a, h, l),
            Some(SelfLoopType::ThreeSides) => {
                let sides = h.sl_hyper_loops[l].sides();
                let missing = [
                    PortSide::North,
                    PortSide::East,
                    PortSide::South,
                    PortSide::West,
                ]
                .into_iter()
                .find(|&s| !sides.contains(s))
                .expect("missing side");
                let (lm, rm) = match missing {
                    PortSide::North => (PortSide::East, PortSide::West),
                    PortSide::East => (PortSide::South, PortSide::North),
                    PortSide::South => (PortSide::West, PortSide::East),
                    _ => (PortSide::North, PortSide::South),
                };
                assign_leftmost_rightmost(a, h, l, lm, rm);
            }
            Some(SelfLoopType::FourSides) => d.four_sides(a, h, l),
            None => {}
        }
        compute_occupied_port_sides(a, h, l);
    }
}

fn compute_occupied_port_sides(a: &Arena, h: &mut SelfLoopHolder, l: usize) {
    let lp = &h.sl_hyper_loops[l];
    let mut cur = a[h.l_port(lp.leftmost_port.expect("leftmost"))].side;
    let target = a[h.l_port(lp.rightmost_port.expect("rightmost"))].side;
    let occ = &mut h.sl_hyper_loops[l].occupied_port_sides;
    while cur != target {
        occ.insert(cur);
        cur = cur.right();
    }
    occ.insert(cur);
}

fn lowest_port_on_side(a: &Arena, h: &SelfLoopHolder, l: usize, side: PortSide) -> usize {
    let ports = h.sl_hyper_loops[l].sl_ports_on_side(side);
    let mut best = ports[0];
    for &p in &ports[1..] {
        if a[h.l_port(p)].id < a[h.l_port(best)].id {
            best = p;
        }
    }
    best
}

fn highest_port_on_side(a: &Arena, h: &SelfLoopHolder, l: usize, side: PortSide) -> usize {
    let ports = h.sl_hyper_loops[l].sl_ports_on_side(side);
    let mut best = ports[0];
    for &p in &ports[1..] {
        if a[h.l_port(p)].id > a[h.l_port(best)].id {
            best = p;
        }
    }
    best
}

fn assign_leftmost_rightmost(
    a: &Arena,
    h: &mut SelfLoopHolder,
    l: usize,
    ls: PortSide,
    rs: PortSide,
) {
    let lm = lowest_port_on_side(a, h, l, ls);
    let rm = highest_port_on_side(a, h, l, rs);
    h.sl_hyper_loops[l].leftmost_port = Some(lm);
    h.sl_hyper_loops[l].rightmost_port = Some(rm);
}

impl Director {
    fn two_side_opposing(&mut self, a: &Arena, h: &mut SelfLoopHolder, l: usize) {
        let s = sorted_two_side_loop_port_sides(&h.sl_hyper_loops[l]);
        let o1l = lowest_port_on_side(a, h, l, s[0]);
        let o1r = highest_port_on_side(a, h, l, s[1]);
        let p1 = self.edge_penalty(a, h, o1l, o1r);
        let o2l = lowest_port_on_side(a, h, l, s[1]);
        let o2r = highest_port_on_side(a, h, l, s[0]);
        let p2 = self.edge_penalty(a, h, o2l, o2r);
        let lp = &mut h.sl_hyper_loops[l];
        if p1 <= p2 {
            lp.leftmost_port = Some(o1l);
            lp.rightmost_port = Some(o1r);
        } else {
            lp.leftmost_port = Some(o2l);
            lp.rightmost_port = Some(o2r);
        }
    }

    fn four_sides(&mut self, a: &Arena, h: &mut SelfLoopHolder, l: usize) {
        let sorted = h.sl_hyper_loops[l].sl_ports.clone();
        let mut worst_left = sorted[sorted.len() - 1];
        let mut worst_right = sorted[0];
        let mut worst = self.edge_penalty(a, h, worst_left, worst_right);
        for r in 1..sorted.len() {
            let (cl, cr) = (sorted[r - 1], sorted[r]);
            let p = self.edge_penalty(a, h, cl, cr);
            if p > worst {
                worst_left = cl;
                worst_right = cr;
                worst = p;
            }
        }
        h.sl_hyper_loops[l].leftmost_port = Some(worst_right);
        h.sl_hyper_loops[l].rightmost_port = Some(worst_left);
    }

    fn edge_penalty(&mut self, a: &Arena, h: &SelfLoopHolder, lm: usize, rm: usize) -> i32 {
        let ports = &a[h.l_node].ports;
        let pen = self.port_penalties.get_or_insert_with(|| {
            let mut sum = 0;
            ports
                .iter()
                .map(|&p| {
                    sum += if a.port_degree(p) == 0 { 1 } else { 3 };
                    sum
                })
                .collect()
        });
        let count = ports.len() as i32;
        let lid = a[h.l_port(lm)].id;
        let rid = a[h.l_port(rm)].id;
        let mut left_of_r = rid - 1;
        if left_of_r < 0 {
            left_of_r = count - 1;
        }
        if lid <= left_of_r {
            pen[left_of_r as usize] - pen[lid as usize]
        } else {
            pen[(count - 1) as usize] - pen[lid as usize] + pen[left_of_r as usize]
        }
    }
}
