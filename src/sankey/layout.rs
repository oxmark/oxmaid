//! Sankey layout adapted from d3-sankey 0.12.3.
//! Copyright 2015, Mike Bostock. See LICENSE.d3-sankey.

use std::cmp::Ordering;
use std::collections::{HashMap, VecDeque};

use super::Link;

#[derive(Debug)]
pub(super) enum InvalidGraph {
    Endpoint,
    Cycle(usize),
    Weight(usize),
}

#[derive(Default)]
struct Connections {
    outgoing: Vec<usize>,
    incoming: Vec<usize>,
    value: f64,
    depth: usize,
    height: usize,
}

pub(super) struct Graph<'a> {
    connections: Vec<Connections>,
    edges: &'a [Link],
}

impl<'a> Graph<'a> {
    pub fn new(node_count: usize, edges: &'a [Link]) -> Result<Self, InvalidGraph> {
        let mut connections: Vec<Connections> =
            (0..node_count).map(|_| Connections::default()).collect();
        let mut incoming_total = vec![0.0; node_count];
        let mut outgoing_total = vec![0.0; node_count];
        for (i, edge) in edges.iter().enumerate() {
            if edge.source >= node_count || edge.target >= node_count {
                return Err(InvalidGraph::Endpoint);
            }
            if !edge.value.is_finite() || edge.value < 0.0 {
                return Err(InvalidGraph::Weight(i));
            }
            outgoing_total[edge.source] += edge.value;
            incoming_total[edge.target] += edge.value;
            if !outgoing_total[edge.source].is_finite() || !incoming_total[edge.target].is_finite()
            {
                return Err(InvalidGraph::Weight(i));
            }
            connections[edge.source].outgoing.push(i);
            connections[edge.target].incoming.push(i);
        }
        for (i, node) in connections.iter_mut().enumerate() {
            node.value = incoming_total[i].max(outgoing_total[i]);
        }
        let mut incoming: Vec<usize> = connections.iter().map(|node| node.incoming.len()).collect();
        let mut available: VecDeque<usize> = incoming
            .iter()
            .enumerate()
            .filter(|(_, count)| **count == 0)
            .map(|(i, _)| i)
            .collect();
        let mut order = Vec::with_capacity(node_count);
        while let Some(i) = available.pop_front() {
            order.push(i);
            let depth = connections[i].depth + 1;
            // Splitting the neighboring node mutation from adjacency borrowing preserves input order.
            for position in 0..connections[i].outgoing.len() {
                let target = edges[connections[i].outgoing[position]].target;
                connections[target].depth = connections[target].depth.max(depth);
                incoming[target] -= 1;
                if incoming[target] == 0 {
                    available.push_back(target);
                }
            }
        }
        if order.len() != node_count {
            let link = edges
                .iter()
                .position(|edge| incoming[edge.source] > 0 && incoming[edge.target] > 0)
                .expect("unprocessed nodes contain a cycle");
            return Err(InvalidGraph::Cycle(link));
        }
        for i in order.into_iter().rev() {
            connections[i].height = connections[i]
                .outgoing
                .iter()
                .map(|&edge| connections[edges[edge].target].height + 1)
                .max()
                .unwrap_or(0);
        }
        Ok(Self { connections, edges })
    }
}

#[derive(Clone, Copy)]
pub(super) enum Alignment {
    Left,
    Right,
    Center,
    Justify,
}

pub(super) struct Parameters {
    pub width: f64,
    pub height: f64,
    pub node_width: f64,
    pub padding: f64,
    pub alignment: Alignment,
}

#[derive(Clone, Copy, Default)]
pub(super) struct NodePosition {
    pub layer: usize,
    pub x: f64,
    pub y: f64,
    pub height: f64,
    pub value: f64,
}

#[derive(Clone, Copy, Default)]
pub(super) struct LinkPosition {
    pub from_y: f64,
    pub to_y: f64,
    pub width: f64,
}

#[derive(Default)]
pub(super) struct Layout {
    pub nodes: Vec<NodePosition>,
    pub links: Vec<LinkPosition>,
}

pub(super) fn compute(graph: Graph<'_>, params: Parameters) -> Layout {
    let layers = graph
        .connections
        .iter()
        .map(|node| node.depth)
        .max()
        .map_or(0, |depth| depth + 1);
    let mut columns = vec![Vec::new(); layers];
    let stride = if layers > 1 {
        (params.width - params.node_width) / (layers - 1) as f64
    } else {
        0.0
    };
    let nodes = graph
        .connections
        .iter()
        .enumerate()
        .map(|(index, node)| {
            let layer = match params.alignment {
                Alignment::Left => node.depth,
                Alignment::Right => layers - 1 - node.height,
                Alignment::Center if node.incoming.is_empty() => node
                    .outgoing
                    .iter()
                    .map(|&edge| {
                        graph.connections[graph.edges[edge].target]
                            .depth
                            .saturating_sub(1)
                    })
                    .min()
                    .unwrap_or(0),
                Alignment::Justify if node.outgoing.is_empty() => layers - 1,
                Alignment::Center | Alignment::Justify => node.depth,
            };
            columns[layer].push(index);
            NodePosition {
                layer,
                x: layer as f64 * stride,
                y: f64::NAN,
                value: node.value,
                ..NodePosition::default()
            }
        })
        .collect::<Vec<_>>();
    let largest_column = columns.iter().map(Vec::len).max().unwrap_or(0);
    let padding = if largest_column > 1 {
        params
            .padding
            .min(params.height / (largest_column - 1) as f64)
    } else {
        params.padding
    };
    let max_weight = nodes.iter().map(|node| node.value).fold(0.0, f64::max);
    let normalization = if max_weight > 0.0 && !(1e-100..=1e100).contains(&max_weight) {
        max_weight
    } else {
        1.0
    };
    let scale = columns
        .iter()
        .filter_map(|column| {
            let weight = column
                .iter()
                .map(|&node| nodes[node].value / normalization)
                .sum::<f64>();
            (weight > 0.0)
                .then(|| (params.height - column.len().saturating_sub(1) as f64 * padding) / weight)
        })
        .reduce(f64::min)
        .unwrap_or(0.0)
        .max(0.0);
    let links = graph
        .edges
        .iter()
        .map(|edge| LinkPosition {
            width: edge.value / normalization * scale,
            ..LinkPosition::default()
        })
        .collect();
    let mut group_by_pair = HashMap::new();
    let mut groups: Vec<LinkGroup> = Vec::new();
    let link_groups = graph
        .edges
        .iter()
        .enumerate()
        .map(|(i, edge)| {
            let group = *group_by_pair
                .entry((edge.source, edge.target))
                .or_insert_with(|| {
                    groups.push(LinkGroup {
                        first_edge: i,
                        ..LinkGroup::default()
                    });
                    groups.len() - 1
                });
            groups[group].len += 1;
            group
        })
        .collect();
    let dirty = vec![[true; 2]; nodes.len()];
    let mut engine = Engine {
        graph,
        columns,
        layout: Layout { nodes, links },
        normalization,
        height: params.height,
        padding,
        link_groups,
        groups,
        dirty,
    };
    engine.initialize(scale);
    for iteration in 0..6 {
        let alpha = 0.99_f64.powi(iteration);
        let beta = (1.0 - alpha).max(f64::from(iteration + 1) / 6.0);
        for layer in (0..layers.saturating_sub(1)).rev() {
            engine.relax(layer, true, alpha, beta);
        }
        for layer in 1..layers {
            engine.relax(layer, false, alpha, beta);
        }
    }
    engine.place_links();
    engine.layout
}

#[derive(Clone, Copy, Default)]
struct LinkOrder {
    first: usize,
    last: usize,
    has_width_before: bool,
    padded_top: f64,
}

#[derive(Default)]
struct LinkGroup {
    first_edge: usize,
    len: usize,
    order: [LinkOrder; 2],
    ideal_top: f64,
}

struct Engine<'a> {
    graph: Graph<'a>,
    columns: Vec<Vec<usize>>,
    layout: Layout,
    normalization: f64,
    height: f64,
    padding: f64,
    link_groups: Vec<usize>,
    groups: Vec<LinkGroup>,
    dirty: Vec<[bool; 2]>,
}

impl Engine<'_> {
    fn initialize(&mut self, scale: f64) {
        for layer in 0..self.columns.len() {
            let column = &self.columns[layer];
            let mut y = 0.0;
            for &i in column {
                let node = &mut self.layout.nodes[i];
                node.y = y;
                node.height = node.value / self.normalization * scale;
                y += node.height + self.padding;
            }
            let gap = (self.height - y + self.padding) / (column.len() + 1) as f64;
            for (index, &i) in column.iter().enumerate() {
                self.layout.nodes[i].y += gap * (index + 1) as f64;
            }
            for position in 0..self.columns[layer].len() {
                let i = self.columns[layer][position];
                self.sort_links(i, true);
                self.sort_links(i, false);
            }
        }
        // Initialization sorts against positions in layers that may not be initialized yet.
        self.dirty.fill([true; 2]);
    }

    fn adjacent(&self, index: usize, outgoing: bool) -> &[usize] {
        if outgoing {
            &self.graph.connections[index].outgoing
        } else {
            &self.graph.connections[index].incoming
        }
    }

    fn other(&self, edge: usize, outgoing: bool) -> usize {
        let edge = self.graph.edges[edge];
        if outgoing {
            edge.target
        } else {
            edge.source
        }
    }

    fn sort_links(&mut self, index: usize, outgoing: bool) {
        let node = &mut self.graph.connections[index];
        let connected = if outgoing {
            &mut node.outgoing
        } else {
            &mut node.incoming
        };
        let edges = self.graph.edges;
        let positions = &self.layout.nodes;
        let other = |edge: usize| {
            if outgoing {
                edges[edge].target
            } else {
                edges[edge].source
            }
        };
        connected.sort_unstable_by(|&a, &b| {
            cmp(positions[other(a)].y, positions[other(b)].y).then_with(|| a.cmp(&b))
        });
        self.dirty[index][usize::from(outgoing)] = false;
        self.refresh_offsets(index, outgoing);
    }

    fn refresh_offsets(&mut self, index: usize, outgoing: bool) {
        let side = usize::from(outgoing);
        let node = &self.graph.connections[index];
        let links = if outgoing {
            &node.outgoing
        } else {
            &node.incoming
        };
        let mut padded_top =
            self.layout.nodes[index].y - links.len().saturating_sub(1) as f64 * self.padding / 2.0;
        let mut has_width_before = false;
        for &edge in links {
            self.groups[self.link_groups[edge]].order[side].first = usize::MAX;
        }
        for (position, &edge) in links.iter().enumerate() {
            let order = &mut self.groups[self.link_groups[edge]].order[side];
            if order.first == usize::MAX {
                order.first = position;
                order.has_width_before = has_width_before;
                order.padded_top = padded_top;
            }
            order.last = position;
            let width = self.layout.links[edge].width;
            padded_top += width + self.padding;
            has_width_before |= width != 0.0;
        }
    }

    fn reorder_neighbors(&mut self, index: usize, previous_y: f64) {
        for outgoing in [false, true] {
            for j in 0..self.adjacent(index, outgoing).len() {
                let edge = self.adjacent(index, outgoing)[j];
                let group = &self.groups[self.link_groups[edge]];
                if edge != group.first_edge {
                    continue;
                }
                let neighbor = self.other(edge, outgoing);
                let side = usize::from(!outgoing);
                let original_order = group.order[side];
                let links = self.adjacent(neighbor, !outgoing);
                let y = self.layout.nodes[index].y;
                let stays_sorted = || {
                    if previous_y == y {
                        return true;
                    }
                    let LinkOrder { first, last, .. } = original_order;
                    // Tied positions can interleave parallel links with other groups.
                    if last - first + 1 != group.len {
                        return false;
                    }
                    let order = |a, b| {
                        cmp(
                            self.layout.nodes[self.other(a, !outgoing)].y,
                            self.layout.nodes[self.other(b, !outgoing)].y,
                        )
                        .then_with(|| a.cmp(&b))
                    };
                    (first == 0 || order(links[first - 1], links[first]).is_le())
                        && (last + 1 == links.len() || order(links[last], links[last + 1]).is_le())
                };
                if links.len() > 1 && (self.dirty[neighbor][side] || !stays_sorted()) {
                    self.sort_links(neighbor, !outgoing);
                }
            }
        }
    }

    fn push_node(&mut self, index: usize, shift: f64) {
        self.layout.nodes[index].y += shift;
        for outgoing in [false, true] {
            self.refresh_offsets(index, outgoing);
            for j in 0..self.adjacent(index, outgoing).len() {
                let edge = self.adjacent(index, outgoing)[j];
                let neighbor = self.other(edge, outgoing);
                // Collision resolution moves nodes without resorting their neighbors.
                self.dirty[neighbor][usize::from(!outgoing)] = true;
            }
        }
    }

    fn relax(&mut self, layer: usize, outgoing: bool, alpha: f64, beta: f64) {
        for position in 0..self.columns[layer].len() {
            let i = self.columns[layer][position];
            let mut offset = 0.0;
            let mut weights = 0.0;
            let side = usize::from(outgoing);
            for j in 0..self.adjacent(i, outgoing).len() {
                let edge = self.adjacent(i, outgoing)[j];
                let other = self.other(edge, outgoing);
                let span = self.layout.nodes[other].layer.abs_diff(layer);
                let weight = self.graph.edges[edge].value / self.normalization * span as f64;
                let group_index = self.link_groups[edge];
                let group = &self.groups[group_index];
                // Parallel links retain edge-index order, so the first link fills the cache.
                if edge == group.first_edge {
                    let source = group.order[side];
                    let mut top = group.order[1 - side].padded_top;
                    if source.has_width_before {
                        // Preserve subtraction order: rounding can change later layout ties.
                        for &prefix in &self.adjacent(i, outgoing)[..source.first] {
                            top -= self.layout.links[prefix].width;
                        }
                    }
                    self.groups[group_index].ideal_top = top;
                }
                offset += self.groups[group_index].ideal_top * weight;
                weights += weight;
            }
            if weights > 0.0 {
                let previous_y = self.layout.nodes[i].y;
                self.layout.nodes[i].y += (offset / weights - previous_y) * alpha;
                self.refresh_offsets(i, false);
                self.refresh_offsets(i, true);
                self.reorder_neighbors(i, previous_y);
            }
        }
        let column = &mut self.columns[layer];
        let nodes = &mut self.layout.nodes;
        column.sort_by(|&a, &b| cmp(nodes[a].y, nodes[b].y));
        if !column.is_empty() {
            let middle = column.len() / 2;
            let pivot = nodes[column[middle]];
            let count = column.len();
            self.push_up(layer, middle, pivot.y - self.padding, beta);
            self.push_down(
                layer,
                middle + 1,
                pivot.y + pivot.height + self.padding,
                beta,
            );
            self.push_up(layer, count, self.height, beta);
            self.push_down(layer, 0, 0.0, beta);
        }
    }

    fn push_up(&mut self, layer: usize, end: usize, mut bottom: f64, alpha: f64) {
        for position in (0..end).rev() {
            let i = self.columns[layer][position];
            let node = self.layout.nodes[i];
            let overlap = (node.y + node.height - bottom) * alpha;
            if overlap > 1e-6 {
                self.push_node(i, -overlap);
            }
            bottom = self.layout.nodes[i].y - self.padding;
        }
    }

    fn push_down(&mut self, layer: usize, start: usize, mut top: f64, alpha: f64) {
        for position in start..self.columns[layer].len() {
            let i = self.columns[layer][position];
            let node = self.layout.nodes[i];
            let overlap = (top - node.y) * alpha;
            if overlap > 1e-6 {
                self.push_node(i, overlap);
            }
            top = self.layout.nodes[i].y + node.height + self.padding;
        }
    }

    fn place_links(&mut self) {
        for (i, node) in self.graph.connections.iter().enumerate() {
            let node_y = self.layout.nodes[i].y;
            let mut y = node_y;
            for &edge in &node.outgoing {
                let link = &mut self.layout.links[edge];
                link.from_y = y + link.width / 2.0;
                y += link.width;
            }
            y = node_y;
            for &edge in &node.incoming {
                let link = &mut self.layout.links[edge];
                link.to_y = y + link.width / 2.0;
                y += link.width;
            }
        }
    }
}

fn cmp(a: f64, b: f64) -> Ordering {
    a.partial_cmp(&b).unwrap_or(Ordering::Equal)
}
