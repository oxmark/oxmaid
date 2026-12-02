//! `SweepCopy`: a copy of a node order and the port orders of its nodes.

use std::cmp::Ordering;

use super::abstract_barycenter_port_distributor::java_double_compare;
use crate::elk::layered::graph::{Arena, GraphId, NodeId, PortId};
use crate::elk::layered::options::{JavaEnum, NodeType, PortConstraints, PortSide};
use crate::elk::layered::props::{
    InLayerLayoutUnit, Origin, OriginProp, PortConstraintsProp, PortIndex,
};

/// `SweepCopy`.
#[derive(Clone, Debug)]
pub(crate) struct SweepCopy {
    node_order: Vec<Vec<NodeId>>,
    port_orders: Vec<Vec<Vec<PortId>>>,
}

impl SweepCopy {
    /// `new SweepCopy(LNode[][])`.
    pub fn new(a: &Arena, order: &[Vec<NodeId>]) -> Self {
        SweepCopy {
            node_order: order.to_vec(),
            port_orders: order
                .iter()
                .map(|l| l.iter().map(|&n| a[n].ports.clone()).collect())
                .collect(),
        }
    }

    /// `nodes()`.
    pub fn nodes(&self) -> &[Vec<NodeId>] {
        &self.node_order
    }

    /// `transferNodeAndPortOrdersToGraph`.
    pub fn transfer_node_and_port_orders_to_graph(
        &self,
        a: &mut Arena,
        g: GraphId,
        set_port_constraints: bool,
    ) {
        let mut ns_dummies: Vec<NodeId> = Vec::new();
        let mut update_port_order: Vec<NodeId> = Vec::new();
        let layers = a[g].layers.clone();
        for (i, &layer) in layers.iter().enumerate() {
            ns_dummies.clear();
            for j in 0..a[layer].nodes.len() {
                let node = self.node_order[i][j];
                a[node].id = j as i32;
                if a[node].ty == NodeType::NorthSouthPort {
                    ns_dummies.push(node);
                }
                a[layer].nodes[j] = node;
                a[node].ports = self.port_orders[i][j].clone();
                if set_port_constraints
                    && !a[node].props.get::<PortConstraintsProp>().is_order_fixed()
                {
                    a[node]
                        .props
                        .set::<PortConstraintsProp>(PortConstraints::FixedOrder);
                }
            }
            for &dummy in &ns_dummies {
                let origin = assert_correct_port_sides(a, dummy);
                for n in [origin, dummy] {
                    if !update_port_order.contains(&n) {
                        update_port_order.push(n);
                    }
                }
            }
        }
        for node in update_port_order {
            let mut ports = std::mem::take(&mut a[node].ports);
            ports.sort_by(|&p1, &p2| cmp_combined(a, p1, p2));
            a[node].ports = ports;
            a.cache_port_sides(node);
        }
    }
}

/// `assertCorrectPortSides`: returns the dummy's origin node.
fn assert_correct_port_sides(a: &mut Arena, dummy: NodeId) -> NodeId {
    let origin = a[dummy]
        .props
        .get::<InLayerLayoutUnit>()
        .expect("layout unit");
    let dummy_port = a[dummy].ports[0];
    let dummy_origin = a[dummy_port].props.get::<OriginProp>();
    for port in a[origin].ports.clone() {
        if dummy_origin == Some(Origin::Port(port)) {
            if a[port].side == PortSide::North && a[dummy].id > a[origin].id {
                a.set_side(port, PortSide::South);
                if a[port].explicit_anchor {
                    let h = a[port].size.y;
                    let y = a[port].anchor.y;
                    a[port].anchor.y = h - y;
                }
            } else if a[port].side == PortSide::South && a[origin].id > a[dummy].id {
                a.set_side(port, PortSide::North);
                if a[port].explicit_anchor {
                    let h = a[port].size.y;
                    let y = a[port].anchor.y;
                    a[port].anchor.y = -(h - y);
                }
            }
            break;
        }
    }
    origin
}

/// `PortListSorter.CMP_COMBINED` (`CMP_PORT_SIDE` then
/// `CMP_FIXED_ORDER_AND_FIXED_POS`).
fn cmp_combined(a: &Arena, p1: PortId, p2: PortId) -> Ordering {
    let d = a[p1].side.ordinal() as i32 - a[p2].side.ordinal() as i32;
    if d != 0 {
        return d.cmp(&0);
    }
    let pc = a[a.port_node(p1)].props.get::<PortConstraintsProp>();
    if !pc.is_order_fixed() {
        return Ordering::Equal;
    }
    if pc == PortConstraints::FixedOrder {
        if let (Some(i1), Some(i2)) = (
            a[p1].props.get::<PortIndex>(),
            a[p2].props.get::<PortIndex>(),
        ) {
            let diff = i1 - i2;
            if diff != 0 {
                return diff.cmp(&0);
            }
        }
    }
    let (q1, q2) = (a[p1].pos, a[p2].pos);
    match a[p1].side {
        PortSide::North => java_double_compare(q1.x, q2.x),
        PortSide::East => java_double_compare(q1.y, q2.y),
        PortSide::South => java_double_compare(q2.x, q1.x),
        PortSide::West => java_double_compare(q2.y, q1.y),
        PortSide::Undefined => panic!("Port side is undefined"),
    }
}
