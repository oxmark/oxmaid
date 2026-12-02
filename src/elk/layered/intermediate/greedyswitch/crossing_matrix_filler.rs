//! `CrossingMatrixFiller`: lazily fills the matrix of between-layer crossings
//! of each pair of nodes of the free layer, in both orders.

use super::between_layer_edge_two_node_crossings_counter::BetweenLayerEdgeTwoNodeCrossingsCounter;
use super::switch_decider::CrossingCountSide;
use crate::elk::layered::graph::{Arena, NodeId};
use crate::elk::layered::p3order::layer_sweep_crossing_minimizer::CrossMinType;

/// `CrossingMatrixFiller`.
#[derive(Clone, Debug)]
pub(crate) struct CrossingMatrixFiller {
    is_crossing_matrix_filled: Vec<Vec<bool>>,
    crossing_matrix: Vec<Vec<i32>>,
    in_between_layer_crossing_counter: BetweenLayerEdgeTwoNodeCrossingsCounter,
    direction: CrossingCountSide,
    one_sided: bool,
}

impl CrossingMatrixFiller {
    pub fn new(
        a: &Arena,
        greedy_switch_type: CrossMinType,
        order: &[Vec<NodeId>],
        free_layer_index: usize,
        direction: CrossingCountSide,
    ) -> Self {
        let len = order[free_layer_index].len();
        CrossingMatrixFiller {
            is_crossing_matrix_filled: vec![vec![false; len]; len],
            crossing_matrix: vec![vec![0; len]; len],
            in_between_layer_crossing_counter: BetweenLayerEdgeTwoNodeCrossingsCounter::new(
                a,
                order,
                free_layer_index,
            ),
            direction,
            one_sided: greedy_switch_type == CrossMinType::OneSidedGreedySwitch,
        }
    }

    /// `getCrossingMatrixEntry`.
    pub fn get_crossing_matrix_entry(&mut self, a: &Arena, upper: NodeId, lower: NodeId) -> i32 {
        let (u, l) = (a[upper].id as usize, a[lower].id as usize);
        if !self.is_crossing_matrix_filled[u][l] {
            self.fill_crossing_matrix(a, upper, lower);
            self.is_crossing_matrix_filled[u][l] = true;
            self.is_crossing_matrix_filled[l][u] = true;
        }
        self.crossing_matrix[u][l]
    }

    fn fill_crossing_matrix(&mut self, a: &Arena, upper: NodeId, lower: NodeId) {
        let c = &mut self.in_between_layer_crossing_counter;
        if self.one_sided {
            match self.direction {
                CrossingCountSide::East => c.count_eastern_edge_crossings(a, upper, lower),
                CrossingCountSide::West => c.count_western_edge_crossings(a, upper, lower),
            }
        } else {
            c.count_both_side_crossings(a, upper, lower);
        }
        let (u, l) = (a[upper].id as usize, a[lower].id as usize);
        self.crossing_matrix[u][l] = c.upper_lower_crossings();
        self.crossing_matrix[l][u] = c.lower_upper_crossings();
    }
}
