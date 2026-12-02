//! `PortRestorer`: puts hidden self loop ports back into their node's port
//! list, at positions that keep self loops short and free of crossings.

use super::super::self_hyper_loop::SelfHyperLoop;
use super::super::self_loop_holder::SelfLoopHolder;
use super::super::self_loop_type::SelfLoopType;
use crate::elk::layered::graph::{Arena, NodeId, PortId};
use crate::elk::layered::options::{EnumSet, PortSide, SelfLoopOrderingStrategy};
use crate::elk::layered::props::{EdgeRoutingSelfLoopOrdering, Origin, OriginProp, PortDummy};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Area {
    Start = 0,
    Middle = 1,
    End = 2,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AddMode {
    Prepend,
    Append,
}

/// The target areas: by side ordinal and area, lists of self loop ports.
struct Restorer {
    areas: Vec<Vec<Vec<usize>>>,
}

/// `restorePorts(slHolder, monitor)`.
pub(crate) fn restore_ports(a: &mut Arena, h: &mut SelfLoopHolder) {
    let mut r = Restorer {
        areas: vec![vec![Vec::new(); 3]; 5],
    };
    // `gatherSelfLoopsByType`: loops by type, in holder order.
    let by_type = |t: SelfLoopType| -> Vec<usize> {
        (0..h.sl_hyper_loops.len())
            .filter(|&i| h.sl_hyper_loops[i].self_loop_type == Some(t))
            .collect()
    };
    let ordering = a[h.l_node].props.get::<EdgeRoutingSelfLoopOrdering>();
    r.process_one_side_loops(a, h, by_type(SelfLoopType::OneSide), ordering);
    for l in by_type(SelfLoopType::TwoSidesCorner) {
        let sides = sorted_two_side_loop_port_sides(&h.sl_hyper_loops[l]);
        r.add_loop(h, l, sides[0], Area::End, AddMode::Prepend);
        r.add_loop(h, l, sides[1], Area::Start, AddMode::Append);
    }
    for l in by_type(SelfLoopType::ThreeSides) {
        let sides = determine_loop_constellation(&h.sl_hyper_loops[l]);
        r.add_loop(h, l, sides[0], Area::End, AddMode::Prepend);
        r.add_loop(h, l, sides[1], Area::Middle, AddMode::Append);
        r.add_loop(h, l, sides[2], Area::Start, AddMode::Append);
    }
    for l in by_type(SelfLoopType::FourSides) {
        let sides: Vec<PortSide> = h.sl_hyper_loops[l]
            .sl_ports_by_side
            .as_ref()
            .expect("ports by side")
            .iter()
            .map(|(s, _)| *s)
            .collect();
        for side in sides {
            r.add_loop(h, l, side, Area::Middle, AddMode::Append);
        }
    }
    for l in by_type(SelfLoopType::TwoSidesOpposing) {
        let sides = sorted_two_side_loop_port_sides(&h.sl_hyper_loops[l]);
        r.add_loop(h, l, sides[0], Area::End, AddMode::Prepend);
        r.add_loop(h, l, sides[1], Area::Start, AddMode::Append);
    }
    r.restore(a, h);
    for side in &r.areas {
        for area in side {
            for &p in area {
                h.sl_ports[p].is_hidden = false;
            }
        }
    }
    h.are_ports_hidden = false;
}

/// `sortedTwoSideLoopPortSides(slLoop)`.
pub(crate) fn sorted_two_side_loop_port_sides(l: &SelfHyperLoop) -> [PortSide; 2] {
    let mut sides: Vec<PortSide> = l
        .sl_ports_by_side
        .as_ref()
        .expect("ports by side")
        .iter()
        .map(|(s, _)| *s)
        .collect();
    sides.sort();
    let mut r = [sides[0], sides[1]];
    if r[0] == PortSide::North && r[1] == PortSide::West {
        r = [PortSide::West, PortSide::North];
    }
    r
}

fn determine_loop_constellation(l: &SelfHyperLoop) -> [PortSide; 3] {
    use PortSide::*;
    let s = l.sides();
    if !s.contains(North) {
        [East, South, West]
    } else if !s.contains(East) {
        [South, West, North]
    } else if !s.contains(South) {
        [West, North, East]
    } else {
        [North, East, South]
    }
}

impl Restorer {
    fn process_one_side_loops(
        &mut self,
        a: &Arena,
        h: &SelfLoopHolder,
        mut loops: Vec<usize>,
        ordering: SelfLoopOrderingStrategy,
    ) {
        if ordering == SelfLoopOrderingStrategy::ReverseStacked {
            loops.reverse();
        }
        for l in loops {
            let lp = &h.sl_hyper_loops[l];
            let side = a[h.sl_ports[lp.sl_ports[0]].l_port].side;
            let mut sorted = lp.sl_ports.clone();
            sorted.sort_by_key(|&p| h.sl_ports[p].sl_net_flow());
            match ordering {
                SelfLoopOrderingStrategy::Sequenced => {
                    self.add(h, &sorted, side, Area::Middle, AddMode::Append);
                }
                _ => {
                    let split = compute_port_list_split_index(h, &sorted);
                    self.add(h, &sorted[..split], side, Area::Middle, AddMode::Prepend);
                    self.add(h, &sorted[split..], side, Area::Middle, AddMode::Append);
                }
            }
        }
    }

    fn add_loop(
        &mut self,
        h: &SelfLoopHolder,
        l: usize,
        side: PortSide,
        area: Area,
        mode: AddMode,
    ) {
        let ports = h.sl_hyper_loops[l].sl_ports_on_side(side);
        self.add(h, &ports, side, area, mode);
    }

    fn add(
        &mut self,
        h: &SelfLoopHolder,
        ports: &[usize],
        side: PortSide,
        area: Area,
        mode: AddMode,
    ) {
        let mut hidden: Vec<usize> = ports
            .iter()
            .copied()
            .filter(|&p| h.sl_ports[p].is_hidden)
            .collect();
        hidden.reverse();
        let target = &mut self.areas[side as usize][area as usize];
        if mode == AddMode::Prepend {
            hidden.extend(target.iter().copied());
            *target = hidden;
        } else {
            target.extend(hidden);
        }
    }

    fn area(&self, side: PortSide, area: Area) -> &[usize] {
        &self.areas[side as usize][area as usize]
    }

    fn add_all(&self, a: &mut Arena, h: &SelfLoopHolder, side: PortSide, area: Area, n: NodeId) {
        for &p in self.area(side, area) {
            a.set_node(h.sl_ports[p].l_port, Some(n));
        }
    }

    fn restore(&self, a: &mut Arena, h: &SelfLoopHolder) {
        use PortSide::*;
        let n = h.l_node;
        let old: Vec<PortId> = std::mem::take(&mut a[n].ports);
        let mut next = 0;
        self.add_all(a, h, North, Area::Start, n);
        next = add_all_that(a, &old, next, n, |a, p| {
            a[p].side == North && is_ns_port_with_west_or_west_east_connections(a, p)
        });
        self.add_all(a, h, North, Area::Middle, n);
        next = add_all_that(a, &old, next, n, |a, p| a[p].side == North);
        self.add_all(a, h, North, Area::End, n);
        self.add_all(a, h, East, Area::Start, n);
        self.add_all(a, h, East, Area::Middle, n);
        next = add_all_that(a, &old, next, n, |a, p| a[p].side == East);
        self.add_all(a, h, East, Area::End, n);
        self.add_all(a, h, South, Area::Start, n);
        next = add_all_that(a, &old, next, n, |a, p| {
            a[p].side == South && is_ns_port_with_east_connections(a, p)
        });
        self.add_all(a, h, South, Area::Middle, n);
        next = add_all_that(a, &old, next, n, |a, p| a[p].side == South);
        self.add_all(a, h, South, Area::End, n);
        self.add_all(a, h, West, Area::Start, n);
        add_all_that(a, &old, next, n, |a, p| a[p].side == West);
        self.add_all(a, h, West, Area::Middle, n);
        self.add_all(a, h, West, Area::End, n);
    }
}

fn compute_port_list_split_index(h: &SelfLoopHolder, sorted: &[usize]) -> usize {
    let flow = |i: usize| h.sl_ports[sorted[i]].sl_net_flow();
    let mut pos = 0;
    while pos < sorted.len() && flow(pos) <= 0 {
        pos += 1;
    }
    if pos > 0 && pos + 1 < sorted.len() {
        return pos;
    }
    let mut nonneg = 0;
    while nonneg < sorted.len() && flow(nonneg) < 0 {
        nonneg += 1;
    }
    if nonneg > 0 && nonneg + 1 < sorted.len() {
        return nonneg;
    }
    sorted.len() / 2
}

/// `addAllThat`: appends old ports (directly to the list) while they match.
fn add_all_that(
    a: &mut Arena,
    old: &[PortId],
    from: usize,
    n: NodeId,
    cond: impl Fn(&Arena, PortId) -> bool,
) -> usize {
    for (i, &p) in old.iter().enumerate().skip(from) {
        if cond(a, p) {
            a[n].ports.push(p);
        } else {
            return i;
        }
    }
    old.len()
}

fn ns_port_connection_sides(a: &Arena, p: PortId) -> EnumSet<PortSide> {
    let mut s = EnumSet::none();
    if let Some(d) = a[p].props.get::<PortDummy>() {
        for &dp in &a[d].ports {
            if a[dp].props.get::<OriginProp>() == Some(Origin::Port(p)) && a.port_degree(dp) > 0 {
                s.insert(a[dp].side);
            }
        }
    }
    s
}

fn is_ns_port_with_west_or_west_east_connections(a: &Arena, p: PortId) -> bool {
    ns_port_connection_sides(a, p).contains(PortSide::West)
}

fn is_ns_port_with_east_connections(a: &Arena, p: PortId) -> bool {
    ns_port_connection_sides(a, p).contains(PortSide::East)
}
