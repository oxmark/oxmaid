//! `org.eclipse.elk.alg.layered.intermediate.greedyswitch`: the greedy switch
//! crossing minimization heuristic, run by the `LayerSweepCrossingMinimizer`
//! with a greedy switch `CrossMinType`.

pub(crate) mod between_layer_edge_two_node_crossings_counter;
pub(crate) mod crossing_matrix_filler;
pub(crate) mod greedy_switch_heuristic;
pub(crate) mod north_south_edge_neighbouring_node_crossings_counter;
pub(crate) mod switch_decider;
