//! `AllCrossingsCounter`: counts all crossings of a layered graph's current
//! node order (between layers, in layers, and of north/south port edges).

use super::crossings_counter::CrossingsCounter;
use super::hyperedge_crossings_counter;
use crate::elk::layered::graph::{Arena, EdgeId, NodeId};
use crate::elk::layered::options::{NodeType, PortSide};

/// `AllCrossingsCounter`.
#[derive(Clone, Debug)]
pub(crate) struct AllCrossingsCounter {
    crossing_counter: CrossingsCounter,
    has_hyper_edges_east_of_index: Vec<bool>,
    in_layer_edge_counts: Vec<i32>,
    has_north_south_ports: Vec<bool>,
    n_ports: i32,
    /// The port position array shared by both counters.
    port_pos: Vec<i32>,
}

impl AllCrossingsCounter {
    /// `new AllCrossingsCounter(graph)`.
    pub fn new(num_layers: usize) -> Self {
        AllCrossingsCounter {
            crossing_counter: CrossingsCounter::new(),
            has_hyper_edges_east_of_index: vec![false; num_layers],
            in_layer_edge_counts: vec![0; num_layers],
            has_north_south_ports: vec![false; num_layers],
            n_ports: 0,
            port_pos: Vec::new(),
        }
    }

    /// `countAllCrossings`.
    pub fn count_all_crossings(&mut self, a: &Arena, order: &[Vec<NodeId>]) -> i32 {
        if order.is_empty() {
            return 0;
        }
        let pp = &mut self.port_pos;
        let mut crossings = self.crossing_counter.count_in_layer_crossings_on_side(
            a,
            pp,
            &order[0],
            PortSide::West,
        );
        crossings += self.crossing_counter.count_in_layer_crossings_on_side(
            a,
            pp,
            &order[order.len() - 1],
            PortSide::East,
        );
        for layer_index in 0..order.len() {
            crossings += self.count_crossings_at(a, layer_index, order);
        }
        crossings
    }

    fn count_crossings_at(&mut self, a: &Arena, layer_index: usize, order: &[Vec<NodeId>]) -> i32 {
        let pp = &mut self.port_pos;
        let mut total = 0;
        let left = &order[layer_index];
        if layer_index < order.len() - 1 {
            let right = &order[layer_index + 1];
            if self.has_hyper_edges_east_of_index[layer_index] {
                total = hyperedge_crossings_counter::count_crossings(a, pp, left, right);
                total += self.crossing_counter.count_in_layer_crossings_on_side(
                    a,
                    pp,
                    left,
                    PortSide::East,
                );
                total += self.crossing_counter.count_in_layer_crossings_on_side(
                    a,
                    pp,
                    right,
                    PortSide::West,
                );
            } else {
                total = self
                    .crossing_counter
                    .count_crossings_between_layers(a, pp, left, right);
            }
        }
        if self.has_north_south_ports[layer_index] {
            total += self
                .crossing_counter
                .count_north_south_port_crossings_in_layer(a, pp, left);
        }
        total
    }

    // ----- IInitializable --------------------------------------------------

    pub fn init_at_node_level(&mut self, a: &Arena, l: usize, n: usize, order: &[Vec<NodeId>]) {
        self.has_north_south_ports[l] |= a[order[l][n]].ty == NodeType::NorthSouthPort;
    }

    pub fn init_at_port_level(
        &mut self,
        a: &mut Arena,
        l: usize,
        n: usize,
        p: usize,
        order: &[Vec<NodeId>],
    ) {
        let port = a[order[l][n]].ports[p];
        a[port].id = self.n_ports;
        self.n_ports += 1;
        if a[port].outgoing.len() + a[port].incoming.len() > 1 {
            if a[port].side == PortSide::East {
                self.has_hyper_edges_east_of_index[l] = true;
            } else if a[port].side == PortSide::West && l > 0 {
                self.has_hyper_edges_east_of_index[l - 1] = true;
            }
        }
    }

    pub fn init_at_edge_level(
        &mut self,
        a: &Arena,
        l: usize,
        n: usize,
        p: usize,
        edge: EdgeId,
        order: &[Vec<NodeId>],
    ) {
        let port = a[order[l][n]].ports[p];
        if a[edge].source == Some(port)
            && a[a.source_node(edge)].layer == a[a.target_node(edge)].layer
        {
            self.in_layer_edge_counts[l] += 1;
        }
    }

    pub fn init_after_traversal(&mut self) {
        self.port_pos = vec![0; self.n_ports as usize];
        self.crossing_counter = CrossingsCounter::new();
    }
}
