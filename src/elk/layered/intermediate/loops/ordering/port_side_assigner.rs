//! `PortSideAssigner`: assigns sides to hidden self loop ports of nodes
//! whose port sides are not fixed.

use super::super::self_loop_holder::SelfLoopHolder;
use crate::elk::layered::graph::Arena;
use crate::elk::layered::options::{PortSide, SelfLoopDistributionStrategy};
use crate::elk::layered::props::EdgeRoutingSelfLoopDistribution;

/// `assignPortSides(slHolder)`.
pub(crate) fn assign_port_sides(a: &mut Arena, h: &mut SelfLoopHolder) {
    match a[h.l_node].props.get::<EdgeRoutingSelfLoopDistribution>() {
        SelfLoopDistributionStrategy::North => {
            for l in &h.sl_hyper_loops {
                for &p in &l.sl_ports {
                    if h.sl_ports[p].is_hidden {
                        a.set_side(h.sl_ports[p].l_port, PortSide::North);
                    }
                }
            }
        }
        SelfLoopDistributionStrategy::NorthSouth => assign_to_north_or_south_side(a, h),
        SelfLoopDistributionStrategy::Equally => assign_to_all_sides(a, h),
    }
}

fn hidden_ports(h: &SelfLoopHolder, loop_idx: usize) -> Vec<usize> {
    h.sl_hyper_loops[loop_idx]
        .sl_ports
        .iter()
        .copied()
        .filter(|&p| h.sl_ports[p].is_hidden)
        .collect()
}

fn assign_to_north_or_south_side(a: &mut Arena, h: &SelfLoopHolder) {
    let mut north = 0;
    let mut south = 0;
    for i in 0..h.sl_hyper_loops.len() {
        let hidden = hidden_ports(h, i);
        let side = if north <= south {
            north += hidden.len();
            PortSide::North
        } else {
            south += hidden.len();
            PortSide::South
        };
        for p in hidden {
            a.set_side(h.sl_ports[p].l_port, side);
        }
    }
}

/// `Target`: (first side, second side).
const TARGETS: [(PortSide, PortSide); 8] = [
    (PortSide::North, PortSide::North),
    (PortSide::South, PortSide::South),
    (PortSide::East, PortSide::East),
    (PortSide::West, PortSide::West),
    (PortSide::West, PortSide::North),
    (PortSide::North, PortSide::East),
    (PortSide::South, PortSide::West),
    (PortSide::East, PortSide::South),
];

fn assign_to_all_sides(a: &mut Arena, h: &mut SelfLoopHolder) {
    let mut sorted: Vec<usize> = (0..h.sl_hyper_loops.len()).collect();
    sorted.sort_by(|&l1, &l2| {
        h.sl_hyper_loops[l2]
            .sl_ports
            .len()
            .cmp(&h.sl_hyper_loops[l1].sl_ports.len())
    });
    for (cur, &l) in sorted.iter().enumerate() {
        assign_to_target(a, h, l, TARGETS[cur % TARGETS.len()]);
    }
}

fn assign_to_target(a: &mut Arena, h: &mut SelfLoopHolder, l: usize, target: (PortSide, PortSide)) {
    let mut ports = std::mem::take(&mut h.sl_hyper_loops[l].sl_ports);
    if target.0 != target.1 {
        ports.sort_by_key(|&p| a.port_net_flow(h.sl_ports[p].l_port));
    }
    let half = ports.len() / 2;
    for (i, &p) in ports.iter().enumerate() {
        if h.sl_ports[p].is_hidden {
            let side = if i < half { target.0 } else { target.1 };
            a.set_side(h.sl_ports[p].l_port, side);
        }
    }
    h.sl_hyper_loops[l].sl_ports = ports;
}
