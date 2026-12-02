//! `BetweenLayerEdgeTwoNodeCrossingsCounter`: counts the crossings between
//! the edges of two nodes of the free layer and the neighbouring layers, in
//! both orders of the two nodes.

use std::collections::HashMap;

use crate::elk::layered::graph::{Arena, EdgeId, NodeId, PortId};
use crate::elk::layered::options::PortSide;
use crate::elk::layered::p3order::counting::cross_min_util::in_north_south_east_west_order;

/// `Adjacency`.
#[derive(Clone, Debug)]
struct Adjacency {
    position: i32,
    cardinality: i32,
    current_cardinality: i32,
}

/// `AdjacencyList`.
#[derive(Clone, Debug)]
struct AdjacencyList {
    adjacency_list: Vec<Adjacency>,
    size: i32,
    current_size: i32,
    current_index: usize,
}

impl AdjacencyList {
    fn new(a: &Arena, port_positions: &HashMap<PortId, i32>, node: NodeId, side: PortSide) -> Self {
        let mut al = AdjacencyList {
            adjacency_list: Vec::new(),
            size: 0,
            current_size: 0,
            current_index: 0,
        };
        // iterateTroughEdgesCollectingAdjacencies
        for port in in_north_south_east_west_order(a, node, side) {
            let edges: &[EdgeId] = if side == PortSide::West {
                &a[port].incoming
            } else {
                &a[port].outgoing
            };
            for &edge in edges {
                if !a.is_self_loop(edge)
                    && a[a.source_node(edge)].layer != a[a.target_node(edge)].layer
                {
                    // addAdjacencyOf
                    let adjacent_port = if side == PortSide::West {
                        a.source(edge)
                    } else {
                        a.target(edge)
                    };
                    let pos = *port_positions
                        .get(&adjacent_port)
                        .expect("adjacent port position");
                    match al.adjacency_list.last_mut() {
                        Some(last) if last.position == pos => {
                            last.cardinality += 1;
                            last.current_cardinality += 1;
                        }
                        _ => al.adjacency_list.push(Adjacency {
                            position: pos,
                            cardinality: 1,
                            current_cardinality: 1,
                        }),
                    }
                    al.size += 1;
                    al.current_size += 1;
                }
            }
        }
        al.adjacency_list.sort_by_key(|x| x.position);
        al
    }

    fn reset(&mut self) {
        self.current_index = 0;
        self.current_size = self.size;
        if !self.is_empty() {
            let c = &mut self.adjacency_list[self.current_index];
            c.current_cardinality = c.cardinality;
        }
    }

    fn count_adjacencies_below_node_of_first_port(&self) -> i32 {
        self.current_size - self.adjacency_list[self.current_index].current_cardinality
    }

    fn remove_first(&mut self) {
        if self.is_empty() {
            return;
        }
        let current = &mut self.adjacency_list[self.current_index];
        if current.current_cardinality == 1 {
            self.current_index += 1;
            if self.current_index < self.adjacency_list.len() {
                let c = &mut self.adjacency_list[self.current_index];
                c.current_cardinality = c.cardinality;
            }
        } else {
            current.current_cardinality -= 1;
        }
        self.current_size -= 1;
    }

    fn is_empty(&self) -> bool {
        self.current_size == 0
    }

    fn first(&self) -> i32 {
        self.adjacency_list[self.current_index].position
    }

    fn current_size(&self) -> i32 {
        self.current_size
    }
}

/// `BetweenLayerEdgeTwoNodeCrossingsCounter`.
#[derive(Clone, Debug)]
pub(crate) struct BetweenLayerEdgeTwoNodeCrossingsCounter {
    upper_lower_crossings: i32,
    lower_upper_crossings: i32,
    /// The free layer at construction (the set of its nodes is what matters).
    free_layer: Vec<NodeId>,
    port_positions: HashMap<PortId, i32>,
    eastern_adjacencies: HashMap<NodeId, AdjacencyList>,
    western_adjacencies: HashMap<NodeId, AdjacencyList>,
}

impl BetweenLayerEdgeTwoNodeCrossingsCounter {
    /// `new BetweenLayerEdgeTwoNodeCrossingsCounter(currentNodeOrder, freeLayerIndex)`.
    pub fn new(a: &Arena, order: &[Vec<NodeId>], free_layer_index: usize) -> Self {
        let mut c = BetweenLayerEdgeTwoNodeCrossingsCounter {
            upper_lower_crossings: 0,
            lower_upper_crossings: 0,
            free_layer: order[free_layer_index].clone(),
            port_positions: HashMap::new(),
            eastern_adjacencies: HashMap::new(),
            western_adjacencies: HashMap::new(),
        };
        if free_layer_index > 0 {
            c.set_port_positions_for_layer(a, &order[free_layer_index - 1], PortSide::East);
        }
        if free_layer_index + 1 < order.len() {
            c.set_port_positions_for_layer(a, &order[free_layer_index + 1], PortSide::West);
        }
        c
    }

    fn set_port_positions_for_layer(&mut self, a: &Arena, layer: &[NodeId], side: PortSide) {
        let mut port_id = 0;
        for &node in layer {
            for port in in_north_south_east_west_order(a, node, side) {
                self.port_positions.insert(port, port_id);
                port_id += 1;
            }
        }
    }

    /// `countEasternEdgeCrossings`.
    pub fn count_eastern_edge_crossings(&mut self, a: &Arena, upper: NodeId, lower: NodeId) {
        self.reset_crossing_count();
        if upper == lower {
            return;
        }
        self.add_crossings(a, upper, lower, PortSide::East);
    }

    /// `countWesternEdgeCrossings`.
    pub fn count_western_edge_crossings(&mut self, a: &Arena, upper: NodeId, lower: NodeId) {
        self.reset_crossing_count();
        if upper == lower {
            return;
        }
        self.add_crossings(a, upper, lower, PortSide::West);
    }

    /// `countBothSideCrossings`.
    pub fn count_both_side_crossings(&mut self, a: &Arena, upper: NodeId, lower: NodeId) {
        self.reset_crossing_count();
        if upper == lower {
            return;
        }
        self.add_crossings(a, upper, lower, PortSide::West);
        self.add_crossings(a, upper, lower, PortSide::East);
    }

    fn reset_crossing_count(&mut self) {
        self.upper_lower_crossings = 0;
        self.lower_upper_crossings = 0;
    }

    /// `addEasternCrossings` / `addWesternCrossings`.
    fn add_crossings(&mut self, a: &Arena, upper: NodeId, lower: NodeId, side: PortSide) {
        let adjacencies = if side == PortSide::East {
            &mut self.eastern_adjacencies
        } else {
            &mut self.western_adjacencies
        };
        if adjacencies.is_empty() {
            for &n in &self.free_layer {
                let al = AdjacencyList::new(a, &self.port_positions, n, side);
                adjacencies.insert(n, al);
            }
        }
        // getAdjacencyFor resets the lists; take them out to merge them.
        let mut upper_adj = adjacencies.remove(&upper).expect("adjacency list");
        upper_adj.reset();
        let mut lower_adj = adjacencies.remove(&lower).expect("adjacency list");
        lower_adj.reset();
        if upper_adj.current_size() != 0 && lower_adj.current_size() != 0 {
            // countCrossingsByMergingAdjacencyLists
            while !upper_adj.is_empty() && !lower_adj.is_empty() {
                if upper_adj.first() > lower_adj.first() {
                    self.upper_lower_crossings += upper_adj.current_size();
                    lower_adj.remove_first();
                } else if lower_adj.first() > upper_adj.first() {
                    self.lower_upper_crossings += lower_adj.current_size();
                    upper_adj.remove_first();
                } else {
                    self.upper_lower_crossings +=
                        upper_adj.count_adjacencies_below_node_of_first_port();
                    self.lower_upper_crossings +=
                        lower_adj.count_adjacencies_below_node_of_first_port();
                    upper_adj.remove_first();
                    lower_adj.remove_first();
                }
            }
        }
        let adjacencies = if side == PortSide::East {
            &mut self.eastern_adjacencies
        } else {
            &mut self.western_adjacencies
        };
        adjacencies.insert(upper, upper_adj);
        adjacencies.insert(lower, lower_adj);
    }

    pub fn upper_lower_crossings(&self) -> i32 {
        self.upper_lower_crossings
    }

    pub fn lower_upper_crossings(&self) -> i32 {
        self.lower_upper_crossings
    }
}
