//! `PortListSorter`: sorts the port lists of nodes by side (and by order or
//! position where it is fixed), clockwise starting at the north side.

use std::cmp::Ordering;

use crate::elk::layered::graph::{Arena, EdgeId, GraphId, PortId};
use crate::elk::layered::options::{PortConstraints, PortSide, PortSortingStrategy};
use crate::elk::layered::props::{
    PortConstraintsProp, PortIndex, PortSortingStrategyProp, Reversed,
};

/// `PortListSorter.process`.
pub(crate) fn process(a: &mut Arena, g: GraphId) {
    let pss = a[g].props.get::<PortSortingStrategyProp>();
    for n in a.layered_nodes(g) {
        let pc = a[n].props.get::<PortConstraintsProp>();
        let mut ports = std::mem::take(&mut a[n].ports);
        if pc.is_order_fixed() {
            ports.sort_by(|&p1, &p2| cmp_combined(a, p1, p2));
        } else if pc.is_side_fixed() {
            ports.sort_by(|&p1, &p2| cmp_port_side(a, p1, p2));
            reverse_west_and_south_side(a, &mut ports);
            if pss == PortSortingStrategy::PortDegree {
                ports.sort_by(|&p1, &p2| cmp_port_degree_east_west(a, p1, p2));
            }
        }
        a[n].ports = ports;
        a.cache_port_sides(n);
    }
}

fn reverse_west_and_south_side(a: &Arena, ports: &mut [PortId]) {
    if ports.len() <= 1 {
        return;
    }
    let (lo, hi) = find_port_side_range(a, ports, PortSide::South);
    reverse(ports, lo, hi);
    let (lo, hi) = find_port_side_range(a, ports, PortSide::West);
    reverse(ports, lo, hi);
}

/// `findPortSideRange` (including Java's quirk of re-reading `lowIdx` in the
/// second loop).
fn find_port_side_range(a: &Arena, ports: &[PortId], side: PortSide) -> (usize, usize) {
    if ports.is_empty() {
        return (0, 0);
    }
    let mut current = a[ports[0]].side;
    let mut low = 0;
    let lb = side as usize;
    let hb = side as usize + 1;
    while low < ports.len() - 1 && (current as usize) < lb {
        low += 1;
        current = a[ports[low]].side;
    }
    let mut high = low;
    while high < ports.len() - 1 && (current as usize) < hb {
        high += 1;
        current = a[ports[low]].side;
    }
    (low, high)
}

fn reverse(ports: &mut [PortId], low: usize, high: usize) {
    if high <= low + 2 {
        return;
    }
    let n = (high - low) / 2;
    for i in 0..n {
        ports.swap(low + i, high - i - 1);
    }
}

/// `CMP_PORT_SIDE`.
pub(crate) fn cmp_port_side(a: &Arena, p1: PortId, p2: PortId) -> Ordering {
    (a[p1].side as i32 - a[p2].side as i32).cmp(&0)
}

fn real_degree(a: &Arena, edges: &[EdgeId]) -> i32 {
    edges
        .iter()
        .filter(|&&e| !a[e].props.get::<Reversed>())
        .count() as i32
}

/// `CMP_PORT_DEGREE_EAST_WEST`.
pub(crate) fn cmp_port_degree_east_west(a: &Arena, p1: PortId, p2: PortId) -> Ordering {
    if a[p1].side != a[p2].side {
        return Ordering::Equal;
    }
    match a[p1].side {
        PortSide::East => {
            (real_degree(a, &a[p2].outgoing) - real_degree(a, &a[p1].outgoing)).cmp(&0)
        }
        PortSide::West => {
            (real_degree(a, &a[p1].incoming) - real_degree(a, &a[p2].incoming)).cmp(&0)
        }
        _ => Ordering::Equal,
    }
}

/// `Double.compare` (-0.0 before 0.0, NaN last).
pub(crate) fn double_compare(x: f64, y: f64) -> Ordering {
    x.total_cmp(&y)
}

/// `CMP_FIXED_ORDER_AND_FIXED_POS`.
pub(crate) fn cmp_fixed_order_and_fixed_pos(a: &Arena, p1: PortId, p2: PortId) -> Ordering {
    let pc = a[a.port_node(p1)].props.get::<PortConstraintsProp>();
    if a[p1].side != a[p2].side || !pc.is_order_fixed() {
        return Ordering::Equal;
    }
    if pc == PortConstraints::FixedOrder {
        if let (Some(i1), Some(i2)) = (
            a[p1].props.get::<PortIndex>(),
            a[p2].props.get::<PortIndex>(),
        ) {
            let d = i1 - i2;
            if d != 0 {
                return d.cmp(&0);
            }
        }
    }
    let (q1, q2) = (a[p1].pos, a[p2].pos);
    match a[p1].side {
        PortSide::North => double_compare(q1.x, q2.x),
        PortSide::East => double_compare(q1.y, q2.y),
        PortSide::South => double_compare(q2.x, q1.x),
        PortSide::West => double_compare(q2.y, q1.y),
        PortSide::Undefined => panic!("Port side is undefined"),
    }
}

/// `CMP_COMBINED`.
pub(crate) fn cmp_combined(a: &Arena, p1: PortId, p2: PortId) -> Ordering {
    cmp_port_side(a, p1, p2).then_with(|| cmp_fixed_order_and_fixed_pos(a, p1, p2))
}
