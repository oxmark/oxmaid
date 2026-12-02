//! `GreedyPortDistributor`: switches neighbouring ports of a node side as long
//! as that reduces crossings (used with the two-sided greedy switch).

use super::counting::cross_min_util::port_side_range;
use super::counting::crossings_counter::CrossingsCounter;
use crate::elk::layered::graph::{Arena, NodeId, PortId};
use crate::elk::layered::intermediate::greedyswitch::between_layer_edge_two_node_crossings_counter::BetweenLayerEdgeTwoNodeCrossingsCounter;
use crate::elk::layered::options::PortSide;
use crate::elk::layered::props::{PortConstraintsProp, PortDummy};

/// `GreedyPortDistributor`.
#[derive(Clone, Debug)]
pub(crate) struct GreedyPortDistributor {
    crossings_counter: CrossingsCounter,
    n_ports: i32,
    port_pos: Vec<i32>,
    hierarchical_crossings_counter: Option<BetweenLayerEdgeTwoNodeCrossingsCounter>,
}

impl Default for GreedyPortDistributor {
    fn default() -> Self {
        Self::new()
    }
}

impl GreedyPortDistributor {
    pub fn new() -> Self {
        GreedyPortDistributor {
            crossings_counter: CrossingsCounter::new(),
            n_ports: 0,
            port_pos: Vec::new(),
            hierarchical_crossings_counter: None,
        }
    }

    /// `distributePortsWhileSweeping`.
    pub fn distribute_ports_while_sweeping(
        &mut self,
        a: &mut Arena,
        order: &[Vec<NodeId>],
        current_index: usize,
        is_forward_sweep: bool,
    ) -> bool {
        self.initialize(a, order, current_index, is_forward_sweep);
        self.distribute_ports_in_layer(a, order, current_index, is_forward_sweep)
    }

    fn distribute_ports_in_layer(
        &mut self,
        a: &mut Arena,
        order: &[Vec<NodeId>],
        current_index: usize,
        is_forward_sweep: bool,
    ) -> bool {
        let side = if is_forward_sweep {
            PortSide::West
        } else {
            PortSide::East
        };
        let mut improved = false;
        for &node in &order[current_index] {
            if a[node].props.get::<PortConstraintsProp>().is_order_fixed() {
                continue;
            }
            let nested = a[node].nested;
            let use_hierarchical = !port_side_range(a, node, side).is_empty() && nested.is_some();
            if let (true, Some(ng)) = (use_hierarchical, nested) {
                let inner: Vec<Vec<NodeId>> =
                    a[ng].layers.iter().map(|&l| a[l].nodes.clone()).collect();
                let idx = if is_forward_sweep { 0 } else { inner.len() - 1 };
                self.hierarchical_crossings_counter =
                    Some(BetweenLayerEdgeTwoNodeCrossingsCounter::new(a, &inner, idx));
            }
            improved |= self.distribute_ports_on_node(a, node, side, use_hierarchical);
        }
        improved
    }

    fn distribute_ports_on_node(
        &mut self,
        a: &mut Arena,
        node: NodeId,
        side: PortSide,
        use_hierarchical: bool,
    ) -> bool {
        // The side view (reversed on the south and west sides), as indices
        // into the node's port list.
        let range = port_side_range(a, node, side);
        let mut idx: Vec<usize> = range.collect();
        if side == PortSide::South || side == PortSide::West {
            idx.reverse();
        }
        let mut improved = false;
        loop {
            let mut continue_switching = false;
            for i in 0..idx.len().saturating_sub(1) {
                let upper = a[node].ports[idx[i]];
                let lower = a[node].ports[idx[i + 1]];
                if self.switching_decreases_crossings(a, upper, lower, use_hierarchical) {
                    improved = true;
                    // switchPorts
                    CrossingsCounter::switch_ports(a, &mut self.port_pos, upper, lower);
                    a[node].ports.swap(idx[i], idx[i + 1]);
                    continue_switching = true;
                }
            }
            if !continue_switching {
                break;
            }
        }
        improved
    }

    fn switching_decreases_crossings(
        &mut self,
        a: &Arena,
        upper: PortId,
        lower: PortId,
        use_hierarchical: bool,
    ) -> bool {
        let (mut upper_lower, mut lower_upper) = self
            .crossings_counter
            .count_crossings_between_ports_in_both_orders(a, &mut self.port_pos, upper, lower);
        if use_hierarchical {
            let un = a[upper].props.get::<PortDummy>();
            let ln = a[lower].props.get::<PortDummy>();
            if let (Some(un), Some(ln)) = (un, ln) {
                let h = self
                    .hierarchical_crossings_counter
                    .as_mut()
                    .expect("hierarchical crossings counter");
                h.count_both_side_crossings(a, un, ln);
                upper_lower += h.upper_lower_crossings();
                lower_upper += h.lower_upper_crossings();
            }
        }
        upper_lower > lower_upper
    }

    fn initialize(
        &mut self,
        a: &Arena,
        order: &[Vec<NodeId>],
        current_index: usize,
        is_forward_sweep: bool,
    ) {
        let pp = &mut self.port_pos;
        if is_forward_sweep && current_index > 0 {
            self.crossings_counter.init_for_counting_between(
                a,
                pp,
                &order[current_index - 1],
                &order[current_index],
            );
        } else if !is_forward_sweep && current_index < order.len() - 1 {
            self.crossings_counter.init_for_counting_between(
                a,
                pp,
                &order[current_index],
                &order[current_index + 1],
            );
        } else {
            self.crossings_counter
                .init_port_positions_for_in_layer_crossings(
                    a,
                    pp,
                    &order[current_index],
                    if is_forward_sweep {
                        PortSide::West
                    } else {
                        PortSide::East
                    },
                );
        }
    }

    // ----- IInitializable --------------------------------------------------

    pub fn init_at_node_level(&mut self, a: &Arena, l: usize, n: usize, order: &[Vec<NodeId>]) {
        self.n_ports += a[order[l][n]].ports.len() as i32;
    }

    pub fn init_after_traversal(&mut self) {
        self.port_pos = vec![0; self.n_ports as usize];
        self.crossings_counter = CrossingsCounter::new();
    }
}
