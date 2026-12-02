//! `GreedySwitchHeuristic`: switches neighbouring nodes of a layer as long as
//! that reduces crossings (one-sided or two-sided).

use super::crossing_matrix_filler::CrossingMatrixFiller;
use super::switch_decider::{CrossingCountSide, GreedyGraphData, SwitchDecider};
use crate::elk::layered::graph::{Arena, NodeId};
use crate::elk::layered::p3order::layer_sweep_crossing_minimizer::CrossMinType;

/// `GreedySwitchHeuristic`.
#[derive(Clone, Debug)]
pub(crate) struct GreedySwitchHeuristic {
    greedy_switch_type: CrossMinType,
    switch_decider: Option<SwitchDecider>,
    port_positions: Vec<i32>,
    n_ports: i32,
}

impl GreedySwitchHeuristic {
    pub fn new(greedy_type: CrossMinType) -> Self {
        GreedySwitchHeuristic {
            greedy_switch_type: greedy_type,
            switch_decider: None,
            port_positions: Vec::new(),
            n_ports: 0,
        }
    }

    /// `minimizeCrossings(order, freeLayerIndex, forwardSweep, isFirstSweep)`.
    pub fn minimize_crossings(
        &mut self,
        a: &mut Arena,
        order: &mut [Vec<NodeId>],
        free_layer_index: usize,
        forward_sweep: bool,
        gd: &mut GreedyGraphData,
    ) -> bool {
        self.set_up(a, order, free_layer_index, forward_sweep, gd);
        self.continue_switching_until_no_improvement_in_layer(a, order, free_layer_index, gd)
    }

    /// `setFirstLayerOrder`.
    pub fn set_first_layer_order(
        &mut self,
        a: &mut Arena,
        order: &mut [Vec<NodeId>],
        is_forward_sweep: bool,
        gd: &mut GreedyGraphData,
    ) -> bool {
        let start = if is_forward_sweep { 0 } else { order.len() - 1 };
        self.set_up(a, order, start, is_forward_sweep, gd);
        self.sweep_downward_in_layer(a, order, start, gd)
    }

    fn set_up(
        &mut self,
        a: &Arena,
        order: &[Vec<NodeId>],
        free_layer_index: usize,
        forward_sweep: bool,
        gd: &mut GreedyGraphData,
    ) {
        let side = if forward_sweep {
            CrossingCountSide::West
        } else {
            CrossingCountSide::East
        };
        let filler =
            CrossingMatrixFiller::new(a, self.greedy_switch_type, order, free_layer_index, side);
        self.switch_decider = Some(SwitchDecider::new(
            a,
            free_layer_index,
            order,
            filler,
            &mut self.port_positions,
            gd,
            self.greedy_switch_type == CrossMinType::OneSidedGreedySwitch,
        ));
    }

    fn continue_switching_until_no_improvement_in_layer(
        &mut self,
        a: &mut Arena,
        order: &mut [Vec<NodeId>],
        free_layer_index: usize,
        gd: &mut GreedyGraphData,
    ) -> bool {
        let mut improved = false;
        loop {
            let continue_switching = self.sweep_downward_in_layer(a, order, free_layer_index, gd);
            improved |= continue_switching;
            if !continue_switching {
                break;
            }
        }
        improved
    }

    fn sweep_downward_in_layer(
        &mut self,
        a: &mut Arena,
        order: &mut [Vec<NodeId>],
        layer_index: usize,
        gd: &mut GreedyGraphData,
    ) -> bool {
        let mut continue_switching = false;
        let length = order[layer_index].len();
        for upper in 0..length.saturating_sub(1) {
            let lower = upper + 1;
            continue_switching |= self.switch_if_improves(a, order, layer_index, upper, lower, gd);
        }
        continue_switching
    }

    fn switch_if_improves(
        &mut self,
        a: &mut Arena,
        order: &mut [Vec<NodeId>],
        layer_index: usize,
        upper: usize,
        lower: usize,
        gd: &mut GreedyGraphData,
    ) -> bool {
        let decider = self.switch_decider.as_mut().expect("switch decider");
        if decider.does_switch_reduce_crossings(
            a,
            &order[layer_index],
            &mut self.port_positions,
            gd,
            upper,
            lower,
        ) {
            // exchangeNodes
            let a = &*a;
            let layer = &mut order[layer_index];
            decider.notify_of_switch(a, &mut self.port_positions, gd, layer[upper], layer[lower]);
            layer.swap(upper, lower);
            return true;
        }
        false
    }

    /// `alwaysImproves`.
    pub fn always_improves(&self) -> bool {
        self.greedy_switch_type != CrossMinType::OneSidedGreedySwitch
    }

    // ----- IInitializable --------------------------------------------------

    pub fn init_at_port_level(&mut self) {
        self.n_ports += 1;
    }

    pub fn init_at_layer_level(&mut self, a: &mut Arena, l: usize, order: &[Vec<NodeId>]) {
        let layer = a[order[l][0]].layer.expect("layer");
        a[layer].id = l as i32;
    }

    pub fn init_after_traversal(&mut self) {
        self.port_positions = vec![0; self.n_ports as usize];
    }
}
