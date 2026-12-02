//! `SwitchDecider`: decides whether switching two neighbouring nodes of the
//! free layer reduces crossings.

use super::crossing_matrix_filler::CrossingMatrixFiller;
use super::north_south_edge_neighbouring_node_crossings_counter::NorthSouthEdgeNeighbouringNodeCrossingsCounter;
use crate::elk::layered::graph::{Arena, NodeId};
use crate::elk::layered::options::{NodeType, PortSide};
use crate::elk::layered::p3order::counting::cross_min_util::port_side_view;
use crate::elk::layered::p3order::counting::crossings_counter::{origin_port, CrossingsCounter};
use crate::elk::layered::props::{InLayerLayoutUnit, InLayerSuccessorConstraints, PortDummy};

/// `SwitchDecider.CrossingCountSide`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CrossingCountSide {
    West,
    East,
}

/// What the switch decider needs of the `GraphInfoHolder` of the graph being
/// swept. The parent's port positions are lent by the caller for the call.
#[derive(Clone, Debug, Default)]
pub(crate) struct GreedyGraphData {
    pub has_parent: bool,
    pub dont_sweep_into: bool,
    pub parent: Option<NodeId>,
    /// The parent graph's current node order.
    pub parent_node_order: Vec<Vec<NodeId>>,
    /// The parent graph's `GraphInfoHolder.portPositions()`.
    pub parent_port_positions: Vec<i32>,
}

/// `SwitchDecider`.
#[derive(Clone, Debug)]
pub(crate) struct SwitchDecider {
    left_in_layer_counter: CrossingsCounter,
    right_in_layer_counter: CrossingsCounter,
    north_south_counter: NorthSouthEdgeNeighbouringNodeCrossingsCounter,
    crossing_matrix_filler: CrossingMatrixFiller,
    parent_cross_counter: Option<CrossingsCounter>,
    count_crossings_caused_by_port_switch: bool,
}

impl SwitchDecider {
    /// `new SwitchDecider(...)`; `port_positions` is the heuristic's array.
    pub fn new(
        a: &Arena,
        free_layer_index: usize,
        graph: &[Vec<NodeId>],
        crossing_matrix_filler: CrossingMatrixFiller,
        port_positions: &mut [i32],
        gd: &mut GreedyGraphData,
        one_sided: bool,
    ) -> Self {
        assert!(
            free_layer_index < graph.len(),
            "Greedy SwitchDecider: Free layer not in graph."
        );
        let free_layer = &graph[free_layer_index];
        let mut left = CrossingsCounter::new();
        left.init_port_positions_for_in_layer_crossings(
            a,
            port_positions,
            free_layer,
            PortSide::West,
        );
        let mut right = CrossingsCounter::new();
        right.init_port_positions_for_in_layer_crossings(
            a,
            port_positions,
            free_layer,
            PortSide::East,
        );
        let north_south_counter =
            NorthSouthEdgeNeighbouringNodeCrossingsCounter::new(a, free_layer);
        let count = !one_sided
            && gd.has_parent
            && !gd.dont_sweep_into
            && a[free_layer[0]].ty == NodeType::ExternalPort;
        let mut d = SwitchDecider {
            left_in_layer_counter: left,
            right_in_layer_counter: right,
            north_south_counter,
            crossing_matrix_filler,
            parent_cross_counter: None,
            count_crossings_caused_by_port_switch: count,
        };
        if count {
            d.init_parent_crossings_counters(a, free_layer_index, graph.len(), gd);
        }
        d
    }

    fn init_parent_crossings_counters(
        &mut self,
        a: &Arena,
        free_layer_index: usize,
        length: usize,
        gd: &mut GreedyGraphData,
    ) {
        let parent_order = &gd.parent_node_order;
        let mut counter = CrossingsCounter::new();
        let parent = gd.parent.expect("parent");
        let pos = a[a[parent].layer.expect("layer")].id as usize;
        let empty: Vec<NodeId> = Vec::new();
        let left = if pos > 0 {
            &parent_order[pos - 1]
        } else {
            &empty
        };
        let middle = &parent_order[pos];
        let right = if pos + 1 < parent_order.len() {
            &parent_order[pos + 1]
        } else {
            &empty
        };
        let pp = &mut gd.parent_port_positions;
        if free_layer_index == length - 1 {
            counter.init_for_counting_between(a, pp, middle, right);
        } else {
            counter.init_for_counting_between(a, pp, left, middle);
        }
        self.parent_cross_counter = Some(counter);
    }

    /// `notifyOfSwitch`.
    pub fn notify_of_switch(
        &mut self,
        a: &Arena,
        port_positions: &mut [i32],
        gd: &mut GreedyGraphData,
        upper: NodeId,
        lower: NodeId,
    ) {
        self.left_in_layer_counter
            .switch_nodes(a, port_positions, upper, lower, PortSide::West);
        self.right_in_layer_counter
            .switch_nodes(a, port_positions, upper, lower, PortSide::East);
        if self.count_crossings_caused_by_port_switch {
            let up = origin_port(&a[upper].props);
            let lp = origin_port(&a[lower].props);
            CrossingsCounter::switch_ports(a, &mut gd.parent_port_positions, up, lp);
        }
    }

    /// `doesSwitchReduceCrossings`.
    #[allow(clippy::too_many_arguments)]
    pub fn does_switch_reduce_crossings(
        &mut self,
        a: &mut Arena,
        free_layer: &[NodeId],
        port_positions: &mut [i32],
        gd: &mut GreedyGraphData,
        upper_index: usize,
        lower_index: usize,
    ) -> bool {
        let upper = free_layer[upper_index];
        let lower = free_layer[lower_index];
        if constraints_prevent_switch(a, upper, lower) {
            return false;
        }
        let a = &*a;
        let left = self
            .left_in_layer_counter
            .count_in_layer_crossings_between_nodes_in_both_orders(
                a,
                port_positions,
                upper,
                lower,
                PortSide::West,
            );
        let right = self
            .right_in_layer_counter
            .count_in_layer_crossings_between_nodes_in_both_orders(
                a,
                port_positions,
                upper,
                lower,
                PortSide::East,
            );
        self.north_south_counter.count_crossings(a, upper, lower);
        let mut upper_lower = self
            .crossing_matrix_filler
            .get_crossing_matrix_entry(a, upper, lower)
            + left.0
            + right.0
            + self.north_south_counter.upper_lower_crossings();
        let mut lower_upper = self
            .crossing_matrix_filler
            .get_crossing_matrix_entry(a, lower, upper)
            + left.1
            + right.1
            + self.north_south_counter.lower_upper_crossings();
        if self.count_crossings_caused_by_port_switch {
            let up = origin_port(&a[upper].props);
            let lp = origin_port(&a[lower].props);
            let (f, s) = self
                .parent_cross_counter
                .as_mut()
                .expect("parent crossings counter")
                .count_crossings_between_ports_in_both_orders(
                    a,
                    &mut gd.parent_port_positions,
                    up,
                    lp,
                );
            upper_lower += f;
            lower_upper += s;
        }
        upper_lower > lower_upper
    }
}

fn constraints_prevent_switch(a: &mut Arena, upper: NodeId, lower: NodeId) -> bool {
    have_successor_constraints(a, upper, lower)
        || have_layout_unit_constraints(a, upper, lower)
        || are_normal_and_north_south_port_dummy(a, upper, lower)
}

fn have_successor_constraints(a: &mut Arena, upper: NodeId, lower: NodeId) -> bool {
    // getProperty stores the (cloneable) empty list default
    let c = a[upper].props.get_mut::<InLayerSuccessorConstraints>();
    !c.is_empty() && c.contains(&lower)
}

fn have_layout_unit_constraints(a: &Arena, upper: NodeId, lower: NodeId) -> bool {
    let neither_is_long_edge_dummy =
        a[upper].ty != NodeType::LongEdge && a[lower].ty != NodeType::LongEdge;
    let upper_unit = a[upper].props.get::<InLayerLayoutUnit>();
    let lower_unit = a[lower].props.get::<InLayerLayoutUnit>();
    let different_units = upper_unit != lower_unit;
    let mut have_units = part_of_multi_node_layout_unit(upper, upper_unit)
        || part_of_multi_node_layout_unit(lower, lower_unit);
    let upper_has_northern_edges = has_edges_on_side(a, upper, PortSide::North);
    let lower_has_southern_edges = has_edges_on_side(a, lower, PortSide::South);
    have_units |= has_edges_on_side(a, upper, PortSide::South)
        || has_edges_on_side(a, lower, PortSide::North);
    let constraint =
        (have_units && different_units) || (upper_has_northern_edges || lower_has_southern_edges);
    neither_is_long_edge_dummy && constraint
}

fn has_edges_on_side(a: &Arena, node: NodeId, side: PortSide) -> bool {
    port_side_view(a, node, side)
        .into_iter()
        .any(|p| a[p].props.get::<PortDummy>().is_some() || a.port_degree(p) > 0)
}

fn part_of_multi_node_layout_unit(node: NodeId, unit: Option<NodeId>) -> bool {
    unit.is_some_and(|u| u != node)
}

fn are_normal_and_north_south_port_dummy(a: &Arena, upper: NodeId, lower: NodeId) -> bool {
    let ns = |n: NodeId| a[n].ty == NodeType::NorthSouthPort;
    let normal = |n: NodeId| a[n].ty == NodeType::Normal;
    ns(upper) && normal(lower) || ns(lower) && normal(upper)
}
