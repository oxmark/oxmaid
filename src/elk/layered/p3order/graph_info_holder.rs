//! `GraphInfoHolder`: per-graph data of the layer sweep crossing minimizer,
//! with its heuristic, port distributor and crossings counter.
//!
//! `IInitializable.init` is written out in [`GraphInfoHolder::new`]: the
//! initializables are called in Java's order at each level.

use super::abstract_barycenter_port_distributor::{AbstractBarycenterPortDistributor, Kind};
use super::barycenter_heuristic::BarycenterHeuristic;
use super::counting::all_crossings_counter::AllCrossingsCounter;
use super::forster_constraint_resolver::ForsterConstraintResolver;
use super::greedy_port_distributor::GreedyPortDistributor;
use super::layer_sweep_crossing_minimizer::CrossMinType;
use super::layer_sweep_type_decider::LayerSweepTypeDecider;
use super::sweep_copy::SweepCopy;
use crate::elk::layered::graph::{Arena, GraphId, NodeId};
use crate::elk::layered::intermediate::greedyswitch::greedy_switch_heuristic::GreedySwitchHeuristic;
use crate::elk::layered::options::GraphProperties;
use crate::elk::layered::props::{CrossingMinimizationForceNodeModelOrder, GraphPropertiesProp};
use crate::elk::random::JavaRandom;

/// `ISweepPortDistributor`.
#[derive(Clone, Debug)]
pub(crate) enum PortDistributor {
    Barycenter(AbstractBarycenterPortDistributor),
    Greedy(GreedyPortDistributor),
}

impl PortDistributor {
    /// `ISweepPortDistributor.create`.
    fn create(cmt: CrossMinType, r: &mut JavaRandom, num_layers: usize) -> Self {
        if cmt == CrossMinType::TwoSidedGreedySwitch {
            PortDistributor::Greedy(GreedyPortDistributor::new())
        } else if r.next_boolean() {
            PortDistributor::Barycenter(AbstractBarycenterPortDistributor::new(
                Kind::NodeRelative,
                num_layers,
            ))
        } else {
            PortDistributor::Barycenter(AbstractBarycenterPortDistributor::new(
                Kind::LayerTotal,
                num_layers,
            ))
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
        match self {
            PortDistributor::Barycenter(d) => {
                d.distribute_ports_while_sweeping(a, order, current_index, is_forward_sweep)
            }
            PortDistributor::Greedy(d) => {
                d.distribute_ports_while_sweeping(a, order, current_index, is_forward_sweep)
            }
        }
    }
}

/// `ICrossingMinimizationHeuristic`.
#[derive(Clone, Debug)]
pub(crate) enum CrossMinimizer {
    Barycenter(BarycenterHeuristic),
    GreedySwitch(Box<GreedySwitchHeuristic>),
}

impl CrossMinimizer {
    /// `isDeterministic`.
    pub fn is_deterministic(&self) -> bool {
        matches!(self, CrossMinimizer::GreedySwitch(_))
    }

    /// `alwaysImproves`.
    pub fn always_improves(&self) -> bool {
        match self {
            CrossMinimizer::Barycenter(_) => false,
            CrossMinimizer::GreedySwitch(h) => h.always_improves(),
        }
    }
}

/// `GraphInfoHolder`.
#[derive(Clone, Debug)]
pub(crate) struct GraphInfoHolder {
    pub lgraph: GraphId,
    pub current_node_order: Vec<Vec<NodeId>>,
    pub currently_best_node_and_port_order: Option<SweepCopy>,
    pub best_node_and_port_order: Option<SweepCopy>,
    pub port_positions: Vec<i32>,
    pub use_bottom_up: bool,
    pub child_graphs: Vec<GraphId>,
    pub has_external_ports: bool,
    pub has_parent: bool,
    /// Index of the parent graph's holder.
    pub parent_graph_data: Option<usize>,
    pub parent: Option<NodeId>,
    pub cross_minimizer: CrossMinimizer,
    pub port_distributor: PortDistributor,
    pub crossings_counter: AllCrossingsCounter,
    n_ports: i32,
}

impl GraphInfoHolder {
    /// `new GraphInfoHolder(graph, crossMinType, graphs)`. `random` is the
    /// graph's own generator.
    pub fn new(
        a: &mut Arena,
        graph: GraphId,
        cross_min_type: CrossMinType,
        graphs: &[GraphInfoHolder],
        random: &mut JavaRandom,
    ) -> Self {
        let order: Vec<Vec<NodeId>> = a[graph]
            .layers
            .iter()
            .map(|&l| a[l].nodes.clone())
            .collect();
        let parent = a[graph].parent;
        let has_parent = parent.is_some();
        let parent_graph_data = parent.map(|p| {
            let pg = a.node_graph(p).expect("parent graph");
            let i = a[pg].id as usize;
            debug_assert!(i < graphs.len());
            i
        });
        // getProperty stores the (cloneable) EnumSet default
        let has_external_ports = a[graph]
            .props
            .get_mut::<GraphPropertiesProp>()
            .contains(GraphProperties::ExternalPorts);

        let n_layers = order.len();
        let mut crossings_counter = AllCrossingsCounter::new(n_layers);
        let mut port_distributor = PortDistributor::create(cross_min_type, random, n_layers);
        let mut decider = LayerSweepTypeDecider::new(n_layers);
        let mut cross_minimizer = if cross_min_type == CrossMinType::Barycenter {
            if a[graph]
                .props
                .get::<CrossingMinimizationForceNodeModelOrder>()
            {
                todo!("ModelOrderBarycenterHeuristic");
            }
            CrossMinimizer::Barycenter(BarycenterHeuristic::new(ForsterConstraintResolver::new(
                a, &order,
            )))
        } else if cross_min_type == CrossMinType::Median {
            todo!("MedianHeuristic");
        } else {
            CrossMinimizer::GreedySwitch(Box::new(GreedySwitchHeuristic::new(cross_min_type)))
        };

        // IInitializable.init([this, crossingsCounter, layerSweepTypeDecider,
        // portDistributor, (constraintResolver), crossMinimizer], order)
        let mut child_graphs = Vec::new();
        let mut n_ports = 0;
        for l in 0..order.len() {
            decider.init_at_layer_level(a, l, &order);
            if let PortDistributor::Barycenter(d) = &mut port_distributor {
                d.init_at_layer_level(l, &order);
            }
            match &mut cross_minimizer {
                CrossMinimizer::Barycenter(h) => {
                    h.constraint_resolver.init_at_layer_level(l, &order);
                    h.init_at_layer_level(a, l, &order);
                }
                CrossMinimizer::GreedySwitch(h) => h.init_at_layer_level(a, l, &order),
            }
            for n in 0..order[l].len() {
                let node = order[l][n];
                if let Some(nested) = a[node].nested {
                    child_graphs.push(nested);
                }
                crossings_counter.init_at_node_level(a, l, n, &order);
                decider.init_at_node_level(a, l, n, &order);
                match &mut port_distributor {
                    PortDistributor::Barycenter(d) => d.init_at_node_level(a, l, n, &order),
                    PortDistributor::Greedy(d) => d.init_at_node_level(a, l, n, &order),
                }
                if let CrossMinimizer::Barycenter(h) = &mut cross_minimizer {
                    h.constraint_resolver.init_at_node_level(a, l, n, &order);
                }
                for p in 0..a[node].ports.len() {
                    n_ports += 1;
                    crossings_counter.init_at_port_level(a, l, n, p, &order);
                    if let PortDistributor::Barycenter(d) = &mut port_distributor {
                        d.init_at_port_level(a, l, n, p, &order);
                    }
                    if let CrossMinimizer::GreedySwitch(h) = &mut cross_minimizer {
                        h.init_at_port_level();
                    }
                    let port = a[node].ports[p];
                    for edge in a.port_connected_edges(port) {
                        crossings_counter.init_at_edge_level(a, l, n, p, edge, &order);
                    }
                }
            }
        }
        let port_positions = vec![0; n_ports as usize];
        crossings_counter.init_after_traversal();
        match &mut port_distributor {
            PortDistributor::Barycenter(d) => d.init_after_traversal(),
            PortDistributor::Greedy(d) => d.init_after_traversal(),
        }
        if let CrossMinimizer::GreedySwitch(h) = &mut cross_minimizer {
            h.init_after_traversal();
        }

        let use_bottom_up =
            decider.use_bottom_up(a, graph, &order, parent, cross_minimizer.is_deterministic());

        GraphInfoHolder {
            lgraph: graph,
            current_node_order: order,
            currently_best_node_and_port_order: None,
            best_node_and_port_order: None,
            port_positions,
            use_bottom_up,
            child_graphs,
            has_external_ports,
            has_parent,
            parent_graph_data,
            parent,
            cross_minimizer,
            port_distributor,
            crossings_counter,
            n_ports,
        }
    }

    /// `dontSweepInto`.
    pub fn dont_sweep_into(&self) -> bool {
        self.use_bottom_up
    }

    /// `getBestSweep`.
    pub fn best_sweep(&self) -> Option<&SweepCopy> {
        if self.cross_minimizer.is_deterministic() {
            self.currently_best_node_and_port_order.as_ref()
        } else {
            self.best_node_and_port_order.as_ref()
        }
    }
}
