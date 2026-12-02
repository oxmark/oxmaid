//! `LayerSweepCrossingMinimizer`: minimizes crossings by sweeping through the
//! layers, ordering each free layer against its fixed neighbour, and sweeping
//! into child graphs hierarchically where that pays off.
//!
//! The `Random` of each graph (`InternalProperties.RANDOM`) is taken out of
//! the graph for the run and put back at the end; the root's generator is
//! also the minimizer's own `random`.

use super::graph_info_holder::{CrossMinimizer, GraphInfoHolder};
use super::sweep_copy::SweepCopy;
use crate::elk::layered::graph::{Arena, GraphId, NodeId, PortId};
use crate::elk::layered::intermediate::greedyswitch::switch_decider::GreedyGraphData;
use crate::elk::layered::options::{
    HierarchyHandling, NodeType, OrderingStrategy, PortConstraints, PortSide,
};
use crate::elk::layered::p3order::counting::cross_min_util::in_north_south_east_west_order;
use crate::elk::layered::p3order::counting::crossings_counter::origin_port;
use crate::elk::layered::props::{
    ConsiderModelOrderCrossingCounterNodeInfluence, ConsiderModelOrderCrossingCounterPortInfluence,
    ConsiderModelOrderStrategy, FirstTryWithInitialOrder, HierarchyHandlingProp, InsideConnections,
    PortConstraintsProp, PortDummy, Random, Thoroughness,
};
use crate::elk::random::JavaRandom;

/// `LayerSweepCrossingMinimizer.CrossMinType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CrossMinType {
    Barycenter,
    OneSidedGreedySwitch,
    TwoSidedGreedySwitch,
    Median,
}

/// `InternalProperties.SECOND_TRY_WITH_INITIAL_ORDER` has the same id as
/// `FIRST_TRY_WITH_INITIAL_ORDER` ("firstTryWithInitialOrder"), so both are
/// the same property.
type SecondTryWithInitialOrder = FirstTryWithInitialOrder;

/// `LayerSweepCrossingMinimizer(BARYCENTER).process`.
pub(crate) fn process(a: &mut Arena, g: GraphId) {
    process_with_type(a, g, CrossMinType::Barycenter);
}

/// `new LayerSweepCrossingMinimizer(cT).process`.
pub(crate) fn process_with_type(a: &mut Arena, g: GraphId, cross_min_type: CrossMinType) {
    let layers = &a[g].layers;
    let empty_graph = layers.is_empty() || layers.iter().all(|&l| a[l].nodes.is_empty());
    let single_node = layers.len() == 1 && a[layers[0]].nodes.len() == 1;
    let hierarchical =
        a[g].props.get::<HierarchyHandlingProp>() == HierarchyHandling::IncludeChildren;
    if empty_graph || (single_node && !hierarchical) {
        return;
    }
    let mut m = Minimizer {
        cross_min_type,
        holders: Vec::new(),
        rngs: Vec::new(),
        random_seed: 0,
        changed: Vec::new(),
    };
    let graphs_to_sweep_on = m.initialize(a, g);
    let first = graphs_to_sweep_on[0];
    let method = if !m.holders[first].cross_minimizer.is_deterministic() {
        Method::CompareDifferentRandomizedLayouts
    } else if m.holders[first].cross_minimizer.always_improves() {
        Method::NoCounter
    } else {
        Method::WithCounter
    };
    for gi in graphs_to_sweep_on {
        if !m.holders[gi].current_node_order.is_empty() {
            match method {
                Method::CompareDifferentRandomizedLayouts => {
                    m.compare_different_randomized_layouts(a, gi)
                }
                Method::NoCounter => m.minimize_crossings_no_counter(a, gi),
                Method::WithCounter => {
                    m.minimize_crossings_with_counter(a, gi);
                }
            }
            if m.holders[gi].has_parent {
                m.set_port_order_on_parent_graph(a, gi);
            }
        }
    }
    m.transfer_node_and_port_orders_to_graph(a);
    // Put the generators back.
    for (i, rng) in m.rngs.into_iter().enumerate() {
        let lg = m.holders[i].lgraph;
        a[lg].props.set::<Random>(Some(rng));
    }
}

#[derive(Clone, Copy)]
enum Method {
    CompareDifferentRandomizedLayouts,
    NoCounter,
    WithCounter,
}

struct Minimizer {
    cross_min_type: CrossMinType,
    holders: Vec<GraphInfoHolder>,
    /// Each holder's graph generator; `rngs[0]` is also `random`.
    rngs: Vec<JavaRandom>,
    random_seed: i64,
    /// `graphsWhoseNodeOrderChanged`, in insertion order.
    changed: Vec<usize>,
}

fn first_index(forward: bool, length: usize) -> i64 {
    if forward {
        0
    } else {
        length as i64 - 1
    }
}

fn end_index(forward: bool, length: usize) -> i64 {
    if forward {
        length as i64 - 1
    } else {
        0
    }
}

fn is_external_port_dummy(a: &Arena, n: NodeId) -> bool {
    a[n].ty == NodeType::ExternalPort
}

fn is_hierarchical(a: &Arena, p: PortId) -> bool {
    a[p].props.get::<InsideConnections>()
}

fn is_on_end_of_sweep_side(a: &Arena, p: PortId, forward: bool) -> bool {
    if forward {
        a[p].side == PortSide::East
    } else {
        a[p].side == PortSide::West
    }
}

impl Minimizer {
    /// `initialize`: traverses the inclusion tree breadth-first.
    fn initialize(&mut self, a: &mut Arena, root: GraphId) -> Vec<usize> {
        let mut root_rng = a[root].props.get::<Random>().expect("random");
        self.random_seed = root_rng.next_long();
        let mut graphs_to_sweep_on: Vec<usize> = Vec::new();
        let mut graphs: Vec<GraphId> = vec![root];
        let mut i = 0;
        while i < graphs.len() {
            let graph = graphs[i];
            a[graph].id = i as i32;
            i += 1;
            let mut rng = if graph == root {
                root_rng.clone()
            } else {
                a[graph].props.get::<Random>().expect("random")
            };
            let gd = GraphInfoHolder::new(a, graph, self.cross_min_type, &self.holders, &mut rng);
            if graph == root {
                root_rng = rng.clone();
            }
            graphs.extend(gd.child_graphs.iter().copied());
            let dont = gd.dont_sweep_into();
            self.holders.push(gd);
            self.rngs.push(rng);
            if dont {
                graphs_to_sweep_on.insert(0, self.holders.len() - 1);
            }
        }
        graphs_to_sweep_on
    }

    fn holder_of_graph(&self, a: &Arena, g: GraphId) -> usize {
        a[g].id as usize
    }

    fn set_port_order_on_parent_graph(&mut self, a: &mut Arena, gi: usize) {
        let h = &self.holders[gi];
        if h.has_external_ports {
            if let Some(best) = h.best_sweep() {
                let nodes = best.nodes().to_vec();
                let parent = h.parent.expect("parent");
                sort_ports_by_dummy_positions_in_last_layer(a, &nodes, parent, true);
                sort_ports_by_dummy_positions_in_last_layer(a, &nodes, parent, false);
                a[parent]
                    .props
                    .set::<PortConstraintsProp>(PortConstraints::FixedOrder);
            }
        }
    }

    /// `minimizeCrossingsNoCounter`.
    fn minimize_crossings_no_counter(&mut self, a: &mut Arena, gi: usize) {
        let mut forward = self.rngs[0].next_boolean();
        let mut improved = true;
        while improved {
            improved = self.set_first_layer_order(a, gi, forward);
            improved |= self.sweep_reducing_crossings(a, gi, forward, false);
            forward = !forward;
        }
        self.set_currently_best_node_orders(a);
    }

    /// `compareDifferentRandomizedLayouts`.
    fn compare_different_randomized_layouts(&mut self, a: &mut Arena, gi: usize) {
        self.rngs[0] = JavaRandom::new(self.random_seed);
        self.changed.clear();
        let lg = self.holders[gi].lgraph;
        let p = &a[lg].props;
        if p.get::<ConsiderModelOrderCrossingCounterNodeInfluence>() != 0.0
            || p.get::<ConsiderModelOrderCrossingCounterPortInfluence>() != 0.0
        {
            todo!("minimizeCrossingsNodePortOrderWithCounter (ModelOrderNodeComparator)");
        }
        let mut best = i32::MAX;
        if a[lg].props.get::<ConsiderModelOrderStrategy>() != OrderingStrategy::None {
            a[lg].props.set::<FirstTryWithInitialOrder>(true);
        }
        let thoroughness = a[lg].props.get::<Thoroughness>();
        for _ in 0..thoroughness {
            let crossings = self.minimize_crossings_with_counter(a, gi);
            if crossings < best {
                best = crossings;
                self.save_all_node_orders_of_changed_graphs();
                if best == 0 {
                    break;
                }
            }
        }
    }

    /// `minimizeCrossingsWithCounter`.
    fn minimize_crossings_with_counter(&mut self, a: &mut Arena, gi: usize) -> i32 {
        let mut forward = self.rngs[0].next_boolean();
        let lg = self.holders[gi].lgraph;
        let initial = self.count_current_number_of_crossings(a, gi);
        if initial == 0 && a[lg].props.get::<FirstTryWithInitialOrder>() {
            return 0;
        }
        let first_try = a[lg].props.get::<FirstTryWithInitialOrder>();
        let second_try = a[lg].props.get::<SecondTryWithInitialOrder>();
        if (!first_try && !second_try)
            || a[lg].props.get::<ConsiderModelOrderStrategy>() == OrderingStrategy::None
        {
            self.set_first_layer_order(a, gi, forward);
        } else {
            forward = first_try;
        }
        self.sweep_reducing_crossings(a, gi, forward, true);
        if a[lg].props.get::<SecondTryWithInitialOrder>() {
            a[lg].props.set::<SecondTryWithInitialOrder>(false);
        }
        if a[lg].props.get::<FirstTryWithInitialOrder>() {
            a[lg].props.set::<FirstTryWithInitialOrder>(false);
            a[lg].props.set::<SecondTryWithInitialOrder>(true);
        }
        let mut crossings = self.count_current_number_of_crossings(a, gi);
        loop {
            self.set_currently_best_node_orders(a);
            if crossings == 0 {
                return 0;
            }
            forward = !forward;
            let old = crossings;
            self.sweep_reducing_crossings(a, gi, forward, false);
            crossings = self.count_current_number_of_crossings(a, gi);
            if old <= crossings {
                return old;
            }
        }
    }

    /// `countCurrentNumberOfCrossings`.
    fn count_current_number_of_crossings(&mut self, a: &Arena, gi: usize) -> i32 {
        let h = &mut self.holders[gi];
        let mut total = h
            .crossings_counter
            .count_all_crossings(a, &h.current_node_order);
        let children = h.child_graphs.clone();
        for child in children {
            let ci = self.holder_of_graph(a, child);
            if !self.holders[ci].dont_sweep_into() {
                total += self.count_current_number_of_crossings(a, ci);
            }
        }
        total
    }

    /// The data the greedy switch heuristic needs about holder `gi`; the
    /// parent's port positions are lent and must be given back.
    fn greedy_graph_data(&mut self, gi: usize) -> GreedyGraphData {
        if !matches!(
            self.holders[gi].cross_minimizer,
            CrossMinimizer::GreedySwitch(_)
        ) {
            return GreedyGraphData::default();
        }
        let h = &self.holders[gi];
        let mut gd = GreedyGraphData {
            has_parent: h.has_parent,
            dont_sweep_into: h.dont_sweep_into(),
            parent: h.parent,
            ..Default::default()
        };
        if let Some(p) = h.parent_graph_data {
            gd.parent_node_order = self.holders[p].current_node_order.clone();
            gd.parent_port_positions = std::mem::take(&mut self.holders[p].port_positions);
        }
        gd
    }

    fn give_back(&mut self, gi: usize, gd: GreedyGraphData) {
        if let (true, Some(p)) = (
            matches!(
                self.holders[gi].cross_minimizer,
                CrossMinimizer::GreedySwitch(_)
            ),
            self.holders[gi].parent_graph_data,
        ) {
            self.holders[p].port_positions = gd.parent_port_positions;
        }
    }

    /// `crossMinimizer().setFirstLayerOrder(currentNodeOrder, isForwardSweep)`.
    fn set_first_layer_order(&mut self, a: &mut Arena, gi: usize, forward: bool) -> bool {
        let mut gd = self.greedy_graph_data(gi);
        let h = &mut self.holders[gi];
        let r = match (&mut h.cross_minimizer, &h.port_distributor) {
            (
                CrossMinimizer::Barycenter(bh),
                super::graph_info_holder::PortDistributor::Barycenter(pd),
            ) => bh.set_first_layer_order(
                a,
                &mut h.current_node_order,
                forward,
                pd,
                &mut self.rngs[gi],
            ),
            (CrossMinimizer::GreedySwitch(gs), _) => {
                gs.set_first_layer_order(a, &mut h.current_node_order, forward, &mut gd)
            }
            _ => unreachable!("barycenter heuristic without barycenter port distributor"),
        };
        self.give_back(gi, gd);
        r
    }

    /// `crossMinimizer().minimizeCrossings(...)`.
    fn minimize_crossings_in_layer(
        &mut self,
        a: &mut Arena,
        gi: usize,
        free_layer_index: usize,
        forward: bool,
        is_first_sweep: bool,
    ) -> bool {
        let mut gd = self.greedy_graph_data(gi);
        let h = &mut self.holders[gi];
        let r = match (&mut h.cross_minimizer, &mut h.port_distributor) {
            (
                CrossMinimizer::Barycenter(bh),
                super::graph_info_holder::PortDistributor::Barycenter(pd),
            ) => bh.minimize_crossings(
                a,
                &mut h.current_node_order,
                free_layer_index,
                forward,
                is_first_sweep,
                pd,
                &mut self.rngs[gi],
            ),
            (CrossMinimizer::GreedySwitch(gs), _) => gs.minimize_crossings(
                a,
                &mut h.current_node_order,
                free_layer_index,
                forward,
                &mut gd,
            ),
            _ => unreachable!("barycenter heuristic without barycenter port distributor"),
        };
        self.give_back(gi, gd);
        r
    }

    fn distribute_ports(&mut self, a: &mut Arena, gi: usize, index: usize, forward: bool) -> bool {
        let h = &mut self.holders[gi];
        h.port_distributor
            .distribute_ports_while_sweeping(a, &h.current_node_order, index, forward)
    }

    /// `sweepReducingCrossings`.
    fn sweep_reducing_crossings(
        &mut self,
        a: &mut Arena,
        gi: usize,
        forward: bool,
        first_sweep: bool,
    ) -> bool {
        let length = self.holders[gi].current_node_order.len();
        let fi = first_index(forward, length) as usize;
        let mut improved = self.distribute_ports(a, gi, fi, forward);
        let first_layer = self.holders[gi].current_node_order[fi].clone();
        improved |= self.sweep_in_hierarchical_nodes(a, &first_layer, forward, first_sweep);
        let lg = self.holders[gi].lgraph;
        let mut i: i64 = if forward { 1 } else { length as i64 - 2 };
        while if forward { i < length as i64 } else { i >= 0 } {
            let iu = i as usize;
            let p = a[lg].props.get::<FirstTryWithInitialOrder>();
            let is_first = first_sweep && !p && !a[lg].props.get::<SecondTryWithInitialOrder>();
            improved |= self.minimize_crossings_in_layer(a, gi, iu, forward, is_first);
            improved |= self.distribute_ports(a, gi, iu, forward);
            let layer = self.holders[gi].current_node_order[iu].clone();
            improved |= self.sweep_in_hierarchical_nodes(a, &layer, forward, first_sweep);
            i += if forward { 1 } else { -1 };
        }
        if !self.changed.contains(&gi) {
            self.changed.push(gi);
        }
        improved
    }

    fn sweep_in_hierarchical_nodes(
        &mut self,
        a: &mut Arena,
        layer: &[NodeId],
        forward: bool,
        first_sweep: bool,
    ) -> bool {
        let mut improved = false;
        for &node in layer {
            if let Some(nested) = a[node].nested {
                let ni = self.holder_of_graph(a, nested);
                if !self.holders[ni].dont_sweep_into() {
                    improved |= self.sweep_in_hierarchical_node(a, forward, node, first_sweep);
                }
            }
        }
        improved
    }

    fn sweep_in_hierarchical_node(
        &mut self,
        a: &mut Arena,
        forward: bool,
        node: NodeId,
        first_sweep: bool,
    ) -> bool {
        let nested = a[node].nested.expect("nested graph");
        let ni = self.holder_of_graph(a, nested);
        let len = self.holders[ni].current_node_order.len();
        let start = first_index(forward, len) as usize;
        let first_node = self.holders[ni].current_node_order[start][0];
        if is_external_port_dummy(a, first_node) {
            let side = if forward {
                PortSide::West
            } else {
                PortSide::East
            };
            let sorted = sort_port_dummies_by_port_positions(
                a,
                node,
                &self.holders[ni].current_node_order[start],
                side,
            );
            self.holders[ni].current_node_order[start] = sorted;
        } else {
            self.set_first_layer_order(a, ni, forward);
        }
        let improved = self.sweep_reducing_crossings(a, ni, forward, first_sweep);
        let order = self.holders[ni].current_node_order.clone();
        let parent = self.holders[ni].parent.expect("parent");
        sort_ports_by_dummy_positions_in_last_layer(a, &order, parent, forward);
        improved
    }

    fn save_all_node_orders_of_changed_graphs(&mut self) {
        for &gi in &self.changed {
            let h = &mut self.holders[gi];
            h.best_node_and_port_order = Some(
                h.currently_best_node_and_port_order
                    .clone()
                    .expect("currently best order"),
            );
        }
    }

    fn set_currently_best_node_orders(&mut self, a: &Arena) {
        for &gi in &self.changed {
            let h = &mut self.holders[gi];
            h.currently_best_node_and_port_order = Some(SweepCopy::new(a, &h.current_node_order));
        }
    }

    fn transfer_node_and_port_orders_to_graph(&self, a: &mut Arena) {
        for h in &self.holders {
            if let Some(best) = h.best_sweep() {
                best.transfer_node_and_port_orders_to_graph(a, h.lgraph, true);
            }
        }
    }
}

/// `sortPortsByDummyPositionsInLastLayer`.
fn sort_ports_by_dummy_positions_in_last_layer(
    a: &mut Arena,
    order: &[Vec<NodeId>],
    parent: NodeId,
    on_right_most_layer: bool,
) {
    let end = end_index(on_right_most_layer, order.len()) as usize;
    let last_layer = &order[end];
    let mut j = first_index(on_right_most_layer, last_layer.len());
    if !is_external_port_dummy(a, last_layer[j as usize]) {
        return;
    }
    for i in 0..a[parent].ports.len() {
        let port = a[parent].ports[i];
        if is_on_end_of_sweep_side(a, port, on_right_most_layer) && is_hierarchical(a, port) {
            let origin = origin_port(&a[last_layer[j as usize]].props);
            a[parent].ports[i] = origin;
            j += if on_right_most_layer { 1 } else { -1 };
        }
    }
}

/// `sortPortDummiesByPortPositions`.
fn sort_port_dummies_by_port_positions(
    a: &Arena,
    parent_node: NodeId,
    layer_close_to_node_edge: &[NodeId],
    side: PortSide,
) -> Vec<NodeId> {
    let mut sorted: Vec<NodeId> = Vec::with_capacity(layer_close_to_node_edge.len());
    for port in in_north_south_east_west_order(a, parent_node, side) {
        if is_hierarchical(a, port) {
            assert!(
                sorted.len() < layer_close_to_node_edge.len(),
                "ArrayIndexOutOfBoundsException"
            );
            sorted.push(a[port].props.get::<PortDummy>().expect("port dummy"));
        }
    }
    if sorted.len() < layer_close_to_node_edge.len() {
        panic!(
            "Expected {} hierarchical ports, but found only {}.",
            layer_close_to_node_edge.len(),
            sorted.len()
        );
    }
    sorted
}
