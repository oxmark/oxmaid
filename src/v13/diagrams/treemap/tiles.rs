//! d3-hierarchy 3.1.2 as v12's treemap calls it. Ports `src/layout/tiles.ts` and `src/sum.ts`
//! of `@mermaid-js/diagram-treemap`: `hierarchy(root).sum(…).sort(…)`, then the squarified
//! treemap with `paddingTop`, `paddingInner` and `round(true)`, operation for operation.

use super::TreemapModel;
use crate::jsmath;
use crate::v13::core::svg::escape::js_round;
use crate::v13::diagrams::chart_kit::{js_order, stable_sort_by};

/// One node of the tiled tree (`Tile`).
#[derive(Debug, Clone)]
pub(super) struct Tile {
    /// The model row; `None` for the hidden root.
    pub node: Option<usize>,
    pub depth: usize,
    pub parent: Option<usize>,
    pub children: Option<Vec<usize>>,
    pub value: f64,
    pub weight: f64,
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}

/// `TiledTree`.
pub(super) struct TiledTree {
    pub tiles: Vec<Tile>,
    /// The nodes with children, the root first, breadth first.
    pub branches: Vec<usize>,
    /// The nodes without children, depth first.
    pub leaves: Vec<usize>,
}

const GOLDEN_RATIO: f64 = 1.618_033_988_749_895;
const PAD: f64 = 10.0;
const PAD_TOP: f64 = 25.0 + 10.0;

/// `tileTreemap`.
pub(super) fn tile_treemap(m: &TreemapModel, width: f64, height: f64, padding: f64) -> TiledTree {
    let mut tiles = vec![tile(None, 0, None)];
    // `hierarchy`
    if !m.roots.is_empty() {
        let mut stack: Vec<(usize, &[usize])> = vec![(0, &m.roots)];
        while let Some((parent, rows)) = stack.pop() {
            let depth = tiles[parent].depth + 1;
            let mut children = Vec::with_capacity(rows.len());
            for &row in rows {
                let child = tiles.len();
                tiles.push(tile(Some(row), depth, Some(parent)));
                if !m.nodes[row].children.is_empty() {
                    stack.push((child, &m.nodes[row].children));
                }
                children.push(child);
            }
            tiles[parent].children = Some(children);
        }
    }
    let depth_first = each_before(&tiles);
    sum(&mut tiles, &depth_first, m);
    for &t in &depth_first {
        if let Some(mut c) = tiles[t].children.take() {
            stable_sort_by(&mut c, &mut |a: &usize, b: &usize| {
                js_order(tiles[*b].value - tiles[*a].value)
            });
            tiles[t].children = Some(c);
        }
    }
    let sorted = each_before(&tiles);
    position(&mut tiles, &sorted, width, height, padding);
    let leaves = sorted
        .iter()
        .copied()
        .filter(|&t| tiles[t].children.is_none())
        .collect();
    let mut branches = Vec::new();
    if tiles[0].children.is_some() {
        branches.push(0);
        let mut k = 0;
        while k < branches.len() {
            let t = branches[k];
            for &c in tiles[t].children.as_deref().unwrap_or(&[]) {
                if tiles[c].children.is_some() {
                    branches.push(c);
                }
            }
            k += 1;
        }
    }
    TiledTree {
        tiles,
        branches,
        leaves,
    }
}

fn tile(node: Option<usize>, depth: usize, parent: Option<usize>) -> Tile {
    Tile {
        node,
        depth,
        parent,
        children: None,
        value: 0.0,
        weight: 0.0,
        x0: 0.0,
        y0: 0.0,
        x1: 0.0,
        y1: 0.0,
    }
}

/// `eachBefore` order.
fn each_before(tiles: &[Tile]) -> Vec<usize> {
    let mut out = Vec::with_capacity(tiles.len());
    let mut stack = vec![0usize];
    while let Some(t) = stack.pop() {
        out.push(t);
        if let Some(c) = &tiles[t].children {
            stack.extend(c.iter().rev());
        }
    }
    out
}

/// `sum`: d3's values, and the weights the tiling divides by.
fn sum(tiles: &mut [Tile], depth_first: &[usize], m: &TreemapModel) {
    const MAX_TILE_WEIGHT_LOG2: f64 = 500.0;
    let max_tile_weight = jsmath::pow(2.0, MAX_TILE_WEIGHT_LOG2);
    let mut leaves = 0usize;
    let mut largest = 0.0f64;
    for &t in depth_first.iter().rev() {
        let own = tiles[t].node.and_then(|n| m.nodes[n].value).unwrap_or(0.0);
        let mut value = if own.is_nan() { 0.0 } else { own };
        let mut weight = 0.0;
        match &tiles[t].children {
            Some(c) => {
                for &k in c.iter().rev() {
                    value += tiles[k].value;
                }
                for &k in c.iter().rev() {
                    weight += tiles[k].weight;
                }
            }
            None => {
                weight = if value.is_finite() && value > 0.0 {
                    value
                } else {
                    0.0
                };
                largest = if largest.is_nan() || weight.is_nan() {
                    f64::NAN
                } else {
                    largest.max(weight)
                };
                leaves += 1;
            }
        }
        tiles[t].value = value;
        tiles[t].weight = weight;
    }
    if tiles[depth_first[0]].weight <= max_tile_weight {
        return;
    }
    let scale = jsmath::pow(
        2.0,
        MAX_TILE_WEIGHT_LOG2 - largest.log2().ceil() - (leaves as f64).log2().ceil(),
    );
    for &t in depth_first.iter().rev() {
        tiles[t].weight = match &tiles[t].children {
            Some(c) => c.iter().fold(0.0, |s, &k| s + tiles[k].weight),
            None => tiles[t].weight * scale,
        };
    }
}

/// d3's `treemap(root)`: `positionNode` in `eachBefore` order, then rounding.
fn position(tiles: &mut [Tile], depth_first: &[usize], width: f64, height: f64, padding: f64) {
    let root = depth_first[0];
    tiles[root].x0 = 0.0;
    tiles[root].y0 = 0.0;
    tiles[root].x1 = width;
    tiles[root].y1 = height;
    let inner = padding / 2.0;
    for &t in depth_first {
        let p = if tiles[t].depth == 0 { 0.0 } else { inner };
        let (mut x0, mut y0, mut x1, mut y1) = (
            tiles[t].x0 + p,
            tiles[t].y0 + p,
            tiles[t].x1 - p,
            tiles[t].y1 - p,
        );
        if x1 < x0 {
            x0 = (x0 + x1) / 2.0;
            x1 = x0;
        }
        if y1 < y0 {
            y0 = (y0 + y1) / 2.0;
            y1 = y0;
        }
        tiles[t].x0 = x0;
        tiles[t].y0 = y0;
        tiles[t].x1 = x1;
        tiles[t].y1 = y1;
        if tiles[t].children.is_some() {
            let mut area = Span {
                x0: x0 + (PAD - inner),
                y0: y0 + (PAD_TOP - inner),
                x1: x1 - (PAD - inner),
                y1: y1 - (PAD - inner),
            };
            if area.x1 < area.x0 {
                area.x0 = (area.x0 + area.x1) / 2.0;
                area.x1 = area.x0;
            }
            if area.y1 < area.y0 {
                area.y0 = (area.y0 + area.y1) / 2.0;
                area.y1 = area.y0;
            }
            squarify(tiles, t, area);
        }
    }
    for &t in depth_first {
        let r = &mut tiles[t];
        r.x0 = js_round(r.x0);
        r.y0 = js_round(r.y0);
        r.x1 = js_round(r.x1);
        r.y1 = js_round(r.y1);
    }
}

#[derive(Clone, Copy)]
struct Span {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

fn max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}

/// `squarifyRatio(φ, parent, …)` over `area`.
fn squarify(tiles: &mut [Tile], parent: usize, mut area: Span) {
    let nodes = tiles[parent].children.clone().unwrap_or_default();
    let n = nodes.len();
    let mut value = tiles[parent].weight;
    let mut i0 = 0;
    let mut i1 = 0;
    while i0 < n {
        let dx = area.x1 - area.x0;
        let dy = area.y1 - area.y0;
        let mut sum_value;
        loop {
            sum_value = tiles[nodes[i1]].weight;
            i1 += 1;
            if sum_value != 0.0 || i1 >= n {
                break;
            }
        }
        let mut min_value = sum_value;
        let mut max_value = sum_value;
        let alpha = max(dy / dx, dx / dy) / (value * GOLDEN_RATIO);
        let mut beta = sum_value * sum_value * alpha;
        let mut min_ratio = max(max_value / beta, beta / min_value);
        while i1 < n {
            let node_value = tiles[nodes[i1]].weight;
            sum_value += node_value;
            if node_value < min_value {
                min_value = node_value;
            }
            if node_value > max_value {
                max_value = node_value;
            }
            beta = sum_value * sum_value * alpha;
            let new_ratio = max(max_value / beta, beta / min_value);
            if new_ratio > min_ratio {
                sum_value -= node_value;
                break;
            }
            min_ratio = new_ratio;
            i1 += 1;
        }
        let has_value = value != 0.0 && !value.is_nan();
        if dx < dy {
            let end = if has_value {
                area.y0 + dy * sum_value / value
            } else {
                area.y1
            };
            dice(tiles, &nodes[i0..i1], sum_value, Span { y1: end, ..area });
            if has_value {
                area.y0 = end;
            }
        } else {
            let end = if has_value {
                area.x0 + dx * sum_value / value
            } else {
                area.x1
            };
            slice(tiles, &nodes[i0..i1], sum_value, Span { x1: end, ..area });
            if has_value {
                area.x0 = end;
            }
        }
        value -= sum_value;
        i0 = i1;
    }
}

/// `row.value && (span.x1 - span.x0) / row.value`.
fn ratio(row_value: f64, len: f64) -> f64 {
    if row_value == 0.0 || row_value.is_nan() {
        row_value
    } else {
        len / row_value
    }
}

/// `treemapDice`.
fn dice(tiles: &mut [Tile], row: &[usize], row_value: f64, span: Span) {
    let k = ratio(row_value, span.x1 - span.x0);
    let mut x = span.x0;
    for &t in row {
        let w = tiles[t].weight;
        let node = &mut tiles[t];
        node.y0 = span.y0;
        node.y1 = span.y1;
        node.x0 = x;
        x += w * k;
        node.x1 = x;
    }
}

/// `treemapSlice`.
fn slice(tiles: &mut [Tile], row: &[usize], row_value: f64, span: Span) {
    let k = ratio(row_value, span.y1 - span.y0);
    let mut y = span.y0;
    for &t in row {
        let w = tiles[t].weight;
        let node = &mut tiles[t];
        node.x0 = span.x0;
        node.x1 = span.x1;
        node.y0 = y;
        y += w * k;
        node.y1 = y;
    }
}
