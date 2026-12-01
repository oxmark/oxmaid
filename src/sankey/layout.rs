//! Sankey layout adapted from d3-sankey 0.12.3.
//! Copyright 2015, Mike Bostock. See LICENSE.d3-sankey.

use std::cmp::Ordering;
use std::collections::VecDeque;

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

/// `sankeyLeft`, `sankeyRight`, `sankeyCenter` and `sankeyJustify`.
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

/// A laid out node, with d3-sankey's fields.
#[derive(Clone, Debug, Default)]
pub(super) struct Node {
    pub layer: usize,
    pub x0: f64,
    pub x1: f64,
    pub y0: f64,
    pub y1: f64,
    pub value: f64,
    source_links: Vec<usize>,
    target_links: Vec<usize>,
}

/// A laid out link: its width and the vertical centers of its ends.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct LinkPosition {
    pub source: usize,
    pub target: usize,
    pub value: f64,
    pub width: f64,
    pub y0: f64,
    pub y1: f64,
}

#[derive(Default)]
pub(super) struct Layout {
    pub nodes: Vec<Node>,
    pub links: Vec<LinkPosition>,
}

/// d3-sankey's `sankey(graph)` with Mermaid's settings: the extent
/// `[[0, 0], [width, height]]`, six iterations and the default node and link
/// sorts. The arithmetic follows d3-sankey step by step, so that positions
/// match it to the last bit.
pub(super) fn compute(graph: Graph<'_>, params: Parameters) -> Layout {
    let (x0, y0, x1, y1) = (0.0, 0.0, params.width, params.height);
    let dx = params.node_width;
    let dy = params.padding;
    let mut nodes: Vec<Node> = graph
        .connections
        .iter()
        .map(|c| Node {
            value: c.value,
            y0: f64::NAN,
            y1: f64::NAN,
            source_links: c.outgoing.clone(),
            target_links: c.incoming.clone(),
            ..Node::default()
        })
        .collect();
    let links: Vec<LinkPosition> = graph
        .edges
        .iter()
        .map(|e| LinkPosition {
            source: e.source,
            target: e.target,
            value: e.value,
            width: f64::NAN,
            y0: f64::NAN,
            y1: f64::NAN,
        })
        .collect();

    // computeNodeLayers
    let x = graph.connections.iter().map(|c| c.depth).max().unwrap_or(0) + 1;
    let kx = (x1 - x0 - dx) / (x as f64 - 1.0);
    let mut columns: Vec<Vec<usize>> = vec![Vec::new(); x];
    for (i, c) in graph.connections.iter().enumerate() {
        let align = match params.alignment {
            Alignment::Left => c.depth as f64,
            Alignment::Right => x as f64 - 1.0 - c.height as f64,
            Alignment::Justify => {
                if c.outgoing.is_empty() {
                    x as f64 - 1.0
                } else {
                    c.depth as f64
                }
            }
            Alignment::Center => {
                if !c.incoming.is_empty() {
                    c.depth as f64
                } else if !c.outgoing.is_empty() {
                    c.outgoing
                        .iter()
                        .map(|&l| graph.connections[graph.edges[l].target].depth as f64)
                        .fold(f64::INFINITY, f64::min)
                        - 1.0
                } else {
                    0.0
                }
            }
        };
        let layer = align.floor().min(x as f64 - 1.0).max(0.0) as usize;
        let node = &mut nodes[i];
        node.layer = layer;
        node.x0 = x0 + layer as f64 * kx;
        node.x1 = node.x0 + dx;
        columns[layer].push(i);
    }
    // Empty columns cannot occur for an acyclic graph whose nodes all have links.
    columns.retain(|c| !c.is_empty());

    let longest = columns.iter().map(Vec::len).max().unwrap_or(1);
    let py = js_min(dy, (y1 - y0) / (longest as f64 - 1.0));
    let mut engine = Engine {
        nodes,
        links,
        py,
        y0,
        y1,
    };
    engine.initialize(&columns);
    const ITERATIONS: i32 = 6;
    for i in 0..ITERATIONS {
        let alpha = 0.99_f64.powf(f64::from(i));
        let beta = (1.0 - alpha).max(f64::from(i + 1) / f64::from(ITERATIONS));
        engine.relax_right_to_left(&mut columns, alpha, beta);
        engine.relax_left_to_right(&mut columns, alpha, beta);
    }
    engine.compute_link_breadths();
    Layout {
        nodes: engine.nodes,
        links: engine.links,
    }
}

/// `Math.min` of two numbers.
fn js_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.min(b)
    }
}

/// A JavaScript comparator result, turned into an ordering the way
/// `Array.prototype.sort` reads it (NaN counts as equal).
fn order(v: f64) -> Ordering {
    if v < 0.0 {
        Ordering::Less
    } else if v > 0.0 {
        Ordering::Greater
    } else {
        Ordering::Equal
    }
}

/// A stable merge sort that, unlike `slice::sort_by`, accepts comparators
/// that are not total orders (NaN positions) without panicking.
fn stable_sort(v: &mut Vec<usize>, cmp: &mut dyn FnMut(usize, usize) -> Ordering) {
    if v.len() < 2 {
        return;
    }
    let mut right = v.split_off(v.len() / 2);
    stable_sort(v, cmp);
    stable_sort(&mut right, cmp);
    let left = std::mem::take(v);
    let (mut i, mut j) = (0, 0);
    v.reserve(left.len() + right.len());
    while i < left.len() && j < right.len() {
        if cmp(right[j], left[i]) == Ordering::Less {
            v.push(right[j]);
            j += 1;
        } else {
            v.push(left[i]);
            i += 1;
        }
    }
    v.extend_from_slice(&left[i..]);
    v.extend_from_slice(&right[j..]);
}

struct Engine {
    nodes: Vec<Node>,
    links: Vec<LinkPosition>,
    py: f64,
    y0: f64,
    y1: f64,
}

impl Engine {
    /// `ascendingTargetBreadth` on `node.sourceLinks`.
    fn sort_source_links(&mut self, node: usize) {
        let mut list = std::mem::take(&mut self.nodes[node].source_links);
        let (nodes, links) = (&self.nodes, &self.links);
        stable_sort(&mut list, &mut |a, b| {
            let d = nodes[links[a].target].y0 - nodes[links[b].target].y0;
            if d != 0.0 && !d.is_nan() {
                order(d)
            } else {
                a.cmp(&b)
            }
        });
        self.nodes[node].source_links = list;
    }

    /// `ascendingSourceBreadth` on `node.targetLinks`.
    fn sort_target_links(&mut self, node: usize) {
        let mut list = std::mem::take(&mut self.nodes[node].target_links);
        let (nodes, links) = (&self.nodes, &self.links);
        stable_sort(&mut list, &mut |a, b| {
            let d = nodes[links[a].source].y0 - nodes[links[b].source].y0;
            if d != 0.0 && !d.is_nan() {
                order(d)
            } else {
                a.cmp(&b)
            }
        });
        self.nodes[node].target_links = list;
    }

    /// `ascendingBreadth` on a column.
    fn sort_column(&self, column: &mut Vec<usize>) {
        let nodes = &self.nodes;
        stable_sort(column, &mut |a, b| order(nodes[a].y0 - nodes[b].y0));
    }

    fn initialize(&mut self, columns: &[Vec<usize>]) {
        let (y0, y1, py) = (self.y0, self.y1, self.py);
        // d3's `min` skips NaN; `sum` skips NaN and zero.
        let mut ky = f64::NAN;
        for c in columns {
            let total = c
                .iter()
                .map(|&i| self.nodes[i].value)
                .filter(|v| *v != 0.0 && !v.is_nan())
                .fold(0.0, |s, v| s + v);
            let k = (y1 - y0 - (c.len() as f64 - 1.0) * py) / total;
            if !k.is_nan() && (ky.is_nan() || ky > k) {
                ky = k;
            }
        }
        for column in columns {
            let mut y = y0;
            for &i in column {
                let node = &mut self.nodes[i];
                node.y0 = y;
                node.y1 = y + node.value * ky;
                y = node.y1 + py;
                for &l in &self.nodes[i].source_links {
                    self.links[l].width = self.links[l].value * ky;
                }
            }
            let y = (y1 - y + py) / (column.len() as f64 + 1.0);
            for (k, &i) in column.iter().enumerate() {
                let node = &mut self.nodes[i];
                node.y0 += y * (k as f64 + 1.0);
                node.y1 += y * (k as f64 + 1.0);
            }
            for &i in column {
                self.sort_source_links(i);
                self.sort_target_links(i);
            }
        }
    }

    fn reorder_node_links(&mut self, node: usize) {
        for k in 0..self.nodes[node].target_links.len() {
            let source = self.links[self.nodes[node].target_links[k]].source;
            self.sort_source_links(source);
        }
        for k in 0..self.nodes[node].source_links.len() {
            let target = self.links[self.nodes[node].source_links[k]].target;
            self.sort_target_links(target);
        }
    }

    fn target_top(&self, source: usize, target: usize) -> f64 {
        let s = &self.nodes[source];
        let mut y = s.y0 - (s.source_links.len() as f64 - 1.0) * self.py / 2.0;
        for &l in &s.source_links {
            if self.links[l].target == target {
                break;
            }
            y += self.links[l].width + self.py;
        }
        for &l in &self.nodes[target].target_links {
            if self.links[l].source == source {
                break;
            }
            y -= self.links[l].width;
        }
        y
    }

    fn source_top(&self, source: usize, target: usize) -> f64 {
        let t = &self.nodes[target];
        let mut y = t.y0 - (t.target_links.len() as f64 - 1.0) * self.py / 2.0;
        for &l in &t.target_links {
            if self.links[l].source == source {
                break;
            }
            y += self.links[l].width + self.py;
        }
        for &l in &self.nodes[source].source_links {
            if self.links[l].target == target {
                break;
            }
            y -= self.links[l].width;
        }
        y
    }

    fn relax_left_to_right(&mut self, columns: &mut [Vec<usize>], alpha: f64, beta: f64) {
        for column in columns.iter_mut().skip(1) {
            for &target in column.iter() {
                let (mut y, mut w) = (0.0, 0.0);
                for &l in &self.nodes[target].target_links {
                    let link = self.links[l];
                    let v = link.value
                        * (self.nodes[target].layer as f64 - self.nodes[link.source].layer as f64);
                    y += self.target_top(link.source, target) * v;
                    w += v;
                }
                if w.partial_cmp(&0.0) != Some(Ordering::Greater) {
                    continue;
                }
                let dy = (y / w - self.nodes[target].y0) * alpha;
                self.nodes[target].y0 += dy;
                self.nodes[target].y1 += dy;
                self.reorder_node_links(target);
            }
            self.sort_column(column);
            self.resolve_collisions(column, beta);
        }
    }

    fn relax_right_to_left(&mut self, columns: &mut [Vec<usize>], alpha: f64, beta: f64) {
        let n = columns.len();
        for column in columns[..n.saturating_sub(1)].iter_mut().rev() {
            for &source in column.iter() {
                let (mut y, mut w) = (0.0, 0.0);
                for &l in &self.nodes[source].source_links {
                    let link = self.links[l];
                    let v = link.value
                        * (self.nodes[link.target].layer as f64 - self.nodes[source].layer as f64);
                    y += self.source_top(source, link.target) * v;
                    w += v;
                }
                if w.partial_cmp(&0.0) != Some(Ordering::Greater) {
                    continue;
                }
                let dy = (y / w - self.nodes[source].y0) * alpha;
                self.nodes[source].y0 += dy;
                self.nodes[source].y1 += dy;
                self.reorder_node_links(source);
            }
            self.sort_column(column);
            self.resolve_collisions(column, beta);
        }
    }

    fn resolve_collisions(&mut self, nodes: &[usize], alpha: f64) {
        let i = nodes.len() >> 1;
        let subject = &self.nodes[nodes[i]];
        let (top, bottom) = (subject.y0 - self.py, subject.y1 + self.py);
        self.bottom_to_top(nodes, top, i as isize - 1, alpha);
        self.top_to_bottom(nodes, bottom, i + 1, alpha);
        self.bottom_to_top(nodes, self.y1, nodes.len() as isize - 1, alpha);
        self.top_to_bottom(nodes, self.y0, 0, alpha);
    }

    fn top_to_bottom(&mut self, nodes: &[usize], mut y: f64, start: usize, alpha: f64) {
        for &i in nodes.iter().skip(start) {
            let node = &mut self.nodes[i];
            let dy = (y - node.y0) * alpha;
            if dy > 1e-6 {
                node.y0 += dy;
                node.y1 += dy;
            }
            y = node.y1 + self.py;
        }
    }

    fn bottom_to_top(&mut self, nodes: &[usize], mut y: f64, start: isize, alpha: f64) {
        let mut i = start;
        while i >= 0 {
            let node = &mut self.nodes[nodes[i as usize]];
            let dy = (node.y1 - y) * alpha;
            if dy > 1e-6 {
                node.y0 -= dy;
                node.y1 -= dy;
            }
            y = node.y0 - self.py;
            i -= 1;
        }
    }

    fn compute_link_breadths(&mut self) {
        for node in &self.nodes {
            let mut y0 = node.y0;
            let mut y1 = y0;
            for &l in &node.source_links {
                let link = &mut self.links[l];
                link.y0 = y0 + link.width / 2.0;
                y0 += link.width;
            }
            for &l in &node.target_links {
                let link = &mut self.links[l];
                link.y1 = y1 + link.width / 2.0;
                y1 += link.width;
            }
        }
    }
}
