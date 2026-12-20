//! Ports `packages/core/src/layout/tree/{index,tree}.ts` of Mermaid 13.0.0:
//! the `tree` engine (D280–D285), a two-sided tidy tree. The root sits in the
//! middle, its first branches run right and the rest left, each side a tidy
//! tree whose levels run outwards. Input that is not one tree is laid out as
//! a spanning forest. Linear work.

use super::check::{check_graph, check_label_sizes, Extra};
use super::layered::layered::{jmax, jmin};
use super::title::{title_align, title_low, title_point};
use super::types::{
    IdMap, LayoutEdge, LayoutError, LayoutGraph, LayoutGroup, LayoutModel, LayoutModelEdge,
    LayoutModelGroup, LayoutModelNode, Point, RoutePoint, Side,
};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, PartialEq)]
struct Rect {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

/// The forest and every per-node array, indexed by the node's place in
/// `graph.nodes`.
struct Forest<'a> {
    graph: &'a LayoutGraph,
    index: HashMap<&'a str, usize>,
    /// Each node's tree edge, by edge index; -1 for a root.
    via: Vec<i64>,
    first: Vec<i64>,
    next: Vec<i64>,
    gap: Vec<f64>,
    label: Vec<f64>,
    w: Vec<f64>,
    h: Vec<f64>,
    /// Depth-first order, roots in source order.
    order: Vec<usize>,
}

/// The spanning forest (D285): each node's parent is the source of its first
/// incoming edge; where those parents make a cycle, the cycle's first node
/// in source order becomes a root.
fn tree_edges(graph: &LayoutGraph, index: &HashMap<&str, usize>) -> Vec<i64> {
    let n = graph.nodes.len();
    let mut parent = vec![-1i64; n];
    let mut via = vec![-1i64; n];
    for (k, e) in graph.edges.iter().enumerate() {
        let (Some(&s), Some(&t)) = (index.get(e.source.as_str()), index.get(e.target.as_str()))
        else {
            continue;
        };
        if s == t || via[t] != -1 {
            continue;
        }
        parent[t] = s as i64;
        via[t] = k as i64;
    }
    let mut state = vec![0u8; n];
    let mut walk: Vec<usize> = Vec::new();
    for i in 0..n {
        walk.clear();
        let mut v = i as i64;
        while v != -1 && state[v as usize] == 0 {
            state[v as usize] = 1;
            walk.push(v as usize);
            v = parent[v as usize];
        }
        if v != -1 && state[v as usize] == 1 {
            let v = v as usize;
            let mut root = v;
            let from = walk.iter().position(|&u| u == v).unwrap_or(walk.len());
            for &u in &walk[from..] {
                root = root.min(u);
            }
            via[root] = -1;
        }
        for &u in &walk {
            state[u] = 2;
        }
    }
    via
}

fn forest_of(graph: &LayoutGraph) -> Result<Forest<'_>, LayoutError> {
    check_graph(
        graph,
        &Extra {
            edge: Some(&check_label_sizes),
            ..Extra::default()
        },
    )?;
    let index: HashMap<&str, usize> = graph
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.id.as_str(), i))
        .collect();
    let n = graph.nodes.len();
    let via = tree_edges(graph, &index);
    let w: Vec<f64> = graph.nodes.iter().map(|d| d.width).collect();
    let h: Vec<f64> = graph.nodes.iter().map(|d| d.height).collect();
    let mut first = vec![-1i64; n];
    let mut last = vec![-1i64; n];
    let mut next = vec![-1i64; n];
    let mut gap = vec![graph.spacing.rank; n];
    let mut label = vec![0.0; n];
    for (k, e) in graph.edges.iter().enumerate() {
        let Some(&t) = index.get(e.target.as_str()) else {
            continue;
        };
        if via[t] != k as i64 {
            continue;
        }
        let s = index[e.source.as_str()];
        if first[s] == -1 {
            first[s] = t as i64;
        } else {
            next[last[s] as usize] = t as i64;
        }
        last[s] = t as i64;
        let Some(l) = e.label else { continue };
        gap[s] = jmax(gap[s], l.width);
        label[t] = l.height;
    }
    let mut order = Vec::with_capacity(n);
    let mut stack: Vec<usize> = Vec::new();
    let mut kids: Vec<usize> = Vec::new();
    for (r, &up) in via.iter().enumerate() {
        if up != -1 {
            continue;
        }
        stack.push(r);
        while let Some(v) = stack.pop() {
            order.push(v);
            kids.clear();
            let mut c = first[v];
            while c != -1 {
                kids.push(c as usize);
                c = next[c as usize];
            }
            stack.extend(kids.iter().rev());
        }
    }
    Ok(Forest {
        graph,
        index,
        via,
        first,
        next,
        gap,
        label,
        w,
        h,
        order,
    })
}

/// Each subtree's band across the flow (see `tree.ts` `Bands`).
struct Bands {
    extent: Vec<f64>,
    rel: Vec<f64>,
    own: Vec<f64>,
    kids: Vec<f64>,
    stacked: f64,
}

impl Bands {
    fn new(f: &Forest) -> Bands {
        let n = f.w.len();
        let mut b = Bands {
            extent: vec![0.0; n],
            rel: vec![0.0; n],
            own: vec![0.0; n],
            kids: vec![0.0; n],
            stacked: 0.0,
        };
        for &v in f.order.iter().rev() {
            if f.via[v] == -1 {
                continue;
            }
            if f.first[v] == -1 {
                b.extent[v] = f.h[v];
                continue;
            }
            let middle = b.stack(f, f.first[v], -1);
            let top = middle - f.h[v] / 2.0;
            let mut low = jmin(0.0, top);
            let mut high = jmax(b.stacked, top + f.h[v]);
            let mut c = f.first[v];
            while c != -1 {
                let cu = c as usize;
                c = f.next[cu];
                if f.label[cu] == 0.0 {
                    continue;
                }
                let mid = (middle + b.rel[cu] + b.own[cu] + f.h[cu] / 2.0) / 2.0;
                low = jmin(low, mid - f.label[cu] / 2.0);
                high = jmax(high, mid + f.label[cu] / 2.0);
            }
            b.extent[v] = high - low;
            b.own[v] = top - low;
            b.kids[v] = -low;
        }
        b
    }

    /// Stacks the siblings from `from` up to (not including) `to`, a node
    /// gap apart, and returns where their parent's middle belongs.
    fn stack(&mut self, f: &Forest, from: i64, to: i64) -> f64 {
        let across = f.graph.spacing.node;
        let mut y = 0.0;
        let mut end = from;
        let mut c = from;
        while c != to {
            let cu = c as usize;
            self.rel[cu] = y;
            y += self.extent[cu] + across;
            end = c;
            c = f.next[cu];
        }
        self.stacked = y - across;
        let mid = |c: usize| self.rel[c] + self.own[c] + f.h[c] / 2.0;
        (mid(from as usize) + mid(end as usize)) / 2.0
    }
}

/// D283: the first branches go right and the rest left, cut where the
/// sides' heights are closest. Returns the first left branch, or -1.
fn split(f: &Forest, b: &Bands, root: usize) -> i64 {
    let across = f.graph.spacing.node;
    let mut count = 0.0;
    let mut total = 0.0;
    let mut c = f.first[root];
    while c != -1 {
        count += 1.0;
        total += b.extent[c as usize];
        c = f.next[c as usize];
    }
    let mut cut = -1;
    let mut best = f64::INFINITY;
    let mut right = 0.0;
    let mut k = 0.0;
    let mut c = f.first[root];
    while c != -1 && f.next[c as usize] != -1 {
        right += b.extent[c as usize];
        k += 1.0;
        let diff = (2.0 * right - total + (2.0 * k - count) * across).abs();
        if diff < best {
            best = diff;
            cut = f.next[c as usize];
        }
        c = f.next[c as usize];
    }
    cut
}

/// Node centres and sides (1 right, -1 left); returns the bottom of the
/// last tree.
fn place(f: &Forest, b: &mut Bands, x: &mut [f64], y: &mut [f64], side: &mut [i8]) -> f64 {
    let (order, via, first, next, w, h, gap, label) = (
        &f.order, &f.via, &f.first, &f.next, &f.w, &f.h, &f.gap, &f.label,
    );
    let mut band = vec![0.0; w.len()];
    let mut cursor = 0.0;
    let mut start = 0;
    while start < order.len() {
        let mut end = start + 1;
        while end < order.len() && via[order[end]] != -1 {
            end += 1;
        }
        let root = order[start];
        let cut = split(f, b, root);
        for (from, to, dir) in [(first[root], cut, 1i8), (cut, -1, -1i8)] {
            if from == -1 || from == to {
                continue;
            }
            let middle = b.stack(f, from, to);
            let mut c = from;
            while c != to {
                let cu = c as usize;
                band[cu] = b.rel[cu] - middle;
                side[cu] = dir;
                c = next[cu];
            }
        }
        let mut top = -h[root] / 2.0;
        let mut bottom = h[root] / 2.0;
        for &v in &order[start..end] {
            if v != root {
                y[v] = band[v] + b.own[v] + h[v] / 2.0;
                top = jmin(top, band[v] + b.own[v]);
                bottom = jmax(bottom, y[v] + h[v] / 2.0);
            }
            let mut c = first[v];
            while c != -1 {
                let cu = c as usize;
                if v != root {
                    side[cu] = side[v];
                    band[cu] = band[v] + b.kids[v] + b.rel[cu];
                }
                x[cu] = x[v] + f64::from(side[cu]) * (w[v] / 2.0 + gap[v] + w[cu] / 2.0);
                c = next[cu];
            }
        }
        let mut c = first[root];
        while c != -1 {
            let cu = c as usize;
            top = jmin(top, y[cu] / 2.0 - label[cu] / 2.0);
            bottom = jmax(bottom, y[cu] / 2.0 + label[cu] / 2.0);
            c = next[cu];
        }
        let shift = if start == 0 { 0.0 } else { cursor - top };
        for &v in &order[start..end] {
            y[v] += shift;
        }
        cursor = bottom + shift + f.graph.spacing.node;
        start = end;
    }
    cursor
}

/// Rectangles by id, in insertion order (a JavaScript `Map`).
#[derive(Default)]
struct Boxes {
    index: HashMap<String, usize>,
    rects: Vec<Rect>,
}

impl Boxes {
    fn get(&self, id: &str) -> Option<Rect> {
        self.index.get(id).map(|&i| self.rects[i])
    }
    fn set(&mut self, id: &str, r: Rect) {
        match self.index.get(id) {
            Some(&i) => self.rects[i] = r,
            None => {
                self.index.insert(id.to_string(), self.rects.len());
                self.rects.push(r);
            }
        }
    }
    fn grow(&mut self, id: &str, r: Rect) {
        match self.index.get(id) {
            None => self.set(id, r),
            Some(&i) => {
                let c = &mut self.rects[i];
                c.x0 = jmin(c.x0, r.x0);
                c.y0 = jmin(c.y0, r.y0);
                c.x1 = jmax(c.x1, r.x1);
                c.y1 = jmax(c.y1, r.y1);
            }
        }
    }
}

/// Each group's nesting depth (1 at the top), memoised.
fn group_depths(groups: &[LayoutGroup]) -> HashMap<&str, f64> {
    let by_id: HashMap<&str, &LayoutGroup> = groups.iter().map(|g| (g.id.as_str(), g)).collect();
    let mut depth: HashMap<&str, f64> = HashMap::with_capacity(groups.len());
    let mut chain: Vec<&str> = Vec::new();
    let mut on_chain: HashSet<&str> = HashSet::new();
    for g in groups {
        chain.clear();
        on_chain.clear();
        let mut at: Option<&str> = Some(&g.id);
        while let Some(a) = at {
            if !by_id.contains_key(a) || depth.contains_key(a) || on_chain.contains(a) {
                break;
            }
            chain.push(a);
            on_chain.insert(a);
            at = by_id[a].parent.as_deref();
        }
        let mut d = at.and_then(|a| depth.get(a).copied()).unwrap_or(0.0);
        for &c in chain.iter().rev() {
            d += 1.0;
            depth.insert(c, d);
        }
    }
    depth
}

/// Group boxes (D285): their content's bounds plus padding, inner groups
/// first, at least as wide as the title; groups with no nodes stacked below.
fn group_boxes(graph: &LayoutGraph, boxes: &mut Boxes, below: f64) {
    let by_id: HashSet<&str> = graph.groups.iter().map(|g| g.id.as_str()).collect();
    let mut content = Boxes::default();
    for n in &graph.nodes {
        if let Some(p) = n.parent.as_deref() {
            if by_id.contains(p) {
                content.grow(p, boxes.get(&n.id).expect("every node is boxed"));
            }
        }
    }
    let depth = group_depths(&graph.groups);
    let mut inner: Vec<(usize, f64)> = graph
        .groups
        .iter()
        .enumerate()
        .map(|(k, g)| (k, depth[g.id.as_str()]))
        .collect();
    // `b.d - a.d || a.k - b.k`; depths are small whole numbers.
    inner.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    let close = |g: &LayoutGroup, c: Rect, boxes: &mut Boxes, content: &mut Boxes| {
        let pad = g.padding;
        let mut r = Rect {
            x0: c.x0 - pad.left,
            y0: c.y0 - pad.top,
            x1: c.x1 + pad.right,
            y1: c.y1 + pad.bottom,
        };
        let short = g.title.map_or(0.0, |t| t.width) + pad.left + pad.right - (r.x1 - r.x0);
        if short > 0.0 {
            r.x0 -= short / 2.0;
            r.x1 += short / 2.0;
        }
        boxes.set(&g.id, r);
        if let Some(p) = g.parent.as_deref() {
            if p != g.id && by_id.contains(p) {
                content.grow(p, r);
            }
        }
    };
    let mut empty: Vec<usize> = Vec::new();
    let mut is_empty = vec![false; graph.groups.len()];
    for &(k, _) in &inner {
        let g = &graph.groups[k];
        match content.get(&g.id) {
            Some(c) => close(g, c, boxes, &mut content),
            None => {
                empty.push(k);
                is_empty[k] = true;
            }
        }
    }
    if empty.is_empty() {
        return;
    }
    let mut cursor = below;
    for g in &graph.groups {
        if let Some(r) = boxes.get(&g.id) {
            cursor = jmax(cursor, r.y1 + graph.spacing.node);
        }
    }
    for &k in &empty {
        let g = &graph.groups[k];
        let c = match content.get(&g.id) {
            Some(c) => c,
            None => {
                let pad = g.padding;
                let c = Rect {
                    x0: 0.0,
                    y0: cursor + pad.top,
                    x1: 0.0,
                    y1: cursor + pad.top,
                };
                cursor += pad.top + pad.bottom + graph.spacing.node;
                c
            }
        };
        close(g, c, boxes, &mut content);
    }
    for &(k, _) in &inner {
        if !is_empty[k] {
            let g = &graph.groups[k];
            let c = content.get(&g.id).expect("closed groups have content");
            close(g, c, boxes, &mut content);
        }
    }
}

/// Where the line from a box's centre towards (dx, dy) leaves it, and
/// through which side.
fn exit(r: Rect, dx: f64, dy: f64) -> (RoutePoint, Side) {
    let hw = (r.x1 - r.x0) / 2.0;
    let hh = (r.y1 - r.y0) / 2.0;
    let tx = if dx == 0.0 {
        f64::INFINITY
    } else {
        hw / dx.abs()
    };
    let ty = if dy == 0.0 {
        f64::INFINITY
    } else {
        hh / dy.abs()
    };
    let flat = tx <= ty;
    let t = jmin(tx, ty);
    let mut side = if dy > 0.0 { Side::Bottom } else { Side::Top };
    if flat {
        side = if dx > 0.0 { Side::Right } else { Side::Left };
    }
    (
        RoutePoint {
            x: r.x0 + hw + t * dx,
            y: r.y0 + hh + t * dy,
            h: flat,
        },
        side,
    )
}

fn rp(x: f64, y: f64, h: bool) -> RoutePoint {
    RoutePoint { x, y, h }
}

/// A straight route between two boxes' borders; a loop off the right side
/// for one box.
fn straight(from: Rect, to: Rect, same: bool, r#loop: f64) -> (Vec<RoutePoint>, (Side, Side)) {
    if same {
        let q = (from.y1 - from.y0) / 4.0;
        let cy = (from.y0 + from.y1) / 2.0;
        return (
            vec![
                rp(from.x1, cy - q, true),
                rp(from.x1 + r#loop, cy - q, true),
                rp(from.x1 + r#loop, cy + q, false),
                rp(from.x1, cy + q, true),
            ],
            (Side::Right, Side::Right),
        );
    }
    let mut dx = (to.x0 + to.x1 - from.x0 - from.x1) / 2.0;
    let dy = (to.y0 + to.y1 - from.y0 - from.y1) / 2.0;
    if dx == 0.0 && dy == 0.0 {
        dx = 1.0;
    }
    let (a, sa) = exit(from, dx, dy);
    let (b, sb) = exit(to, -dx, -dy);
    (vec![a, rp(b.x, b.y, a.h)], (sa, sb))
}

struct Route {
    points: Vec<RoutePoint>,
    ports: (Side, Side),
    label: Option<Point>,
    start_label: Option<Point>,
    end_label: Option<Point>,
}

fn route(
    f: &Forest,
    e: &LayoutEdge,
    k: usize,
    x: &[f64],
    y: &[f64],
    side: &[i8],
    boxes: &Boxes,
) -> Route {
    let t = f.index.get(e.target.as_str()).copied();
    let (points, ports) = match t {
        Some(t) if f.via[t] == k as i64 => {
            let s = f.index[e.source.as_str()];
            let dir = f64::from(side[t]);
            (
                vec![
                    rp(x[s] + (dir * f.w[s]) / 2.0, y[s], true),
                    rp(x[t] - (dir * f.w[t]) / 2.0, y[t], true),
                ],
                if dir > 0.0 {
                    (Side::Right, Side::Left)
                } else {
                    (Side::Left, Side::Right)
                },
            )
        }
        _ => {
            let from = boxes.get(&e.source).expect("ends are boxed");
            let to = boxes.get(&e.target).expect("ends are boxed");
            straight(from, to, e.source == e.target, f.graph.spacing.rank / 2.0)
        }
    };
    let a = points[0];
    let b = points[points.len() - 1];
    let along = |u: f64| Point {
        x: a.x + (b.x - a.x) * u,
        y: a.y + (b.y - a.y) * u,
    };
    Route {
        label: e.label.map(|_| along(0.5)),
        start_label: e.start_label.map(|_| along(0.25)),
        end_label: e.end_label.map(|_| along(0.75)),
        points,
        ports,
    }
}

/// Everything's bounds: boxes, route points and labels.
fn bounds(graph: &LayoutGraph, boxes: &Boxes, routes: &[Route]) -> Rect {
    let mut all = Rect {
        x0: f64::INFINITY,
        y0: f64::INFINITY,
        x1: f64::NEG_INFINITY,
        y1: f64::NEG_INFINITY,
    };
    let mut take = |x: f64, y: f64, hw: f64, hh: f64| {
        all.x0 = jmin(all.x0, x - hw);
        all.y0 = jmin(all.y0, y - hh);
        all.x1 = jmax(all.x1, x + hw);
        all.y1 = jmax(all.y1, y + hh);
    };
    for r in &boxes.rects {
        take(
            (r.x0 + r.x1) / 2.0,
            (r.y0 + r.y1) / 2.0,
            (r.x1 - r.x0) / 2.0,
            (r.y1 - r.y0) / 2.0,
        );
    }
    for (e, r) in graph.edges.iter().zip(routes) {
        for p in &r.points {
            take(p.x, p.y, 0.0, 0.0);
        }
        for (size, p) in [
            (e.label, r.label),
            (e.start_label, r.start_label),
            (e.end_label, r.end_label),
        ] {
            if let (Some(s), Some(p)) = (size, p) {
                take(p.x, p.y, s.width / 2.0, s.height / 2.0);
            }
        }
    }
    if all.x0 > all.x1 {
        Rect {
            x0: 0.0,
            y0: 0.0,
            x1: 0.0,
            y1: 0.0,
        }
    } else {
        all
    }
}

/// The `tree` engine.
pub(crate) fn tree(graph: &LayoutGraph) -> Result<LayoutModel, LayoutError> {
    let f = forest_of(graph)?;
    let n = graph.nodes.len();
    let (mut x, mut y, mut side) = (vec![0.0; n], vec![0.0; n], vec![0i8; n]);
    let mut bands = Bands::new(&f);
    let cursor = place(&f, &mut bands, &mut x, &mut y, &mut side);
    let mut boxes = Boxes::default();
    for (i, d) in graph.nodes.iter().enumerate() {
        let (cx, cy) = (x[i], y[i]);
        boxes.set(
            &d.id,
            Rect {
                x0: cx - f.w[i] / 2.0,
                y0: cy - f.h[i] / 2.0,
                x1: cx + f.w[i] / 2.0,
                y1: cy + f.h[i] / 2.0,
            },
        );
    }
    group_boxes(graph, &mut boxes, cursor);
    let routes: Vec<Route> = graph
        .edges
        .iter()
        .enumerate()
        .map(|(k, e)| route(&f, e, k, &x, &y, &side, &boxes))
        .collect();

    let pad = graph.diagram_padding.unwrap_or(0.0);
    let all = bounds(graph, &boxes, &routes);
    let dx = pad - all.x0;
    let dy = pad - all.y0;
    let mv = |p: Point| Point {
        x: p.x + dx,
        y: p.y + dy,
    };
    let mut nodes = IdMap::with_capacity(n);
    for (i, d) in graph.nodes.iter().enumerate() {
        nodes.set(
            &d.id,
            LayoutModelNode {
                x: x[i] + dx,
                y: y[i] + dy,
                width: f.w[i],
                height: f.h[i],
            },
        );
    }
    let mut groups = IdMap::with_capacity(graph.groups.len());
    for g in &graph.groups {
        let r = boxes.get(&g.id).expect("every group is boxed");
        let frame = [r.x0 + dx, r.y0 + dy, r.x1 + dx, r.y1 + dy];
        let p = g.padding;
        groups.set(
            &g.id,
            LayoutModelGroup {
                x: (r.x0 + r.x1) / 2.0 + dx,
                y: (r.y0 + r.y1) / 2.0 + dy,
                width: r.x1 - r.x0,
                height: r.y1 - r.y0,
                title: title_point(
                    g,
                    frame,
                    (if title_low(g) { p.bottom } else { p.top }) / 2.0,
                    if title_align(g) < 0 { p.left } else { p.right },
                ),
            },
        );
    }
    let mut edges = IdMap::with_capacity(graph.edges.len());
    for (e, r) in graph.edges.iter().zip(routes) {
        edges.set(
            &e.id,
            LayoutModelEdge {
                points: r
                    .points
                    .iter()
                    .map(|p| RoutePoint {
                        x: p.x + dx,
                        y: p.y + dy,
                        h: p.h,
                    })
                    .collect(),
                label: r.label.map(mv),
                start_label: r.start_label.map(mv),
                end_label: r.end_label.map(mv),
                ports: r.ports,
                curve: None,
                radius: None,
            },
        );
    }
    Ok(LayoutModel {
        width: all.x1 - all.x0 + 2.0 * pad,
        height: all.y1 - all.y0 + 2.0 * pad,
        nodes,
        edges,
        groups,
        direction: graph.direction,
    })
}
