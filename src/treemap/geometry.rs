//! d3-hierarchy 3.1.2's `hierarchy`, `sum`, `sort` and `treemap` with the
//! squarified tiling (ISC; see LICENSE.d3-hierarchy), ported step by step so
//! the floating-point arithmetic matches Mermaid's layout exactly.

use super::Node;

/// A node of the hierarchy Mermaid builds from `{ name: '', children }`.
pub(super) struct HNode {
    /// Index into `Treemap::nodes`; `None` for the synthetic root.
    pub data: Option<usize>,
    pub parent: Option<usize>,
    pub children: Vec<usize>,
    pub depth: usize,
    pub value: f64,
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}

/// JavaScript's `Math.max` of two numbers (NaN wins).
fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}

/// JavaScript's `Math.round`.
fn js_round(v: f64) -> f64 {
    let r = v.floor();
    if v - r >= 0.5 {
        r + 1.0
    } else {
        r
    }
}

/// Lays out the treemap like Mermaid's renderer: `hierarchy(root)
/// .sum(value).sort(desc)` then `treemap().size([w, h])` with the section
/// paddings, `paddingInner(inner)` and `round(true)`.
pub(super) fn layout(nodes: &[Node], width: f64, height: f64, inner: f64) -> Vec<HNode> {
    let mut data_children: Vec<Vec<usize>> = vec![Vec::new(); nodes.len()];
    let mut top = Vec::new();
    for (i, n) in nodes.iter().enumerate() {
        match n.parent.filter(|&p| p < i) {
            Some(p) => data_children[p].push(i),
            None => top.push(i),
        }
    }
    let mut h = vec![HNode {
        data: None,
        parent: None,
        children: Vec::new(),
        depth: 0,
        value: 0.0,
        x0: 0.0,
        y0: 0.0,
        x1: 0.0,
        y1: 0.0,
    }];
    // Breadth-first construction, as d3's `hierarchy`.
    let mut queue = std::collections::VecDeque::from([(0usize, top)]);
    while let Some((id, kids)) = queue.pop_front() {
        for k in kids {
            let child = h.len();
            h.push(HNode {
                data: Some(k),
                parent: Some(id),
                children: Vec::new(),
                depth: h[id].depth + 1,
                value: 0.0,
                x0: 0.0,
                y0: 0.0,
                x1: 0.0,
                y1: 0.0,
            });
            h[id].children.push(child);
            queue.push_back((child, data_children[k].clone()));
        }
    }
    // `sum`: post-order, children added last to first.
    let order = pre_order(&h);
    for &id in order.iter().rev() {
        let own = h[id]
            .data
            .and_then(|d| nodes[d].value)
            .filter(|v| !v.is_nan())
            .unwrap_or(0.0);
        let mut sum = own;
        for &c in h[id].children.iter().rev() {
            sum += h[c].value;
        }
        h[id].value = sum;
    }
    // `sort`: pre-order, stable, by descending value.
    for &id in &order {
        let mut kids = std::mem::take(&mut h[id].children);
        kids.sort_by(|&a, &b| {
            (h[b].value - h[a].value)
                .partial_cmp(&0.0)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        h[id].children = kids;
    }
    h[0].x1 = width;
    h[0].y1 = height;
    let mut padding_stack = vec![0.0; 1];
    for id in pre_order(&h) {
        position(&mut h, id, &mut padding_stack, inner);
    }
    for n in &mut h {
        n.x0 = js_round(n.x0);
        n.y0 = js_round(n.y0);
        n.x1 = js_round(n.x1);
        n.y1 = js_round(n.y1);
    }
    h
}

/// d3's `eachBefore` order.
pub(super) fn pre_order(h: &[HNode]) -> Vec<usize> {
    let mut out = Vec::with_capacity(h.len());
    let mut stack = vec![0];
    while let Some(id) = stack.pop() {
        out.push(id);
        stack.extend(h[id].children.iter().rev().copied());
    }
    out
}

/// d3's `descendants()` order (breadth first).
pub(super) fn breadth_first(h: &[HNode]) -> Vec<usize> {
    let mut out = vec![0];
    let mut i = 0;
    while i < out.len() {
        out.extend(h[out[i]].children.iter().copied());
        i += 1;
    }
    out
}

const SECTION_HEADER_HEIGHT: f64 = 25.0;
const SECTION_INNER_PADDING: f64 = 10.0;

fn position(h: &mut [HNode], id: usize, stack: &mut Vec<f64>, inner: f64) {
    let depth = h[id].depth;
    let mut p = stack[depth];
    let n = &h[id];
    let (mut x0, mut y0, mut x1, mut y1) = (n.x0 + p, n.y0 + p, n.x1 - p, n.y1 - p);
    if x1 < x0 {
        x0 = (x0 + x1) / 2.0;
        x1 = x0;
    }
    if y1 < y0 {
        y0 = (y0 + y1) / 2.0;
        y1 = y0;
    }
    let n = &mut h[id];
    n.x0 = x0;
    n.y0 = y0;
    n.x1 = x1;
    n.y1 = y1;
    if !n.children.is_empty() {
        p = inner / 2.0;
        if stack.len() <= depth + 1 {
            stack.resize(depth + 2, 0.0);
        }
        stack[depth + 1] = p;
        x0 += SECTION_INNER_PADDING - p;
        y0 += SECTION_HEADER_HEIGHT + SECTION_INNER_PADDING - p;
        x1 -= SECTION_INNER_PADDING - p;
        y1 -= SECTION_INNER_PADDING - p;
        if x1 < x0 {
            x0 = (x0 + x1) / 2.0;
            x1 = x0;
        }
        if y1 < y0 {
            y0 = (y0 + y1) / 2.0;
            y1 = y0;
        }
        squarify(h, id, x0, y0, x1, y1);
    }
}

fn squarify(h: &mut [HNode], parent: usize, mut x0: f64, mut y0: f64, x1: f64, y1: f64) {
    let ratio = (1.0 + 5.0_f64.sqrt()) / 2.0;
    let nodes = h[parent].children.clone();
    let n = nodes.len();
    let mut value = h[parent].value;
    let (mut i0, mut i1) = (0, 0);
    while i0 < n {
        let dx = x1 - x0;
        let dy = y1 - y0;
        let mut sum_value;
        loop {
            sum_value = h[nodes[i1]].value;
            i1 += 1;
            if !(sum_value == 0.0 || sum_value.is_nan()) || i1 >= n {
                break;
            }
        }
        let mut min_value = sum_value;
        let mut max_value = sum_value;
        let alpha = js_max(dy / dx, dx / dy) / (value * ratio);
        let mut beta = sum_value * sum_value * alpha;
        let mut min_ratio = js_max(max_value / beta, beta / min_value);
        while i1 < n {
            let node_value = h[nodes[i1]].value;
            sum_value += node_value;
            if node_value < min_value {
                min_value = node_value;
            }
            if node_value > max_value {
                max_value = node_value;
            }
            beta = sum_value * sum_value * alpha;
            let new_ratio = js_max(max_value / beta, beta / min_value);
            if new_ratio > min_ratio {
                sum_value -= node_value;
                break;
            }
            min_ratio = new_ratio;
            i1 += 1;
        }
        let row = &nodes[i0..i1];
        let truthy = |v: f64| v != 0.0 && !v.is_nan();
        if dx < dy {
            let top = y0;
            let bottom = if truthy(value) {
                y0 += dy * sum_value / value;
                y0
            } else {
                y1
            };
            dice(h, row, sum_value, x0, top, x1, bottom);
        } else {
            let left = x0;
            let right = if truthy(value) {
                x0 += dx * sum_value / value;
                x0
            } else {
                x1
            };
            slice(h, row, sum_value, left, y0, right, y1);
        }
        value -= sum_value;
        i0 = i1;
    }
}

fn dice(h: &mut [HNode], row: &[usize], value: f64, mut x0: f64, y0: f64, x1: f64, y1: f64) {
    let k = if value != 0.0 && !value.is_nan() {
        (x1 - x0) / value
    } else {
        value
    };
    for &id in row {
        let n = &mut h[id];
        n.y0 = y0;
        n.y1 = y1;
        n.x0 = x0;
        x0 += n.value * k;
        n.x1 = x0;
    }
}

fn slice(h: &mut [HNode], row: &[usize], value: f64, x0: f64, mut y0: f64, x1: f64, y1: f64) {
    let k = if value != 0.0 && !value.is_nan() {
        (y1 - y0) / value
    } else {
        value
    };
    for &id in row {
        let n = &mut h[id];
        n.x0 = x0;
        n.x1 = x1;
        n.y0 = y0;
        y0 += n.value * k;
        n.y1 = y0;
    }
}
