//! d3-sankey 0.12.3's layout as Mermaid 13 re-implements it: ports
//! `src/layout/d3-sankey.ts` of `@mermaid-js/diagram-sankey` (d3-sankey, Copyright 2015 Mike
//! Bostock, BSD 3-Clause License). Nodes and links are indices; every float operation and every
//! stable sort is in the TypeScript's order.

// JavaScript comparisons: a NaN compares false, so `!(a < b)` is not `a >= b`.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::jsmath;
use crate::v13::diagrams::chart_kit::{js_max, js_min, js_order, stable_sort_by};

/// `nodeAlignment`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Align {
    Left,
    Right,
    Center,
    Justify,
}

pub(super) struct D3Node {
    pub source_links: Vec<usize>,
    pub target_links: Vec<usize>,
    pub value: f64,
    pub depth: f64,
    pub height: f64,
    pub layer: usize,
    pub x0: f64,
    pub x1: f64,
    pub y0: f64,
    pub y1: f64,
}

pub(super) struct D3Link {
    pub source: usize,
    pub target: usize,
    pub value: f64,
    pub width: f64,
    pub y0: f64,
    pub y1: f64,
}

pub(super) struct Options {
    pub node_width: f64,
    pub node_padding: f64,
    pub align: Align,
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}

const ITERATIONS: usize = 6;
const DECAY: f64 = 0.99;
const COLLISION: f64 = 1e-6;

pub(super) struct Graph {
    pub nodes: Vec<D3Node>,
    pub links: Vec<D3Link>,
    pub scale: f64,
}

/// d3-array's `sum`: skips 0 and NaN.
fn sum(values: impl Iterator<Item = f64>) -> f64 {
    let mut s = 0.0;
    for v in values {
        if v != 0.0 && !v.is_nan() {
            s += v;
        }
    }
    s
}

/// d3-array's `min`: skips NaN.
fn d3_min(values: impl Iterator<Item = f64>) -> Option<f64> {
    let mut m: Option<f64> = None;
    for v in values {
        if !v.is_nan() && m.is_none_or(|m| m > v) {
            m = Some(v);
        }
    }
    m
}

/// The binary exponent of a positive finite `x`.
fn exponent(x: f64) -> f64 {
    let bits = x.to_bits();
    let e = ((bits >> 52) & 0x7ff) as i64;
    if e == 0 {
        // Subnormal: 2^-1022 times the mantissa's own exponent.
        let m = bits & ((1u64 << 52) - 1);
        return (-1022 - (52 - (63 - i64::from(m.leading_zeros())))) as f64;
    }
    (e - 1023) as f64
}

/// `flowScale`.
fn flow_scale(flows: impl Iterator<Item = f64>) -> f64 {
    let mut top = 0.0f64;
    for f in flows {
        if f > top {
            top = f;
        }
    }
    if !(top > 0.0) || !top.is_finite() {
        return 1.0;
    }
    // floor(log2(top)) from the exponent: any power of two scales every value exactly.
    let e = (exponent(top)).clamp(-1022.0, 1023.0);
    jsmath::pow(2.0, -e)
}

struct Engine {
    nodes: Vec<D3Node>,
    links: Vec<D3Link>,
    py: f64,
    y0: f64,
    y1: f64,
}

impl Engine {
    fn breadth(&self, a: usize, b: usize) -> f64 {
        self.nodes[a].y0 - self.nodes[b].y0
    }

    /// `ascendingTargetBreadth` on node `n`'s source links.
    fn sort_source_links(&mut self, n: usize) {
        let mut list = std::mem::take(&mut self.nodes[n].source_links);
        stable_sort_by(&mut list, &mut |&a, &b| {
            let d = self.breadth(self.links[a].target, self.links[b].target);
            if d != 0.0 && !d.is_nan() {
                js_order(d)
            } else {
                a.cmp(&b)
            }
        });
        self.nodes[n].source_links = list;
    }

    /// `ascendingSourceBreadth` on node `n`'s target links.
    fn sort_target_links(&mut self, n: usize) {
        let mut list = std::mem::take(&mut self.nodes[n].target_links);
        stable_sort_by(&mut list, &mut |&a, &b| {
            let d = self.breadth(self.links[a].source, self.links[b].source);
            if d != 0.0 && !d.is_nan() {
                js_order(d)
            } else {
                a.cmp(&b)
            }
        });
        self.nodes[n].target_links = list;
    }

    fn reorder_node_links(&mut self, n: usize) {
        for k in 0..self.nodes[n].target_links.len() {
            let l = self.nodes[n].target_links[k];
            let s = self.links[l].source;
            self.sort_source_links(s);
        }
        for k in 0..self.nodes[n].source_links.len() {
            let l = self.nodes[n].source_links[k];
            let t = self.links[l].target;
            self.sort_target_links(t);
        }
    }

    fn initialize_node_breadths(&mut self, columns: &[Vec<usize>]) {
        let (py, y0, y1) = (self.py, self.y0, self.y1);
        let least = d3_min(columns.iter().map(|c| {
            (y1 - y0 - (c.len() as f64 - 1.0) * py) / sum(c.iter().map(|&n| self.nodes[n].value))
        }));
        let ky = match least {
            Some(l) if l < f64::INFINITY => l,
            _ => 0.0,
        };
        for column in columns {
            let mut y = y0;
            for &n in column {
                let node = &mut self.nodes[n];
                node.y0 = y;
                node.y1 = y + node.value * ky;
                y = node.y1 + py;
                for k in 0..self.nodes[n].source_links.len() {
                    let l = self.nodes[n].source_links[k];
                    self.links[l].width = self.links[l].value * ky;
                }
            }
            let y = (y1 - y + py) / (column.len() as f64 + 1.0);
            for (i, &n) in column.iter().enumerate() {
                let node = &mut self.nodes[n];
                node.y0 += y * (i as f64 + 1.0);
                node.y1 += y * (i as f64 + 1.0);
            }
            for &n in column {
                self.sort_source_links(n);
                self.sort_target_links(n);
            }
        }
    }

    fn target_top(&self, source: usize, target: usize) -> f64 {
        let py = self.py;
        let s = &self.nodes[source];
        let mut y = s.y0 - ((s.source_links.len() as f64 - 1.0) * py) / 2.0;
        for &l in &s.source_links {
            let link = &self.links[l];
            if link.target == target {
                break;
            }
            y += link.width + py;
        }
        for &l in &self.nodes[target].target_links {
            let link = &self.links[l];
            if link.source == source {
                break;
            }
            y -= link.width;
        }
        y
    }

    fn source_top(&self, source: usize, target: usize) -> f64 {
        let py = self.py;
        let t = &self.nodes[target];
        let mut y = t.y0 - ((t.target_links.len() as f64 - 1.0) * py) / 2.0;
        for &l in &t.target_links {
            let link = &self.links[l];
            if link.source == source {
                break;
            }
            y += link.width + py;
        }
        for &l in &self.nodes[source].source_links {
            let link = &self.links[l];
            if link.target == target {
                break;
            }
            y -= link.width;
        }
        y
    }

    fn top_to_bottom(&mut self, column: &[usize], top: f64, from: usize, alpha: f64) {
        let mut y = top;
        for &n in column.iter().skip(from) {
            let node = &mut self.nodes[n];
            let d = (y - node.y0) * alpha;
            if d > COLLISION {
                node.y0 += d;
                node.y1 += d;
            }
            y = node.y1 + self.py;
        }
    }

    fn bottom_to_top(&mut self, column: &[usize], bottom: f64, from: isize, alpha: f64) {
        let mut y = bottom;
        let mut i = from;
        while i >= 0 {
            let node = &mut self.nodes[column[i as usize]];
            let d = (node.y1 - y) * alpha;
            if d > COLLISION {
                node.y0 -= d;
                node.y1 -= d;
            }
            y = node.y0 - self.py;
            i -= 1;
        }
    }

    fn resolve_collisions(&mut self, column: &mut [usize], alpha: f64) {
        stable_sort_by(column, &mut |&a, &b| js_order(self.breadth(a, b)));
        let i = column.len() >> 1;
        let subject = column[i];
        let (sy0, sy1) = (self.nodes[subject].y0, self.nodes[subject].y1);
        self.bottom_to_top(column, sy0 - self.py, i as isize - 1, alpha);
        self.top_to_bottom(column, sy1 + self.py, i + 1, alpha);
        let y1 = self.y1;
        self.bottom_to_top(column, y1, column.len() as isize - 1, alpha);
        let y0 = self.y0;
        self.top_to_bottom(column, y0, 0, alpha);
    }

    fn relax(&mut self, n: usize, y: f64, w: f64, alpha: f64) {
        if !(w > 0.0) {
            return;
        }
        let node = &mut self.nodes[n];
        let d = (y / w - node.y0) * alpha;
        node.y0 += d;
        node.y1 += d;
        self.reorder_node_links(n);
    }

    fn relax_left_to_right(&mut self, columns: &mut [Vec<usize>], alpha: f64, beta: f64) {
        for slot in columns.iter_mut().skip(1) {
            let mut column = std::mem::take(slot);
            for &target in &column {
                let (mut y, mut w) = (0.0, 0.0);
                for k in 0..self.nodes[target].target_links.len() {
                    let l = self.nodes[target].target_links[k];
                    let (source, flow) = (self.links[l].source, self.links[l].value);
                    let v =
                        flow * (self.nodes[target].layer as f64 - self.nodes[source].layer as f64);
                    y += self.target_top(source, target) * v;
                    w += v;
                }
                self.relax(target, y, w, alpha);
            }
            self.resolve_collisions(&mut column, beta);
            *slot = column;
        }
    }

    fn relax_right_to_left(&mut self, columns: &mut [Vec<usize>], alpha: f64, beta: f64) {
        for i in (0..columns.len().saturating_sub(1)).rev() {
            let mut column = std::mem::take(&mut columns[i]);
            for &source in &column {
                let (mut y, mut w) = (0.0, 0.0);
                for k in 0..self.nodes[source].source_links.len() {
                    let l = self.nodes[source].source_links[k];
                    let (target, flow) = (self.links[l].target, self.links[l].value);
                    let v =
                        flow * (self.nodes[target].layer as f64 - self.nodes[source].layer as f64);
                    y += self.source_top(source, target) * v;
                    w += v;
                }
                self.relax(source, y, w, alpha);
            }
            self.resolve_collisions(&mut column, beta);
            columns[i] = column;
        }
    }
}

/// `longestPaths`: each node's longest path along `next`, or `None` on a cycle.
fn longest_paths(n: usize, next: &[Vec<usize>]) -> Option<Vec<f64>> {
    let mut waiting = vec![0usize; n];
    for targets in next {
        for &t in targets {
            waiting[t] += 1;
        }
    }
    let mut x = vec![0.0f64; n];
    let mut queue: Vec<usize> = (0..n).filter(|&i| waiting[i] == 0).collect();
    let mut q = 0;
    while q < queue.len() {
        let node = queue[q];
        q += 1;
        for &t in &next[node] {
            x[t] = x[t].max(x[node] + 1.0);
            waiting[t] -= 1;
            if waiting[t] == 0 {
                queue.push(t);
            }
        }
    }
    (queue.len() == n).then_some(x)
}

/// Whether the links make a cycle (`circular link`).
pub(super) fn has_cycle(n: usize, links: &[(usize, usize)]) -> bool {
    let mut next = vec![Vec::new(); n];
    for &(s, t) in links {
        next[s].push(t);
    }
    longest_paths(n, &next).is_none()
}

/// `d3Sankey`. `links` are `(source, target, flow)`; the graph must have no cycle.
pub(super) fn d3_sankey(count: usize, links: &[(usize, usize, f64)], o: &Options) -> Graph {
    let scale = flow_scale(links.iter().map(|l| l.2));
    let mut nodes: Vec<D3Node> = (0..count)
        .map(|_| D3Node {
            source_links: Vec::new(),
            target_links: Vec::new(),
            value: 0.0,
            depth: 0.0,
            height: 0.0,
            layer: 0,
            x0: 0.0,
            x1: 0.0,
            y0: 0.0,
            y1: 0.0,
        })
        .collect();
    let d3links: Vec<D3Link> = links
        .iter()
        .enumerate()
        .map(|(i, &(s, t, flow))| {
            nodes[s].source_links.push(i);
            nodes[t].target_links.push(i);
            D3Link {
                source: s,
                target: t,
                value: flow * scale,
                width: 0.0,
                y0: 0.0,
                y1: 0.0,
            }
        })
        .collect();
    if count == 0 {
        return Graph {
            nodes,
            links: d3links,
            scale,
        };
    }
    for node in nodes.iter_mut() {
        node.value = js_max(
            sum(node.source_links.iter().map(|&l| d3links[l].value)),
            sum(node.target_links.iter().map(|&l| d3links[l].value)),
        );
    }
    let next: Vec<Vec<usize>> = nodes
        .iter()
        .map(|n| n.source_links.iter().map(|&l| d3links[l].target).collect())
        .collect();
    let prev: Vec<Vec<usize>> = nodes
        .iter()
        .map(|n| n.target_links.iter().map(|&l| d3links[l].source).collect())
        .collect();
    let depths = longest_paths(count, &next).unwrap_or_else(|| vec![0.0; count]);
    let heights = longest_paths(count, &prev).unwrap_or_else(|| vec![0.0; count]);
    for (i, node) in nodes.iter_mut().enumerate() {
        node.depth = depths[i];
        node.height = heights[i];
    }
    // computeNodeLayers
    let layers = nodes.iter().fold(0.0f64, |m, n| m.max(n.depth)) + 1.0;
    let kx = if layers > 1.0 {
        (o.x1 - o.x0 - o.node_width) / (layers - 1.0)
    } else {
        0.0
    };
    let nl = layers as usize;
    let mut columns: Vec<Vec<usize>> = vec![Vec::new(); nl];
    for i in 0..count {
        let node = &nodes[i];
        let a = match o.align {
            Align::Left => node.depth,
            Align::Right => layers - 1.0 - node.height,
            Align::Justify => {
                if node.source_links.is_empty() {
                    layers - 1.0
                } else {
                    node.depth
                }
            }
            Align::Center => {
                if !node.target_links.is_empty() {
                    node.depth
                } else if !node.source_links.is_empty() {
                    d3_min(
                        node.source_links
                            .iter()
                            .map(|&l| nodes[d3links[l].target].depth),
                    )
                    .unwrap_or(f64::NAN)
                        - 1.0
                } else {
                    0.0
                }
            }
        };
        let layer = js_max(0.0, js_min(layers - 1.0, a.floor()));
        let layer = if layer.is_nan() { 0 } else { layer as usize };
        let node = &mut nodes[i];
        node.layer = layer;
        node.x0 = o.x0 + layer as f64 * kx;
        node.x1 = node.x0 + o.node_width;
        columns[layer].push(i);
    }
    let longest = columns.iter().map(Vec::len).max().unwrap_or(0) as f64;
    let py = js_min(o.node_padding, (o.y1 - o.y0) / (longest - 1.0));
    let mut e = Engine {
        nodes,
        links: d3links,
        py: if py.is_nan() { o.node_padding } else { py },
        y0: o.y0,
        y1: o.y1,
    };
    e.initialize_node_breadths(&columns);
    for i in 0..ITERATIONS {
        let alpha = jsmath::pow(DECAY, i as f64);
        let beta = js_max(1.0 - alpha, (i as f64 + 1.0) / ITERATIONS as f64);
        e.relax_right_to_left(&mut columns, alpha, beta);
        e.relax_left_to_right(&mut columns, alpha, beta);
    }
    // computeLinkBreadths
    for n in 0..e.nodes.len() {
        let mut ys = e.nodes[n].y0;
        let mut yt = ys;
        for k in 0..e.nodes[n].source_links.len() {
            let l = e.nodes[n].source_links[k];
            e.links[l].y0 = ys + e.links[l].width / 2.0;
            ys += e.links[l].width;
        }
        for k in 0..e.nodes[n].target_links.len() {
            let l = e.nodes[n].target_links[k];
            e.links[l].y1 = yt + e.links[l].width / 2.0;
            yt += e.links[l].width;
        }
    }
    Graph {
        nodes: e.nodes,
        links: e.links,
        scale,
    }
}
