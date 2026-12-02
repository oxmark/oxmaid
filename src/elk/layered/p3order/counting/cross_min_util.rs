//! `CrossMinUtil`, plus `LNode.getPortSideView` without caching side effects.

use crate::elk::layered::graph::{Arena, NodeId, PortId};
use crate::elk::layered::options::PortSide;

/// `LNode.getPortSideView(side)` as an index range into the node's ports.
/// Uses the cached indices when the node cached them, like Java.
pub(crate) fn port_side_range(a: &Arena, n: NodeId, side: PortSide) -> std::ops::Range<usize> {
    let node = &a[n];
    if node.port_sides_cached {
        if let Some(idx) = node.port_side_indices {
            return match idx[side as usize] {
                Some((x, y)) => x..y,
                None => 0..0,
            };
        }
    }
    // findPortIndices
    let ports = &node.ports;
    let mut idx: [Option<(usize, usize)>; 5] = [None; 5];
    let mut first = 0;
    let mut current = PortSide::North;
    let mut i = 0;
    while i < ports.len() {
        let s = a[ports[i]].side;
        if s != current {
            if first != i {
                idx[current as usize] = Some((first, i));
            }
            current = s;
            first = i;
        }
        i += 1;
    }
    idx[current as usize] = Some((first, i));
    match idx[side as usize] {
        Some((x, y)) => x..y,
        None => 0..0,
    }
}

/// `LNode.getPortSideView(side)`, copied.
pub(crate) fn port_side_view(a: &Arena, n: NodeId, side: PortSide) -> Vec<PortId> {
    a[n].ports[port_side_range(a, n, side)].to_vec()
}

/// `CrossMinUtil.inNorthSouthEastWestOrder`: the ports of `side`, east and
/// north in port order, south and west reversed.
pub(crate) fn in_north_south_east_west_order(a: &Arena, n: NodeId, side: PortSide) -> Vec<PortId> {
    match side {
        PortSide::East | PortSide::North => port_side_view(a, n, side),
        PortSide::South | PortSide::West => {
            let mut v = port_side_view(a, n, side);
            v.reverse();
            v
        }
        PortSide::Undefined => Vec::new(),
    }
}
