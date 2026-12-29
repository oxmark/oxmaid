//! Ports `packages/core/src/layout/layered/layered.ts` (Mermaid 13.0.0): the
//! layered (Sugiyama-style) layout of one flat graph, number for number.
//! Ranks run down the y axis; callers rotate the result for other directions.
//!
//! The comments of the original explain the aims; the port keeps its
//! structure (flat typed arrays, the same loops in the same order) so that
//! every float comes out bit for bit as V8 computes it. The grid mode
//! (`opt.grid`, character cells for the text output) is in `grid.rs`.

use super::super::units::LayoutMetrics;
use crate::fdlibm::hypot;

/// Node kinds.
pub(crate) const NODE: u8 = 0;
pub(crate) const DUMMY: u8 = 1;
pub(crate) const LABEL: u8 = 2;
pub(crate) const START_PORT: u8 = 3;
pub(crate) const END_PORT: u8 = 4;

#[derive(Clone, Debug)]
pub(crate) struct LNode {
    pub w: f64,
    pub h: f64,
    pub kind: u8,
    pub pin: f64,
    /// Port's cross-flow destination; NaN if unknown.
    pub hint: f64,
    /// Initial cross-flow position; NaN if unknown.
    pub key: f64,
    pub span: f64,
    /// How far the middle of the room `w` lies from the node's middle `x`,
    /// across the flow (a self-loop's room, drawn on one side).
    pub bias: f64,
    pub x: f64,
    pub y: f64,
    pub rank: i32,
}

#[derive(Clone, Debug)]
pub(crate) struct LEdge {
    pub tail: usize,
    pub head: usize,
    pub minlen: f64,
    pub label_w: f64,
    pub label_h: f64,
    pub tail_dx: f64,
    pub head_dx: f64,
    pub tail_fixed: bool,
    pub head_fixed: bool,
    /// Room an edge-end label takes along the flow next to each end (D102).
    pub tail_end: f64,
    pub head_end: f64,
    /// The ends with an arrowhead: 1 the head, 2 the tail, both or neither 3 or 0 (D682).
    pub heads: u8,
    /// An end of the edge is an edge port (D794).
    pub port: bool,
    pub reversed: bool,
    pub points: Vec<f64>,
    pub label_x: f64,
    pub label_y: f64,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct LayeredOptions {
    pub node_sep: f64,
    pub edge_sep: f64,
    pub rank_sep: f64,
    pub port_sep: f64,
    pub tracks: bool,
    pub straight: bool,
    pub apart: bool,
    pub head_room: f64,
    /// `of` maps nodes to groups, `parent` groups to parents; -1 for none.
    pub groups: Option<(Vec<i32>, Vec<i32>)>,
    pub order_only: bool,
    pub metrics: LayoutMetrics,
    /// Character cells (`hooks`).
    pub grid: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct LayeredResult {
    pub width: f64,
    pub height: f64,
    pub crossings: f64,
    pub declared: f64,
}

/// Every input `layered` reads from `nodes` and `edges`.
pub(crate) fn layout_inputs(nodes: &[LNode], edges: &[LEdge]) -> Vec<f64> {
    let mut v = Vec::with_capacity(nodes.len() * 8 + edges.len() * 13);
    for n in nodes {
        v.extend_from_slice(&[
            n.w,
            n.h,
            n.kind as f64,
            n.pin,
            n.hint,
            n.key,
            n.span,
            n.bias,
        ]);
    }
    let b = |x: bool| if x { 1.0 } else { 0.0 };
    for e in edges {
        v.extend_from_slice(&[
            e.tail as f64,
            e.head as f64,
            e.minlen,
            e.label_w,
            e.label_h,
            e.tail_dx,
            e.head_dx,
            b(e.tail_fixed),
            b(e.head_fixed),
            e.tail_end,
            e.head_end,
            e.heads as f64,
            b(e.port),
        ]);
    }
    v
}

pub(crate) fn lnode(w: f64, h: f64, kind: u8) -> LNode {
    LNode {
        w,
        h,
        kind,
        pin: 0.0,
        hint: f64::NAN,
        key: f64::NAN,
        span: 0.0,
        bias: 0.0,
        x: 0.0,
        y: 0.0,
        rank: 0,
    }
}

pub(crate) fn ledge(tail: usize, head: usize, minlen: f64, label_w: f64, label_h: f64) -> LEdge {
    LEdge {
        tail,
        head,
        minlen,
        label_w,
        label_h,
        tail_dx: 0.0,
        head_dx: 0.0,
        tail_fixed: false,
        head_fixed: false,
        tail_end: 0.0,
        head_end: 0.0,
        heads: 1,
        port: false,
        reversed: false,
        points: Vec::new(),
        label_x: 0.0,
        label_y: 0.0,
    }
}

const MAX_SWEEPS: usize = 24;
const MAX_DUMMIES: i64 = 20000;
const MIN_SLOPE: f64 = 0.125;
const MAX_GAP: f64 = 3.0;
const LEVEL_WIDE: f64 = 2.0;
const CROSSED_SLOPE: f64 = 0.5;
pub(crate) const IN_LINE: f64 = 0.5;
const TWIN: f64 = 1.0;
const MAX_WEIGHED: usize = 400;
const SAMPLES: usize = 16;

const HELD: u8 = 0;
const LEAVES: u8 = 1;
const ARRIVES: u8 = 2;

/// `routeGeometry.ts` `ease`: the S-curve handle factor.
pub(crate) fn ease(across: f64, along: f64) -> f64 {
    let a = across.abs();
    let d = if a == 0.0 || a.is_nan() { 1.0 } else { a };
    0.25f64.max(0.5f64.min((4.0 * along.abs()) / d))
}

/// `Math.max` of two numbers (NaN wins).
#[inline]
pub(crate) fn jmax(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a > b {
        a
    } else if b > a {
        b
    } else if a == 0.0 && b == 0.0 {
        if a.is_sign_positive() {
            a
        } else {
            b
        }
    } else {
        a
    }
}

/// `Math.min` of two numbers (NaN wins).
#[inline]
pub(crate) fn jmin(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a < b {
        a
    } else if b < a {
        b
    } else if a == 0.0 && b == 0.0 {
        if a.is_sign_negative() {
            a
        } else {
            b
        }
    } else {
        a
    }
}

/// A JS comparator's verdict: `a || b` on numbers, then its sign.
#[inline]
pub(crate) fn js_order(d: f64) -> std::cmp::Ordering {
    if d > 0.0 {
        std::cmp::Ordering::Greater
    } else if d < 0.0 {
        std::cmp::Ordering::Less
    } else {
        std::cmp::Ordering::Equal
    }
}

/// `x || y` for numbers: `y` when `x` is 0 or NaN.
#[inline]
pub(crate) fn or(x: f64, y: f64) -> f64 {
    if x == 0.0 || x.is_nan() {
        y
    } else {
        x
    }
}

#[inline]
fn is_dummy(kind: u8) -> bool {
    kind == DUMMY || kind == LABEL
}

fn gap_between(other: u8, own: u8, node_sep: f64, sep: f64) -> f64 {
    if other == NODE {
        return node_sep / 2.0 + sep / 2.0;
    }
    if other == own {
        sep
    } else {
        sep / 2.0
    }
}

fn sort_range(list: &mut [i32], from: usize, to: usize, key: &[i32]) {
    for i in from + 1..to {
        let item = list[i];
        let k = key[item as usize];
        let mut j = i as isize - 1;
        while j >= from as isize && {
            let lj = list[j as usize];
            key[lj as usize] > k || (key[lj as usize] == k && lj > item)
        } {
            list[(j + 1) as usize] = list[j as usize];
            j -= 1;
        }
        list[(j + 1) as usize] = item;
    }
}

fn sort_by_bary(
    list: &mut [i32],
    count: usize,
    bary: &[f64],
    pos: &[i32],
    right: bool,
    spare: &mut [i32],
) {
    let before = |a: i32, b: i32| -> bool {
        let (ba, bb) = (bary[a as usize], bary[b as usize]);
        ba < bb
            || (ba == bb
                && (if right {
                    pos[a as usize] > pos[b as usize]
                } else {
                    pos[a as usize] < pos[b as usize]
                }))
    };
    const RUN: usize = 8;
    let mut s = 0;
    while s < count {
        let end = count.min(s + RUN);
        for i in s + 1..end {
            let item = list[i];
            let mut j = i as isize - 1;
            while j >= s as isize && before(item, list[j as usize]) {
                list[(j + 1) as usize] = list[j as usize];
                j -= 1;
            }
            list[(j + 1) as usize] = item;
        }
        s += RUN;
    }
    let mut in_list = true;
    let mut width = RUN;
    while width < count {
        if in_list {
            merge_pass(list, spare, count, width, &before);
        } else {
            merge_pass(spare, list, count, width, &before);
        }
        in_list = !in_list;
        width *= 2;
    }
    if !in_list {
        list[..count].copy_from_slice(&spare[..count]);
    }
}

fn merge_pass(
    from: &[i32],
    to: &mut [i32],
    count: usize,
    width: usize,
    before: &dyn Fn(i32, i32) -> bool,
) {
    let mut s = 0;
    while s < count {
        let mid = count.min(s + width);
        let end = count.min(s + 2 * width);
        let (mut i, mut j, mut k) = (s, mid, s);
        while i < mid && j < end {
            if before(from[j], from[i]) {
                to[k] = from[j];
                j += 1;
            } else {
                to[k] = from[i];
                i += 1;
            }
            k += 1;
        }
        while i < mid {
            to[k] = from[i];
            k += 1;
            i += 1;
        }
        while j < end {
            to[k] = from[j];
            k += 1;
            j += 1;
        }
        s += 2 * width;
    }
}

pub(super) struct Graph {
    pub(super) n: usize,
    pub(super) real: usize,
    max_rank: usize,
    pub(super) w: Vec<f64>,
    /// How far each node's room reaches left and right of its middle.
    left: Vec<f64>,
    right: Vec<f64>,
    pub(super) kind: Vec<u8>,
    rank: Vec<i32>,
    ef: Vec<i32>,
    et: Vec<i32>,
    pub(super) efd: Vec<f64>,
    pub(super) etd: Vec<f64>,
    pub(super) succ_start: Vec<i32>,
    pub(super) succ_e: Vec<i32>,
    pub(super) pred_start: Vec<i32>,
    pub(super) pred_e: Vec<i32>,
    layer_start: Vec<i32>,
    order: Vec<i32>,
    pos: Vec<i32>,
    offsets: bool,
    fixed: Vec<u8>,
    grp: Option<Vec<i32>>,
    group_parent: Option<Vec<i32>>,
    pub(super) m: LayoutMetrics,
}

#[derive(Default)]
struct Pieces {
    from: Vec<f64>,
    to: Vec<f64>,
    rank: Vec<i32>,
    lower: Vec<i32>,
    track: Vec<i32>,
    levels: Vec<i32>,
    wide: Vec<u8>,
    port: Vec<u8>,
}

#[inline]
fn u(x: i32) -> usize {
    x as usize
}

/// Sorts a JS array with a comparator (V8's sort is stable, as is Rust's).
fn js_sort<T: Copy>(v: &mut [T], mut cmp: impl FnMut(T, T) -> f64) {
    v.sort_by(|a, b| js_order(cmp(*a, *b)));
}

pub(crate) fn layered(
    nodes: &mut [LNode],
    edges: &mut [LEdge],
    opt: &LayeredOptions,
) -> LayeredResult {
    let real = nodes.len();
    if real == 0 {
        return LayeredResult::default();
    }
    let m = edges.len();
    if real == 1 && m == 0 && nodes[0].kind == NODE {
        let node = &mut nodes[0];
        node.rank = 0;
        node.x = node.w / 2.0 - node.bias;
        node.y = node.h / 2.0;
        return LayeredResult {
            width: node.w,
            height: node.h,
            ..Default::default()
        };
    }

    let mut step: i32 = 1;
    if m > 0 {
        let mut seen = crate::grid::hash::HashSet::default();
        for e in edges.iter() {
            let a = e.tail.min(e.head) as u64;
            let b = e.tail.max(e.head) as u64;
            let key = a * real as u64 + b;
            if e.label_w > 0.0 || seen.contains(&key) {
                step = 2;
                break;
            }
            seen.insert(key);
        }
    }

    orient(nodes, edges);
    rank(nodes, edges, step);

    let mut span = vec![0i32; m];
    let mut dummies: i64 = 0;
    for ei in 0..m {
        let e = &edges[ei];
        span[ei] = (nodes[e.head].rank - nodes[e.tail].rank).abs();
        if span[ei] > 1 {
            dummies += (span[ei] - 1) as i64;
        }
    }
    let mut direct = vec![0u8; m];
    if dummies > MAX_DUMMIES {
        let mut longest: Vec<usize> = (0..m).filter(|&ei| span[ei] > 1).collect();
        longest.sort_by(|&a, &b| span[b].cmp(&span[a]).then(a.cmp(&b)));
        for ei in longest {
            if dummies <= MAX_DUMMIES {
                break;
            }
            direct[ei] = 1;
            dummies -= (span[ei] - 1) as i64;
        }
    }

    let n = real + dummies as usize;
    let mut w = vec![0f64; n];
    let mut h = vec![0f64; n];
    let mut kind = vec![0u8; n];
    let mut rank_of = vec![0i32; n];
    let mut max_rank: i32 = 0;
    for i in 0..real {
        let node = &nodes[i];
        w[i] = node.w;
        h[i] = node.h;
        kind[i] = node.kind;
        rank_of[i] = node.rank;
        if node.rank > max_rank {
            max_rank = node.rank;
        }
    }
    let max_rank_u = max_rank as usize;

    let mut segments = 0usize;
    for ei in 0..m {
        if direct[ei] == 0 {
            segments += span[ei] as usize;
        }
    }
    let mut ef = vec![0i32; segments];
    let mut et = vec![0i32; segments];
    let mut efd = vec![0f64; segments];
    let mut etd = vec![0f64; segments];
    let mut first_dummy = vec![-1i32; m];
    let mut heads = vec![0u8; max_rank_u + 1];
    let mut label_node = vec![-1i32; m];
    let mut spans = false;
    for i in 0..real {
        if nodes[i].span > 0.0 && nodes[i].kind == NODE {
            spans = true;
        }
    }
    let mut efk: Option<Vec<u8>> = spans.then(|| vec![0u8; segments]);
    let mut etk: Option<Vec<u8>> = spans.then(|| vec![0u8; segments]);
    let mut first_seg = vec![-1i32; m];
    let mut last_seg = vec![-1i32; m];
    // Segment ends held where their offset puts them.
    let mut efh = vec![0u8; segments];
    let mut eth = vec![0u8; segments];
    let mut key = vec![f64::NAN; n];
    for i in 0..real {
        key[i] = nodes[i].key;
    }
    let mut offsets = false;
    {
        let mut next = real;
        let mut ce = 0usize;
        for ei in 0..m {
            if direct[ei] != 0 {
                continue;
            }
            let e = &edges[ei];
            let a = if e.reversed { e.head } else { e.tail };
            let b = if e.reversed { e.tail } else { e.head };
            let a_dx = if e.reversed { e.head_dx } else { e.tail_dx };
            let b_dx = if e.reversed { e.tail_dx } else { e.head_dx };
            if a_dx != 0.0 || b_dx != 0.0 {
                offsets = true;
            }
            let ra = rank_of[a];
            let rb = rank_of[b];
            let mut label_rank = -1i32;
            if e.label_w > 0.0 {
                label_rank = ra + ((rb - ra) >> 1);
                if step == 2 && rb - ra >= 4 {
                    if (label_rank & 1) == 1 {
                        label_rank += if e.reversed { 1 } else { -1 };
                    }
                } else if step == 2 && (label_rank & 1) == 0 {
                    label_rank += if e.reversed { 1 } else { -1 };
                }
            }
            let mut prev = a;
            if rb - ra > 1 {
                first_dummy[ei] = next as i32;
            }
            first_seg[ei] = ce as i32;
            efh[ce] = u8::from(if e.reversed {
                e.head_fixed
            } else {
                e.tail_fixed
            });
            if let Some(efk) = efk.as_mut() {
                if !(if e.reversed {
                    e.head_fixed
                } else {
                    e.tail_fixed
                }) {
                    efk[ce] = if e.reversed { ARRIVES } else { LEAVES };
                }
            }
            for r in ra + 1..rb {
                let d = next;
                next += 1;
                rank_of[d] = r;
                key[d] = key[a] + ((key[b] - key[a]) * (r - ra) as f64) / (rb - ra) as f64;
                if r == label_rank {
                    w[d] = e.label_w;
                    h[d] = e.label_h;
                    kind[d] = LABEL;
                    label_node[ei] = d as i32;
                    // 1 where the label moves up the ranks, 2 down, 3 where it stays midway.
                    if e.heads == 1 || e.heads == 2 {
                        heads[r as usize] |= if (e.heads == 2) != e.reversed { 2 } else { 1 };
                    } else {
                        heads[r as usize] |= 3;
                    }
                } else {
                    kind[d] = DUMMY;
                }
                ef[ce] = prev as i32;
                et[ce] = d as i32;
                efd[ce] = if prev == a { a_dx } else { 0.0 };
                ce += 1;
                prev = d;
            }
            ef[ce] = prev as i32;
            et[ce] = b as i32;
            efd[ce] = if prev == a { a_dx } else { 0.0 };
            etd[ce] = b_dx;
            eth[ce] = u8::from(if e.reversed {
                e.tail_fixed
            } else {
                e.head_fixed
            });
            if let Some(etk) = etk.as_mut() {
                if !(if e.reversed {
                    e.tail_fixed
                } else {
                    e.head_fixed
                }) {
                    etk[ce] = if e.reversed { LEAVES } else { ARRIVES };
                }
            }
            last_seg[ei] = ce as i32;
            ce += 1;
        }
    }

    let mut grp: Option<Vec<i32>> = None;
    if let Some((of, parent)) = opt.groups.as_ref() {
        let mut g = vec![0i32; n];
        g[..real].copy_from_slice(&of[..real]);
        let depth = |mut gr: i32| -> i32 {
            let mut d = 0;
            while gr >= 0 {
                d += 1;
                gr = parent[u(gr)];
            }
            d
        };
        let lca = |mut x: i32, mut y: i32| -> i32 {
            let mut dx = depth(x);
            let mut dy = depth(y);
            while dx > dy {
                x = parent[u(x)];
                dx -= 1;
            }
            while dy > dx {
                y = parent[u(y)];
                dy -= 1;
            }
            while x != y {
                x = parent[u(x)];
                y = parent[u(y)];
            }
            x
        };
        for ei in 0..m {
            if first_dummy[ei] < 0 {
                continue;
            }
            let e = &edges[ei];
            let gr = lca(of[e.tail], of[e.head]);
            let d0 = u(first_dummy[ei]);
            for d in d0..d0 + span[ei] as usize - 1 {
                g[d] = gr;
            }
        }
        grp = Some(g);
    }

    let mut succ_start = vec![0i32; n + 1];
    let mut pred_start = vec![0i32; n + 1];
    for e in 0..segments {
        succ_start[u(ef[e]) + 1] += 1;
        pred_start[u(et[e]) + 1] += 1;
    }
    for i in 0..n {
        succ_start[i + 1] += succ_start[i];
        pred_start[i + 1] += pred_start[i];
    }
    let mut succ_e = vec![0i32; segments];
    let mut pred_e = vec![0i32; segments];
    {
        let mut sf = succ_start[..n].to_vec();
        let mut pf = pred_start[..n].to_vec();
        for e in 0..segments {
            let a = u(ef[e]);
            succ_e[u(sf[a])] = e as i32;
            sf[a] += 1;
            let b = u(et[e]);
            pred_e[u(pf[b])] = e as i32;
            pf[b] += 1;
        }
    }

    let mut layer_start = vec![0i32; max_rank_u + 2];
    for i in 0..n {
        layer_start[u(rank_of[i]) + 1] += 1;
    }
    for r in 0..=max_rank_u {
        layer_start[r + 1] += layer_start[r];
    }
    let mut order = vec![0i32; n];
    let mut pos = vec![0i32; n];

    {
        let mut by_rank = vec![0i32; n];
        let mut fill = layer_start[..=max_rank_u].to_vec();
        for i in 0..n {
            let r = u(rank_of[i]);
            by_rank[u(fill[r])] = i as i32;
            fill[r] += 1;
        }
        fill.copy_from_slice(&layer_start[..=max_rank_u]);
        let mut visited = vec![0u8; n];
        let mut stack: Vec<i32> = Vec::new();
        for k in 0..n {
            if visited[u(by_rank[k])] != 0 {
                continue;
            }
            stack.push(by_rank[k]);
            while let Some(v) = stack.pop() {
                let v = u(v);
                if visited[v] != 0 {
                    continue;
                }
                visited[v] = 1;
                let r = u(rank_of[v]);
                order[u(fill[r])] = v as i32;
                fill[r] += 1;
                let mut j = succ_start[v + 1] - 1;
                while j >= succ_start[v] {
                    let wn = et[u(succ_e[u(j)])];
                    if visited[u(wn)] == 0 {
                        stack.push(wn);
                    }
                    j -= 1;
                }
            }
        }
    }

    let sort_rank = |order: &mut [i32], r: usize, key: &dyn Fn(usize) -> f64| -> bool {
        let s = u(layer_start[r]);
        let e = u(layer_start[r + 1]);
        if e - s < 2 {
            return false;
        }
        for i in s..e {
            if key(u(order[i])).is_nan() {
                return false;
            }
        }
        let mut layer: Vec<(i32, usize)> = order[s..e]
            .iter()
            .enumerate()
            .map(|(i, &v)| (v, i))
            .collect();
        layer.sort_by(|&(a, ia), &(b, ib)| {
            js_order(or(key(u(a)) - key(u(b)), ia as f64 - ib as f64))
        });
        for (i, (v, _)) in layer.into_iter().enumerate() {
            order[s + i] = v;
        }
        true
    };
    for r in 0..=max_rank_u {
        sort_rank(&mut order, r, &|v| key[v]);
    }

    let pinned = nodes.iter().any(|nd| nd.pin != 0.0);
    if pinned {
        for r in 0..=max_rank_u {
            let s = u(layer_start[r]);
            let e = u(layer_start[r + 1]);
            let pin_of = |v: i32| -> f64 {
                if u(v) < real {
                    nodes[u(v)].pin
                } else {
                    0.0
                }
            };
            let mut layer: Vec<(i32, usize)> = order[s..e]
                .iter()
                .enumerate()
                .map(|(i, &v)| (v, i))
                .collect();
            layer.sort_by(|&(a, ia), &(b, ib)| {
                js_order(or(pin_of(a) - pin_of(b), ia as f64 - ib as f64))
            });
            for (i, (v, _)) in layer.into_iter().enumerate() {
                order[s + i] = v;
            }
        }
    }
    let mut fixed = vec![0u8; max_rank_u + 1];
    {
        let hint = |v: usize| -> f64 {
            if v < real && (nodes[v].kind == START_PORT || nodes[v].kind == END_PORT) {
                nodes[v].hint
            } else {
                f64::NAN
            }
        };
        for r in [0, max_rank_u] {
            if sort_rank(&mut order, r, &hint) {
                fixed[r] = 1;
            }
        }
    }
    let set_positions = |order: &[i32], pos: &mut [i32], layer_start: &[i32]| {
        for r in 0..=max_rank_u {
            let s = layer_start[r];
            for i in s..layer_start[r + 1] {
                pos[u(order[u(i)])] = i - s;
            }
        }
    };
    set_positions(&order, &mut pos, &layer_start);

    let (left, right) = reach_of(nodes, &w, real, n);
    let mut g = Graph {
        n,
        real,
        max_rank: max_rank_u,
        w,
        left,
        right,
        kind,
        rank: rank_of,
        ef,
        et,
        efd,
        etd,
        succ_start,
        succ_e,
        pred_start,
        pred_e,
        layer_start,
        order,
        pos,
        offsets,
        fixed,
        grp,
        group_parent: opt.groups.as_ref().map(|(_, p)| p.clone()),
        m: opt.metrics,
    };

    let mut crossings = 0f64;
    let mut declared = 0f64;
    if segments > 0 && max_rank > 0 {
        let (c, d) = reduce_crossings(&mut g, nodes);
        crossings = c as f64;
        declared = d as f64;
        let (order, pos) = (&g.order, &mut g.pos);
        set_positions(order, pos, &g.layer_start);
    }
    // The order is final: from here on the neighbour lists are read left to right.
    sort_neighbours(&mut g);
    if opt.order_only {
        let at = position(&g, opt);
        for i in 0..real {
            nodes[i].x = at[i];
        }
        for ei in 0..m {
            let e = &mut edges[ei];
            let a = if e.reversed { e.head } else { e.tail };
            let b = if e.reversed { e.tail } else { e.head };
            let mut pts = vec![g.rank[a] as f64, at[a]];
            if direct[ei] == 0 && first_dummy[ei] >= 0 {
                let d0 = u(first_dummy[ei]);
                for d in d0..d0 + span[ei] as usize - 1 {
                    pts.push(g.rank[d] as f64);
                    pts.push(at[d]);
                }
            }
            pts.push(g.rank[b] as f64);
            pts.push(at[b]);
            e.points = pts;
        }
        return LayeredResult {
            width: 0.0,
            height: 0.0,
            crossings,
            declared,
        };
    }

    let sides = match (efk.as_ref(), etk.as_ref()) {
        (Some(efk), Some(etk)) => spread(&mut g, nodes, efk, etk),
        _ => Vec::new(),
    };

    let mut xs = position(&g, opt);
    if !opt.grid {
        pull_to_held(&g, opt, &mut xs, &efh, &eth);
    }

    let empty = empty_ranks(&g);
    if let (Some(efk), Some(etk)) = (efk.as_ref(), etk.as_ref()) {
        let free = free_ends(&g, efk, etk);
        align_labels(&g, nodes, &mut xs, &free, opt, empty.as_deref());
        settle(
            &mut g,
            nodes,
            &xs,
            efk,
            etk,
            &free,
            empty.as_deref(),
            &sides,
        );
        snap(&g, &mut xs, empty.as_deref(), opt);
        write_back_ends(edges, &direct, &first_seg, &last_seg, &g);
    }

    align_ports(&g, &mut xs, empty.as_deref());
    // On the grid a label's line runs through the middle of a cell inside the label's box, and
    // the box itself sits on the grid: `label_at` holds the box's middle.
    let label_at = opt.grid.then(|| {
        let at = super::grid::on_grid(&mut g, nodes, &mut xs, &efh, &eth);
        write_back_ends(edges, &direct, &first_seg, &last_seg, &g);
        at
    });

    let mut on_line = vec![0u8; n];
    if let Some(empty) = empty.as_deref() {
        if !opt.tracks {
            straighten(
                &g,
                &mut xs,
                empty,
                &first_dummy,
                &span,
                if opt.apart { 0.0 } else { opt.edge_sep },
                &mut on_line,
            );
        }
    }
    if !opt.tracks {
        past_labels(&g, &mut xs, &first_dummy, &span, opt.edge_sep, &mut on_line);
    }
    let g = g;
    let (rank_of, ef, et, efd, etd) = (&g.rank, &g.ef, &g.et, &g.efd, &g.etd);
    let layer_start = &g.layer_start;
    let order = &g.order;
    let kind = &g.kind;
    let mut piece_start = vec![0i32; m + 1];
    let mut pieces: Option<Pieces> =
        (opt.tracks || (efk.is_some() && !opt.straight)).then(Pieces::default);
    let mut track_count = vec![0i32; max_rank_u + 1];
    if let Some(pieces) = pieces.as_mut() {
        for ei in 0..m {
            piece_start[ei] = pieces.from.len() as i32;
            if direct[ei] != 0 {
                continue;
            }
            let d0 = first_dummy[ei];
            let end = if d0 < 0 { d0 } else { d0 + span[ei] - 1 };
            let mut twin = false;
            let mut d = d0;
            while d < end {
                let bare = empty.as_ref().is_some_and(|em| em[u(rank_of[u(d)])] == 1);
                if !opt.tracks && bare != (on_line[u(d)] == 1) {
                    twin = true;
                }
                d += 1;
            }
            if twin {
                continue;
            }
            let port = u8::from(edges[ei].port);
            let fs = u(first_seg[ei]);
            let mut x = xs[u(ef[fs])] + efd[fs];
            let mut rank = rank_of[u(ef[fs])];
            let mut d = d0;
            while d < end {
                if empty.as_ref().is_some_and(|em| em[u(rank_of[u(d)])] != 0) {
                    d += 1;
                    continue;
                }
                pieces.from.push(x);
                pieces.to.push(xs[u(d)]);
                pieces.rank.push(rank);
                pieces.lower.push(d);
                pieces.port.push(port);
                x = xs[u(d)];
                rank = rank_of[u(d)];
                d += 1;
            }
            let ls = u(last_seg[ei]);
            pieces.from.push(x);
            pieces.to.push(xs[u(et[ls])] + etd[ls]);
            pieces.rank.push(rank);
            pieces.lower.push(-1);
            pieces.port.push(port);
        }
        piece_start[m] = pieces.from.len() as i32;
    }

    let port_only = |r: usize, k: u8| -> bool {
        let mut found = false;
        for i in layer_start[r]..layer_start[r + 1] {
            let kk = kind[u(order[u(i)])];
            if kk == k {
                found = true;
            } else if kk != DUMMY {
                return false;
            }
        }
        found
    };
    let start_ranks = if port_only(0, START_PORT) { step } else { 0 };
    let end_ranks = if port_only(max_rank_u, END_PORT) {
        step
    } else {
        0
    };
    let mut run = vec![0f64; max_rank_u + 1];
    for e in 0..segments {
        let across = (xs[u(ef[e])] + efd[e] - xs[u(et[e])] - etd[e]).abs();
        let r = u(rank_of[u(ef[e])]);
        if across > run[r] {
            run[r] = across;
        }
    }
    let mut band_top = vec![0f64; max_rank_u + 1];
    let mut band_bottom = vec![0f64; max_rank_u + 1];
    let stepf = step as f64;
    let usual = |r: i32| -> f64 {
        (if r < start_ranks || r >= max_rank - end_ranks {
            opt.port_sep
        } else {
            opt.rank_sep
        }) / stepf
    };
    let mut gap_under = vec![0f64; max_rank_u + 1];
    for r in 0..max_rank_u {
        gap_under[r] = if pieces.is_some() {
            usual(r as i32)
        } else {
            jmax(
                usual(r as i32),
                jmin((MAX_GAP * opt.rank_sep) / stepf, run[r] * MIN_SLOPE),
            )
        };
    }
    let mut between = vec![1u8; max_rank_u + 1];
    for i in 0..real {
        between[u(rank_of[i])] = 0;
    }
    for r in 1..max_rank_u {
        if opt.grid || between[r] == 0 || (heads[r] != 1 && heads[r] != 2) {
            continue;
        }
        let shift = jmin(
            opt.head_room / 2.0,
            gap_under[if heads[r] == 1 { r - 1 } else { r }] / 2.0,
        );
        gap_under[r - 1] += if heads[r] == 1 { -shift } else { shift };
        gap_under[r] += if heads[r] == 1 { shift } else { -shift };
    }
    let mm = &opt.metrics;
    let margin = if opt.tracks {
        mm.track_margin
    } else {
        mm.level_margin
    };
    let least_pitch = if opt.tracks {
        mm.track_pitch
    } else {
        mm.level_pitch
    };
    let most_pitch = if opt.tracks {
        mm.track_spread
    } else {
        mm.level_pitch
    };
    let mut below = vec![0i32; max_rank_u + 1];
    // Only an outer track next to a marked endpoint needs extra room (D154).
    let mut marked: Option<Vec<u8>> =
        (opt.tracks && !opt.grid && opt.head_room != 0.0 && !opt.head_room.is_nan())
            .then(|| vec![0u8; max_rank_u + 1]);
    let head_room = opt.head_room;
    if let Some(pieces) = pieces.as_mut() {
        let mut room = vec![0f64; max_rank_u + 1];
        let is_empty = |r: usize| empty.as_ref().is_some_and(|em| em[r] != 0);
        for r in 0..max_rank_u {
            if is_empty(r) {
                continue;
            }
            let mut next = r + 1;
            room[r] = gap_under[r];
            while next < max_rank_u && is_empty(next) {
                room[r] += gap_under[next];
                next += 1;
            }
            below[r] = next as i32;
        }
        for k in 0..pieces.from.len() {
            let wide = (pieces.from[k] - pieces.to[k]).abs() > LEVEL_WIDE * room[u(pieces.rank[k])];
            pieces.wide.push(wide as u8);
        }
        let mut tall = vec![0f64; max_rank_u + 1];
        assign_tracks(pieces, &mut track_count, !opt.tracks, &room, &mut tall, mm);
        if let Some(marked) = marked.as_mut() {
            mark_outer_heads(marked, pieces, &piece_start, edges, &track_count);
        }
        for r in 0..max_rank_u {
            if track_count[r] > 0 {
                let ends = marked.as_ref().map_or(0, |mk| mk[r]);
                let extra = ((ends & 1) + (ends >> 1)) as f64 * head_room;
                gap_under[r] += jmax(
                    0.0,
                    2.0 * margin + extra + (track_count[r] - 1) as f64 * least_pitch - room[r],
                );
            } else if tall[r] > 0.0 {
                gap_under[r] += jmax(0.0, jmin(MAX_GAP * opt.rank_sep, tall[r]) - room[r]);
            }
        }
    }
    room_for_ends(edges, rank_of, &direct, empty.as_deref(), &mut gap_under);
    if opt.grid {
        for v in gap_under[..max_rank_u].iter_mut() {
            *v = super::grid::ceil_to(*v);
        }
    }
    let mut y = 0f64;
    for r in 0..=max_rank_u {
        let mut hh = 0f64;
        for i in layer_start[r]..layer_start[r + 1] {
            let v = u(order[u(i)]);
            if h[v] > hh {
                hh = h[v];
            }
        }
        band_top[r] = y;
        band_bottom[r] = y + hh;
        y += hh + gap_under[r];
    }
    let height = y;
    let inset = |d: usize| -> f64 {
        if kind[d] == DUMMY && between[u(rank_of[d])] != 0 && !opt.tracks {
            (band_bottom[u(rank_of[d])] - band_top[u(rank_of[d])]) / 4.0
        } else {
            0.0
        }
    };
    let track_at = |r: usize, count: i32, on_track: i32| -> f64 {
        let top = band_bottom[r];
        let bottom = band_top[u(below[r])];
        let ends = marked.as_ref().map_or(0, |mk| mk[r]);
        let min = top + margin + (ends & 1) as f64 * head_room;
        let max = bottom - margin - (ends >> 1) as f64 * head_room;
        let pitch = if count > 1 {
            jmin(most_pitch, jmax(0.0, max - min) / (count - 1) as f64)
        } else {
            0.0
        };
        let track_width = (count - 1) as f64 * pitch;
        let first = jmax(
            min,
            jmin(max - track_width, (top + bottom - track_width) / 2.0),
        );
        if ends != 0 {
            first + on_track as f64 * pitch
        } else {
            (top + bottom) / 2.0 + (on_track as f64 - (count - 1) as f64 / 2.0) * pitch
        }
    };
    // On the grid each track of a gap takes a row of its own, clear of the rows the ends use.
    let grid_rows: Vec<Vec<f64>> = if opt.grid && pieces.is_some() {
        (0..max_rank_u)
            .map(|r| {
                let (lo, hi) = (band_bottom[r] + 1.5, band_top[u(below[r])] - 1.5);
                let count = track_count[r];
                super::grid::track_rows(lo, hi, count, |t| track_at(r, count, t))
            })
            .collect()
    } else {
        Vec::new()
    };
    let track_y = |pieces: &Pieces, piece: usize, on_track: i32| -> f64 {
        let r = u(pieces.rank[piece]);
        if let Some(&y) = grid_rows.get(r).and_then(|rows| rows.get(u(on_track))) {
            return y;
        }
        let count = if opt.tracks {
            track_count[r]
        } else {
            pieces.levels[piece]
        };
        track_at(r, count, on_track)
    };

    // How far the rooms of the nodes reach each way.
    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    for i in 0..n {
        if xs[i] - g.left[i] < min_x {
            min_x = xs[i] - g.left[i];
        }
        if xs[i] + g.right[i] > max_x {
            max_x = xs[i] + g.right[i];
        }
    }
    if opt.grid {
        min_x = super::grid::floor_to(min_x);
        max_x = super::grid::ceil_to(max_x);
    }
    let mut arrives = vec![0u8; max_rank_u + 1];
    let mut leaves = vec![0u8; max_rank_u + 1];
    for i in 0..real {
        if kind[i] != NODE || efk.is_none() {
            continue;
        }
        if g.pred_start[i + 1] > g.pred_start[i] {
            arrives[u(rank_of[i])] = 1;
        }
        if g.succ_start[i + 1] > g.succ_start[i] {
            leaves[u(rank_of[i])] = 1;
        }
    }
    for i in 0..real {
        let node = &mut nodes[i];
        let r = node.rank as usize;
        node.x = xs[i] - min_x;
        if kind[i] == NODE && leaves[r] != 0 && arrives[r] == 0 {
            node.y = band_bottom[r] - node.h / 2.0;
        } else if kind[i] == NODE && arrives[r] != 0 && leaves[r] == 0 {
            node.y = band_top[r] + node.h / 2.0;
        } else if opt.grid {
            let slack = (band_bottom[r] - band_top[r] - node.h) / 2.0;
            node.y = band_top[r] + super::grid::floor_to(slack) + node.h / 2.0;
        } else {
            node.y = (band_top[r] + band_bottom[r]) / 2.0;
        }
    }

    for ei in 0..m {
        let (rev, tail, head, tail_dx, head_dx) = {
            let e = &edges[ei];
            (e.reversed, e.tail, e.head, e.tail_dx, e.head_dx)
        };
        let first = &nodes[if rev { head } else { tail }];
        let last = &nodes[if rev { tail } else { head }];
        let mut pts: Vec<f64> = vec![
            first.x + if rev { head_dx } else { tail_dx },
            first.y + first.h / 2.0,
        ];
        let d0 = first_dummy[ei];
        if let Some(pieces) = pieces
            .as_ref()
            .filter(|_| piece_start[ei + 1] > piece_start[ei])
        {
            for k in u(piece_start[ei])..u(piece_start[ei + 1]) {
                if pieces.track[k] >= 0 && (opt.tracks || pieces.wide[k] == 1) {
                    let across = track_y(pieces, k, pieces.track[k]);
                    pts.extend_from_slice(&[
                        pieces.from[k] - min_x,
                        across,
                        pieces.to[k] - min_x,
                        across,
                    ]);
                } else if pieces.track[k] > 0 {
                    pts.push(pieces.from[k] - min_x);
                    pts.push(track_y(pieces, k, pieces.track[k] - 1));
                }
                let d = pieces.lower[k];
                if d < 0 {
                    continue;
                }
                let d = u(d);
                let r = u(rank_of[d]);
                pts.push(xs[d] - min_x);
                pts.push(band_top[r] + inset(d));
                if band_bottom[r] > band_top[r] {
                    pts.push(xs[d] - min_x);
                    pts.push(band_bottom[r] - inset(d));
                }
            }
        } else if d0 >= 0 {
            for d in u(d0)..u(d0 + span[ei] - 1) {
                if on_line[d] != 0 {
                    continue;
                }
                let x = xs[d] - min_x;
                let r = u(rank_of[d]);
                let top = band_top[r];
                let bottom = band_bottom[r];
                pts.push(x);
                pts.push(top + inset(d));
                if bottom > top {
                    pts.push(x);
                    pts.push(bottom - inset(d));
                }
            }
        }
        pts.push(last.x + if rev { tail_dx } else { head_dx });
        pts.push(last.y - last.h / 2.0);
        if rev {
            let (mut i, mut j) = (0usize, pts.len() - 2);
            while i < j {
                pts.swap(i, j);
                pts.swap(i + 1, j + 1);
                i += 2;
                j -= 2;
            }
        }
        let e = &mut edges[ei];
        let ln = label_node[ei];
        if ln >= 0 {
            let ln = u(ln);
            let (top, bottom) = (band_top[u(rank_of[ln])], band_bottom[u(rank_of[ln])]);
            if let Some(at) = &label_at {
                e.label_x = at[ln] - min_x;
                let slack = (bottom - top - e.label_h) / 2.0;
                e.label_y = top + super::grid::floor_to(slack) + e.label_h / 2.0;
            } else {
                e.label_x = xs[ln] - min_x;
                e.label_y = (top + bottom) / 2.0;
            }
        } else if e.label_w > 0.0 {
            e.label_x = (pts[0] + pts[pts.len() - 2]) / 2.0;
            e.label_y = (pts[1] + pts[pts.len() - 1]) / 2.0;
        }
        e.points = pts;
    }

    LayeredResult {
        width: max_x - min_x,
        height,
        ..Default::default()
    }
}

/// Reverses the edges that close a cycle, found by depth-first search in
/// declaration order.
pub(crate) fn orient(nodes: &[LNode], edges: &mut [LEdge]) {
    let n = nodes.len();
    let m = edges.len();
    let mut start = vec![0i32; n + 1];
    // 1 for a node with an incoming edge: not a source.
    let mut fed = vec![0u8; n];
    for e in edges.iter_mut() {
        e.reversed = nodes[e.head].kind == START_PORT || nodes[e.tail].kind == END_PORT;
        if !e.reversed {
            start[e.tail + 1] += 1;
            fed[e.head] = 1;
        }
    }
    for i in 0..n {
        start[i + 1] += start[i];
    }
    let mut out = vec![0i32; u(start[n])];
    {
        let mut fill = start[..n].to_vec();
        for (i, e) in edges.iter().enumerate() {
            if !e.reversed {
                out[u(fill[e.tail])] = i as i32;
                fill[e.tail] += 1;
            }
        }
    }
    let mut state = vec![0u8; n];
    let mut cursor = start[..n].to_vec();
    let mut stack: Vec<usize> = Vec::new();
    // The sources first, in the order of their first edge, then every node not yet reached.
    for k in 0..m + n {
        let root = if k < m { edges[k].tail } else { k - m };
        if state[root] != 0 || (k < m && fed[root] == 1) {
            continue;
        }
        stack.push(root);
        state[root] = 1;
        while let Some(&v) = stack.last() {
            if cursor[v] < start[v + 1] {
                let ei = u(out[u(cursor[v])]);
                cursor[v] += 1;
                let wn = edges[ei].head;
                if state[wn] == 1 {
                    edges[ei].reversed = true;
                } else if state[wn] == 0 {
                    state[wn] = 1;
                    stack.push(wn);
                }
            } else {
                state[v] = 2;
                stack.pop();
            }
        }
    }
}

pub(crate) fn rank(nodes: &mut [LNode], edges: &[LEdge], step: i32) {
    let n = nodes.len();
    let m = edges.len();
    let mut from = vec![0usize; m];
    let mut to = vec![0usize; m];
    let mut len = vec![0i32; m];
    let mut out_start = vec![0i32; n + 1];
    let mut in_start = vec![0i32; n + 1];
    for (i, e) in edges.iter().enumerate() {
        let a = if e.reversed { e.head } else { e.tail };
        let b = if e.reversed { e.tail } else { e.head };
        from[i] = a;
        to[i] = b;
        // Int32Array store of a double: ToInt32.
        len[i] = to_int32(jmax(1.0, e.minlen) * step as f64);
        out_start[a + 1] += 1;
        in_start[b + 1] += 1;
    }
    for i in 0..n {
        out_start[i + 1] += out_start[i];
        in_start[i + 1] += in_start[i];
    }
    let mut out_e = vec![0usize; m];
    let mut in_e = vec![0usize; m];
    {
        let mut of = out_start[..n].to_vec();
        let mut inf = in_start[..n].to_vec();
        for i in 0..m {
            out_e[u(of[from[i]])] = i;
            of[from[i]] += 1;
            in_e[u(inf[to[i]])] = i;
            inf[to[i]] += 1;
        }
    }

    let mut r = vec![0i32; n];
    for i in 0..n {
        if nodes[i].kind == START_PORT {
            r[i] = -step;
        }
    }
    let mut indeg = vec![0i32; n];
    for i in 0..n {
        indeg[i] = in_start[i + 1] - in_start[i];
    }
    let mut topo = vec![0usize; n];
    let mut count = 0;
    for i in 0..n {
        if indeg[i] == 0 {
            topo[count] = i;
            count += 1;
        }
    }
    let mut q = 0;
    while q < count {
        let v = topo[q];
        for k in u(out_start[v])..u(out_start[v + 1]) {
            let ei = out_e[k];
            let wn = to[ei];
            if r[v] + len[ei] > r[wn] {
                r[wn] = r[v] + len[ei];
            }
            indeg[wn] -= 1;
            if indeg[wn] == 0 {
                topo[count] = wn;
                count += 1;
            }
        }
        q += 1;
    }

    for _pass in 0..8 {
        let mut changed = false;
        for q in (0..count).rev() {
            let v = topo[q];
            let ins = in_start[v + 1] - in_start[v];
            let outs = out_start[v + 1] - out_start[v];
            if ins == 0 && outs == 0 {
                continue;
            }
            let mut lo = f64::NEG_INFINITY;
            let mut hi = f64::INFINITY;
            for k in u(in_start[v])..u(in_start[v + 1]) {
                let ei = in_e[k];
                lo = jmax(lo, (r[from[ei]] + len[ei]) as f64);
            }
            for k in u(out_start[v])..u(out_start[v + 1]) {
                let ei = out_e[k];
                hi = jmin(hi, (r[to[ei]] - len[ei]) as f64);
            }
            let mut next = r[v];
            if outs > ins && hi != f64::INFINITY {
                next = hi as i32;
            } else if ins > outs && lo != f64::NEG_INFINITY {
                next = lo as i32;
            }
            if next != r[v] {
                r[v] = next;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }

    let mut min = i64::MAX;
    let mut max = i64::MIN;
    let mut start_ports = false;
    for i in 0..n {
        let k = nodes[i].kind;
        if k == START_PORT {
            start_ports = true;
        }
        if k == START_PORT || k == END_PORT {
            continue;
        }
        let ri = r[i] as i64;
        if ri < min {
            min = ri;
        }
        if ri > max {
            max = ri;
        }
    }
    if min == i64::MAX {
        min = 0;
        max = 0;
    }
    for i in 0..n {
        if nodes[i].kind == START_PORT {
            r[i] = (min - step as i64) as i32;
        } else if nodes[i].kind == END_PORT {
            r[i] = (max + step as i64) as i32;
        }
    }
    if start_ports {
        min -= step as i64;
    }
    for i in 0..n {
        nodes[i].rank = (r[i] as i64 - min) as i32;
    }
}

/// ECMAScript ToInt32.
fn to_int32(v: f64) -> i32 {
    if !v.is_finite() {
        return 0;
    }
    let t = v.trunc();
    let m = t.rem_euclid(4294967296.0);
    (if m >= 2147483648.0 {
        m - 4294967296.0
    } else {
        m
    }) as i32
}

fn side_ends(
    g: &Graph,
    v: usize,
    side: usize,
    span: f64,
    kinds: &[u8],
    ids: &mut Vec<i32>,
    room: &mut Vec<f64>,
) -> f64 {
    let start = if side == 0 {
        &g.pred_start
    } else {
        &g.succ_start
    };
    let list = if side == 0 { &g.pred_e } else { &g.succ_e };
    // Left to right, ties by segment: the lists are in that order (`sort_neighbours`).
    for k in u(start[v])..u(start[v + 1]) {
        if kinds[u(list[k])] != HELD {
            ids.push(list[k]);
        }
    }
    if ids.len() < 2 {
        return 0.0;
    }
    let fill = |room: &mut Vec<f64>, share: &dyn Fn(bool, bool) -> f64| -> f64 {
        let mut total = 0.0;
        room.resize(ids.len(), 0.0);
        room[0] = 0.0;
        for k in 1..ids.len() {
            let same = kinds[u(ids[k])] == kinds[u(ids[k - 1])];
            room[k] = share(same && kinds[u(ids[k])] == LEAVES, same);
            total += room[k];
        }
        total
    };
    let mut total = fill(room, &|_, _| 1.0);
    if span / total < g.m.min_pitch {
        total = fill(room, &|leaves, _| if leaves { 0.5 } else { 1.0 });
    }
    if span / total < g.m.min_pitch {
        total = fill(room, &|_, same| if same { 0.0 } else { 1.0 });
    }
    if total == 0.0 {
        return 0.0;
    }
    let pitch = jmin(g.m.port_pitch, span / total);
    for k in 1..ids.len() {
        room[k] *= pitch;
    }
    total * pitch
}

/// Gives the edges that meet one side of a node places of their own along
/// it, and returns the sides with ends that may move, for `settle`.
fn spread(g: &mut Graph, nodes: &[LNode], efk: &[u8], etk: &[u8]) -> Vec<SideRun> {
    let mut sides = Vec::new();
    for v in 0..g.real {
        let span = jmin(nodes[v].span, g.w[v]);
        if span <= 0.0 || nodes[v].kind != NODE {
            continue;
        }
        for side in 0..2 {
            let mut ids = Vec::new();
            let mut room = Vec::new();
            let total = side_ends(
                g,
                v,
                side,
                span,
                if side == 0 { etk } else { efk },
                &mut ids,
                &mut room,
            );
            if ids.is_empty() {
                continue;
            }
            if total != 0.0 {
                let dx = if side == 0 { &mut g.etd } else { &mut g.efd };
                let mut at = -total / 2.0;
                for k in 0..ids.len() {
                    at += room[k];
                    dx[u(ids[k])] = at;
                }
            }
            if ids.len() == 1 {
                room.clear();
                room.push(0.0);
            }
            let (start, list) = if side == 0 {
                (&g.pred_start, &g.pred_e)
            } else {
                (&g.succ_start, &g.succ_e)
            };
            let all: Vec<i32> = (u(start[v])..u(start[v + 1])).map(|k| list[k]).collect();
            sides.push(SideRun {
                v,
                side,
                span,
                ids,
                room,
                all,
            });
        }
    }
    sides
}

fn follow(g: &Graph, empty: Option<&[u8]>, mut e: usize, side: usize) -> usize {
    let Some(empty) = empty else { return e };
    for _ in 0..100000 {
        let un = u(if side == 0 { g.ef[e] } else { g.et[e] });
        if g.kind[un] != DUMMY || empty[u(g.rank[un])] == 0 {
            break;
        }
        e = u(if side == 0 {
            g.pred_e[u(g.pred_start[un])]
        } else {
            g.succ_e[u(g.succ_start[un])]
        });
    }
    e
}

fn align_ports(g: &Graph, xs: &mut [f64], empty: Option<&[u8]>) {
    for (r, kind) in [(0usize, START_PORT), (g.max_rank, END_PORT)] {
        let s = u(g.layer_start[r]);
        let end = u(g.layer_start[r + 1]);
        let mut to: Vec<f64> = Vec::new();
        for i in s..end {
            let v = u(g.order[i]);
            let start = kind == START_PORT;
            let deg = if start {
                g.succ_start[v + 1] - g.succ_start[v]
            } else {
                g.pred_start[v + 1] - g.pred_start[v]
            };
            if g.kind[v] != kind || deg != 1 {
                break;
            }
            let e = follow(
                g,
                empty,
                u(if start {
                    g.succ_e[u(g.succ_start[v])]
                } else {
                    g.pred_e[u(g.pred_start[v])]
                }),
                if start { 1 } else { 0 },
            );
            let at = if start {
                xs[u(g.et[e])] + g.etd[e]
            } else {
                xs[u(g.ef[e])] + g.efd[e]
            };
            if let Some(&last) = to.last() {
                if at < last + TWIN {
                    break;
                }
            }
            to.push(at);
        }
        if to.is_empty() || to.len() != end - s {
            continue;
        }
        for i in s..end {
            xs[u(g.order[i])] = to[i - s];
        }
    }
}

fn free_ends(g: &Graph, efk: &[u8], etk: &[u8]) -> [Vec<i32>; 2] {
    let mut free = [vec![0i32; g.n], vec![0i32; g.n]];
    for e in 0..g.ef.len() {
        if etk[e] != HELD {
            free[0][u(g.et[e])] += 1;
        }
        if efk[e] != HELD {
            free[1][u(g.ef[e])] += 1;
        }
    }
    free
}

fn align_labels(
    g: &Graph,
    nodes: &[LNode],
    xs: &mut [f64],
    free: &[Vec<i32>; 2],
    opt: &LayeredOptions,
    empty: Option<&[u8]>,
) {
    let sep = opt.edge_sep;
    let (kind, rank) = (&g.kind, &g.rank);
    let placed = |v: usize| -> bool {
        kind[v] == LABEL || (kind[v] == DUMMY && !empty.is_some_and(|em| em[u(rank[v])] == 1))
    };
    let end = |xs: &[f64], e: usize, side: usize| -> (f64, f64) {
        let un = u(if side == 0 { g.ef[e] } else { g.et[e] });
        let x = if side == 0 {
            xs[un] + g.efd[e]
        } else {
            xs[un] + g.etd[e]
        };
        (
            x,
            if un < g.real && nodes[un].kind == NODE {
                free[1 - side][un] as f64
            } else {
                0.0
            },
        )
    };
    let room = |xs: &[f64], v: usize| -> (f64, f64) {
        let s = u(g.layer_start[u(rank[v])]);
        let i = s + u(g.pos[v]);
        let clear = |other: usize, reach: f64| {
            reach + g.w[v] / 2.0 + gap_between(kind[other], kind[v], opt.node_sep, sep)
        };
        (
            if i > s {
                let o = u(g.order[i - 1]);
                xs[o] + clear(o, g.right[o])
            } else {
                f64::NEG_INFINITY
            },
            if i + 1 < u(g.layer_start[u(rank[v]) + 1]) {
                let o = u(g.order[i + 1]);
                xs[o] - clear(o, g.left[o])
            } else {
                f64::INFINITY
            },
        )
    };
    let choose = |x: f64, up: (f64, f64), down: (f64, f64), lo: f64, hi: f64| -> f64 {
        let up_first = if up.1 != down.1 {
            up.1 < down.1
        } else {
            (up.0 - x).abs() <= (down.0 - x).abs()
        };
        let choices = if up_first {
            [up.0, down.0]
        } else {
            [down.0, up.0]
        };
        choices
            .iter()
            .copied()
            .find(|&c| c >= lo && c <= hi)
            .unwrap_or_else(|| jmax(lo, jmin(hi, choices[0])))
    };
    let mut done = vec![0u8; g.n];
    let mut chain: Vec<usize> = Vec::new();
    let first_pred = |v: usize| u(g.pred_e[u(g.pred_start[v])]);
    let first_succ = |v: usize| u(g.succ_e[u(g.succ_start[v])]);
    for r in 1..g.max_rank {
        for i in u(g.layer_start[r])..u(g.layer_start[r + 1]) {
            let oi = u(g.order[i]);
            if !placed(oi) || done[oi] != 0 {
                continue;
            }
            let mut top = oi;
            while is_dummy(kind[u(g.ef[first_pred(top)])]) {
                top = u(g.ef[first_pred(top)]);
            }
            let mut bottom = top;
            let mut lo = f64::NEG_INFINITY;
            let mut hi = f64::INFINITY;
            chain.clear();
            let mut d = top;
            while is_dummy(kind[d]) {
                bottom = d;
                if placed(d) {
                    done[d] = 1;
                    chain.push(d);
                    let (least, most) = room(xs, d);
                    if least > lo {
                        lo = least;
                    }
                    if most < hi {
                        hi = most;
                    }
                }
                d = u(g.et[first_succ(d)]);
            }
            if lo <= hi {
                let x = choose(
                    xs[chain[0]],
                    end(xs, first_pred(top), 0),
                    end(xs, first_succ(bottom), 1),
                    lo,
                    hi,
                );
                for &d in &chain {
                    xs[d] = x;
                }
                continue;
            }
            for &d in &chain {
                let (least, most) = room(xs, d);
                if least > most {
                    continue;
                }
                let up = end(xs, follow(g, empty, first_pred(d), 0), 0);
                let down = end(xs, follow(g, empty, first_succ(d), 1), 1);
                xs[d] = choose(xs[d], up, down, least, most);
            }
        }
    }
}

struct SideRun {
    v: usize,
    side: usize,
    span: f64,
    ids: Vec<i32>,
    room: Vec<f64>,
    all: Vec<i32>,
}

#[allow(clippy::too_many_arguments)]
fn settle(
    g: &mut Graph,
    nodes: &[LNode],
    xs: &[f64],
    efk: &[u8],
    etk: &[u8],
    free: &[Vec<i32>; 2],
    empty: Option<&[u8]>,
    sides: &[SideRun],
) {
    let mut pass = 0;
    let mut moved = true;
    while moved && pass < 6 {
        moved = false;
        for sr in sides {
            let (v, side, span) = (sr.v, sr.side, sr.span);
            let kinds = if side == 0 { etk } else { efk };
            let mut k = 0usize;
            let mut lo = -span / 2.0;
            for i in 0..=sr.all.len() {
                let held = i < sr.all.len() && kinds[u(sr.all[i])] == HELD;
                if i < sr.all.len() && !held {
                    continue;
                }
                let mut size = 0usize;
                let mut j = i as isize - 1;
                while j >= 0 && kinds[u(sr.all[j as usize])] != HELD {
                    size += 1;
                    j -= 1;
                }
                let hi = if held {
                    (if side == 0 { &g.etd } else { &g.efd })[u(sr.all[i])] - g.m.port_pitch
                } else {
                    span / 2.0
                };
                if size > 0 {
                    let mut sum: Vec<f64> = Vec::new();
                    let mut count: Vec<f64> = Vec::new();
                    let mut before = 0.0;
                    for j in 0..size {
                        if j > 0 {
                            before += sr.room[k + j];
                        }
                        let wv = wanted(
                            g,
                            nodes,
                            xs,
                            efk,
                            etk,
                            free,
                            empty,
                            u(sr.ids[k + j]),
                            side,
                            v,
                            span,
                            pass > 0,
                        );
                        sum.push(wv - before);
                        count.push(1.0);
                        let mut together = j > 0 && sr.room[k + j] == 0.0;
                        while sum.len() > 1
                            && (together
                                || sum[sum.len() - 2] / count[count.len() - 2]
                                    > sum[sum.len() - 1] / count[count.len() - 1])
                        {
                            together = false;
                            let top = sum.pop().unwrap();
                            let pooled = count.pop().unwrap();
                            let l = sum.len();
                            sum[l - 1] += top;
                            count[l - 1] += pooled;
                        }
                    }
                    let total = before;
                    let mut j = 0usize;
                    before = 0.0;
                    let dx = if side == 0 { &mut g.etd } else { &mut g.efd };
                    for b in 0..sum.len() {
                        let level = if hi - total < lo {
                            (lo + hi - total) / 2.0
                        } else {
                            jmax(lo, jmin(hi - total, sum[b] / count[b]))
                        };
                        let mut c = 0.0;
                        while c < count[b] {
                            if j > 0 {
                                before += sr.room[k + j];
                            }
                            let id = u(sr.ids[k + j]);
                            if (dx[id] - level - before).abs() > 0.01 {
                                moved = true;
                            }
                            dx[id] = level + before;
                            c += 1.0;
                            j += 1;
                        }
                    }
                    k += size;
                }
                if held {
                    lo = (if side == 0 { &g.etd } else { &g.efd })[u(sr.all[i])] + g.m.port_pitch;
                }
            }
        }
        pass += 1;
    }
}

#[allow(clippy::too_many_arguments)]
fn wanted(
    g: &Graph,
    nodes: &[LNode],
    xs: &[f64],
    efk: &[u8],
    etk: &[u8],
    free: &[Vec<i32>; 2],
    empty: Option<&[u8]>,
    e: usize,
    side: usize,
    v: usize,
    span: f64,
    again: bool,
) -> f64 {
    if free[side][v] < 2 {
        return 0.0;
    }
    let e = follow(g, empty, e, side);
    let un = u(if side == 0 { g.ef[e] } else { g.et[e] });
    let point = if side == 0 {
        xs[un] + g.efd[e]
    } else {
        xs[un] + g.etd[e]
    };
    if again && (point - xs[v]).abs() <= span / 2.0 + IN_LINE {
        return jmax(-span / 2.0, jmin(span / 2.0, point - xs[v]));
    }
    let mut middle = point;
    let mut width = 0.0;
    if un < g.real
        && nodes[un].kind == NODE
        && (if side == 0 { efk } else { etk })[e] != HELD
        && free[1 - side][un] >= 2
    {
        width = jmax(0.0, jmin(nodes[un].span, g.w[un]));
        if width > 0.0 {
            middle = xs[un];
        }
    }
    let lo = jmax(xs[v] - span / 2.0, middle - width / 2.0);
    let hi = jmin(xs[v] + span / 2.0, middle + width / 2.0);
    if lo > hi + IN_LINE {
        let lean = jmax(0.0, span / 2.0 - g.m.lean_clear);
        return jmax(-lean, jmin(lean, point - xs[v]));
    }
    let place = (xs[v] * width + middle * span) / (width + span);
    jmax(lo, jmin(hi, place)) - xs[v]
}

/// The room a node, bend or port takes across the flow from its middle
/// towards `side` (-1 left, 1 right), with its share of the gap beside it.
fn half_room(g: &Graph, opt: &LayeredOptions, v: usize, side: f64) -> f64 {
    let sep = if g.kind[v] == NODE {
        opt.node_sep
    } else {
        opt.edge_sep
    };
    (if side < 0.0 { g.left[v] } else { g.right[v] }) + sep / 2.0
}

fn snap(g: &Graph, xs: &mut [f64], empty: Option<&[u8]>, opt: &LayeredOptions) {
    let n = g.n;
    let passed = |un: usize| empty.is_some_and(|em| g.kind[un] == DUMMY && em[u(g.rank[un])] == 1);
    let mut a: Vec<usize> = Vec::new();
    let mut b: Vec<usize> = Vec::new();
    let mut da: Vec<f64> = Vec::new();
    let mut db: Vec<f64> = Vec::new();
    for e in 0..g.ef.len() {
        if passed(u(g.ef[e])) {
            continue;
        }
        let f = follow(g, empty, e, 1);
        a.push(u(g.ef[e]));
        b.push(u(g.et[f]));
        da.push(g.efd[e]);
        db.push(g.etd[f]);
    }
    let off = |xs: &[f64], k: usize| xs[b[k]] + db[k] - xs[a[k]] - da[k];
    let mut block: Vec<usize> = (0..n).collect();
    let mut members: Vec<Vec<usize>> = (0..n).map(|i| vec![i]).collect();
    fn join(block: &mut [usize], members: &mut [Vec<usize>], x: usize, y: usize) {
        let mut keep = block[x];
        let mut drop = block[y];
        if keep == drop {
            return;
        }
        if members[keep].len() < members[drop].len() {
            std::mem::swap(&mut keep, &mut drop);
        }
        let moved = std::mem::take(&mut members[drop]);
        for &v in &moved {
            block[v] = keep;
        }
        members[keep].extend_from_slice(&moved);
    }
    let mut near: Vec<usize> = Vec::new();
    for k in 0..a.len() {
        let d = off(xs, k).abs();
        if d < 0.01 {
            join(&mut block, &mut members, a[k], b[k]);
        } else if d <= g.m.bend_snap {
            near.push(k);
        }
    }
    if near.is_empty() {
        return;
    }
    {
        let xs: &[f64] = xs;
        near.sort_by(|&x, &y| {
            js_order(or(off(xs, x).abs() - off(xs, y).abs(), x as f64 - y as f64))
        });
    }
    // Whether node `v` keeps its room from its neighbour `w` on `side` once
    // it has moved by `shift` (`roomTo`).
    let room_to =
        |xs: &[f64], block: &[usize], id: usize, v: usize, w: usize, side: f64, shift: f64| {
            if block[w] == id {
                return true;
            }
            let gap = half_room(g, opt, v, side) + half_room(g, opt, w, -side);
            #[allow(clippy::neg_cmp_op_on_partial_ord)] // NaN must count as clear
            let clear = !(side * (xs[w] - xs[v] - shift) < gap - 0.01);
            clear
        };
    let free =
        |xs: &[f64], block: &[usize], members: &[Vec<usize>], id: usize, shift: f64| -> bool {
            members[id].iter().all(|&v| {
                let s = u(g.layer_start[u(g.rank[v])]);
                let end = u(g.layer_start[u(g.rank[v]) + 1]);
                let i = s + u(g.pos[v]);
                (i == s || room_to(xs, block, id, v, u(g.order[i - 1]), -1.0, shift))
                    && (i + 1 == end || room_to(xs, block, id, v, u(g.order[i + 1]), 1.0, shift))
            })
        };
    for k in near {
        let d = off(xs, k);
        if d.abs() < 0.01 {
            join(&mut block, &mut members, a[k], b[k]);
            continue;
        }
        if d.abs() > g.m.bend_snap || block[a[k]] == block[b[k]] {
            continue;
        }
        let upper = block[a[k]];
        let lower = block[b[k]];
        let first = if members[upper].len() <= members[lower].len() {
            upper
        } else {
            lower
        };
        for id in [first, if first == upper { lower } else { upper }] {
            let shift = if id == upper { d } else { -d };
            if d.abs() > g.m.snap && !members[id].iter().all(|&v| g.kind[v] == DUMMY) {
                continue;
            }
            if !free(xs, &block, &members, id, shift) {
                continue;
            }
            for &v in &members[id] {
                xs[v] += shift;
            }
            join(&mut block, &mut members, a[k], b[k]);
            break;
        }
    }
}

fn empty_ranks(g: &Graph) -> Option<Vec<u8>> {
    let mut empty = vec![0u8; g.max_rank + 1];
    let mut any = false;
    for r in 1..g.max_rank {
        let mut only = g.layer_start[r + 1] > g.layer_start[r];
        let mut i = g.layer_start[r];
        while only && i < g.layer_start[r + 1] {
            if g.kind[u(g.order[u(i)])] != DUMMY {
                only = false;
            }
            i += 1;
        }
        if only {
            empty[r] = 1;
            any = true;
        }
    }
    any.then_some(empty)
}

fn assign_tracks(
    pieces: &mut Pieces,
    track_count: &mut [i32],
    curved: bool,
    room: &[f64],
    tall: &mut [f64],
    m: &LayoutMetrics,
) {
    let total = pieces.from.len();
    // byRank: a JS Map keeps insertion order.
    let mut by_rank: Vec<(i32, Vec<usize>)> = Vec::new();
    let mut slot: crate::grid::hash::HashMap<i32, usize> = crate::grid::hash::HashMap::default();
    for k in 0..total {
        pieces.track.push(-1);
        pieces.levels.push(0);
        // A piece of an edge with a port runs straight only when it is (#1541).
        let limit = if pieces.port[k] != 0 { 1e-9 } else { IN_LINE };
        if (pieces.from[k] - pieces.to[k]).abs() < limit {
            continue;
        }
        let r = pieces.rank[k];
        match slot.get(&r) {
            Some(&i) => by_rank[i].1.push(k),
            None => {
                slot.insert(r, by_rank.len());
                by_rank.push((r, vec![k]));
            }
        }
    }
    if by_rank.is_empty() {
        return;
    }
    let lo_v: Vec<f64> = (0..total)
        .map(|k| jmin(pieces.from[k], pieces.to[k]))
        .collect();
    let hi_v: Vec<f64> = (0..total)
        .map(|k| jmax(pieces.from[k], pieces.to[k]))
        .collect();
    let from = pieces.from.clone();
    let to = pieces.to.clone();
    let wide = pieces.wide.clone();
    let port = pieces.port.clone();
    let ctx = TrackCtx {
        from: &from,
        to: &to,
        lo: &lo_v,
        hi: &hi_v,
        port: &port,
        half: m.track_pitch / 2.0,
    };

    let mut line_a = [0f64; 2 * SAMPLES + 2];
    let mut line_b = [0f64; 2 * SAMPLES + 2];

    for (r, all) in by_rank {
        let ru = u(r);
        if !curved {
            let mut all = all;
            track_count[ru] = ctx.lay(&mut all, pieces, curved);
            continue;
        }
        if all.len() > MAX_WEIGHED {
            continue;
        }
        let mut far: Vec<usize> = all.iter().copied().filter(|&k| wide[k] == 1).collect();
        ctx.lay(&mut far, pieces, curved);
        // A JS Set keeps insertion order; only membership matters here.
        let mut level: Vec<bool> = vec![false; total];
        let mut level_size = 0usize;
        for &k in &far {
            if pieces.levels[k] > 1 && !level[k] {
                level[k] = true;
                level_size += 1;
            }
        }
        let pairs = ctx.near_pairs(&all);
        let mut p = 0;
        while p < pairs.len() {
            let a = all[pairs[p]];
            let b = all[pairs[p + 1]];
            p += 2;
            if (level[a] && level[b]) || !ctx.clash(a, b) || (from[a] < to[a]) != (from[b] < to[b])
            {
                continue;
            }
            let limit = if wide[a] == 1 || wide[b] == 1 {
                m.level_clear
            } else {
                m.level_touch
            };
            if ctx.near(
                a,
                b,
                room[ru],
                limit,
                m.level_lead,
                &mut line_a,
                &mut line_b,
            ) {
                for x in [a, b] {
                    if !level[x] {
                        level[x] = true;
                        level_size += 1;
                    }
                }
            }
        }
        for &k in &far {
            pieces.track[k] = -1;
            pieces.levels[k] = 0;
        }
        if level_size == 0 {
            continue;
        }
        let mut crossing = 0;
        let mut alongside = 0;
        let mut beside = vec![false; total];
        let mut p = 0;
        while p < pairs.len() {
            let a = all[pairs[p]];
            let b = all[pairs[p + 1]];
            p += 2;
            if level[a] && level[b] {
                if !ctx.overlap(a, b) {
                    continue;
                }
                if (from[a] < to[a]) != (from[b] < to[b]) {
                    crossing += 1;
                } else if !ctx.mates(a, b) {
                    alongside += 1;
                }
            } else if (level[a] || level[b]) && ctx.meet(a, b) {
                beside[a] = true;
                beside[b] = true;
            }
        }
        if crossing > alongside {
            for &k in &all {
                if (hi_v[k] - lo_v[k]) * CROSSED_SLOPE > tall[ru] {
                    tall[ru] = (hi_v[k] - lo_v[k]) * CROSSED_SLOPE;
                }
            }
            continue;
        }
        let mut members: Vec<usize> = all
            .iter()
            .copied()
            .filter(|&k| level[k] || (wide[k] != 1 && beside[k]))
            .collect();
        ctx.lay(&mut members, pieces, curved);
        let mut most = 0;
        for &k in &members {
            if pieces.levels[k] > most {
                most = pieces.levels[k];
            }
        }
        track_count[ru] = most;
    }
}

struct TrackCtx<'a> {
    from: &'a [f64],
    to: &'a [f64],
    lo: &'a [f64],
    hi: &'a [f64],
    /// 1 for a piece of an edge with a port (D794).
    port: &'a [u8],
    /// Half a track pitch: how near a port's piece may come to another.
    half: f64,
}

impl TrackCtx<'_> {
    /// Whether `x`, an end of piece `o`, lies within piece `k`.
    fn within(&self, x: f64, k: usize, o: usize) -> i32 {
        let d = if self.port[k] != 0 || self.port[o] != 0 {
            self.half
        } else {
            IN_LINE
        };
        (x >= self.lo[k] - d && x <= self.hi[k] + d) as i32
    }
    fn mates(&self, a: usize, b: usize) -> bool {
        (self.from[a] - self.from[b]).abs() < IN_LINE || (self.to[a] - self.to[b]).abs() < IN_LINE
    }
    fn overlap(&self, a: usize, b: usize) -> bool {
        let d = if self.port[a] != 0 || self.port[b] != 0 {
            self.half
        } else {
            -IN_LINE
        };
        self.lo[a] < self.hi[b] + d && self.lo[b] < self.hi[a] + d
    }
    fn clash(&self, a: usize, b: usize) -> bool {
        self.overlap(a, b) && !self.mates(a, b)
    }
    fn meet(&self, a: usize, b: usize) -> bool {
        self.overlap(a, b)
            || self.within(self.to[a], b, a)
                + self.within(self.from[b], a, b)
                + self.within(self.to[b], a, b)
                + self.within(self.from[a], b, a)
                > 0
    }
    fn crossings(&self, a: usize, b: usize) -> i32 {
        self.within(self.to[a], b, a) + self.within(self.from[b], a, b)
    }
    fn near_pairs(&self, list: &[usize]) -> Vec<usize> {
        let mut by_lo: Vec<usize> = (0..list.len()).collect();
        by_lo.sort_by(|&a, &b| js_order(self.lo[list[a]] - self.lo[list[b]]));
        let mut pairs = Vec::new();
        for x in 0..by_lo.len() {
            let i = by_lo[x];
            let reach = self.hi[list[i]] + jmax(4.0 * IN_LINE, self.half);
            let mut y = x + 1;
            while y < by_lo.len() && self.lo[list[by_lo[y]]] <= reach {
                let j = by_lo[y];
                pairs.push(i.min(j));
                pairs.push(i.max(j));
                y += 1;
            }
        }
        pairs
    }

    fn lay(&self, list: &mut [usize], pieces: &mut Pieces, curved: bool) -> i32 {
        let (lo, hi) = (self.lo, self.hi);
        list.sort_by(|&a, &b| {
            js_order(or(
                or(hi[b] - lo[b] - (hi[a] - lo[a]), lo[a] - lo[b]),
                a as f64 - b as f64,
            ))
        });
        let list: &[usize] = list;
        let count = list.len();
        let mut above: Vec<Vec<usize>> = Vec::new();
        let mut group: Vec<usize> = (0..count).collect();
        fn find(group: &mut [usize], mut i: usize) -> usize {
            while group[i] != i {
                group[i] = group[group[i]];
                i = group[i];
            }
            i
        }
        let weighed = count <= MAX_WEIGHED;
        let pairs = if weighed {
            self.near_pairs(list)
        } else {
            Vec::new()
        };
        let mut clashes: Vec<Vec<usize>> = if weighed {
            vec![Vec::new(); count]
        } else {
            Vec::new()
        };
        let mut p = 0;
        while p < pairs.len() {
            let (i, j) = (pairs[p], pairs[p + 1]);
            p += 2;
            if !self.clash(list[i], list[j]) {
                continue;
            }
            clashes[i].push(j);
            clashes[j].push(i);
        }
        let mut sequence: Vec<usize> = (0..count).collect();
        if weighed {
            let mut waiting = vec![0i32; count];
            let mut after: Vec<Vec<usize>> = vec![Vec::new(); count];
            above = vec![Vec::new(); count];
            let mut p = 0;
            while p < pairs.len() {
                let (i, j) = (pairs[p], pairs[p + 1]);
                p += 2;
                let a = list[i];
                let b = list[j];
                if !self.meet(a, b) {
                    continue;
                }
                let fi = find(&mut group, i);
                let fj = find(&mut group, j);
                group[fi] = fj;
                let ab = self.crossings(a, b);
                let ba = self.crossings(b, a);
                if ab == ba {
                    continue;
                }
                let first = if ab < ba { i } else { j };
                let second = if ab < ba { j } else { i };
                above[second].push(first);
                after[first].push(second);
                waiting[second] += 1;
            }
            let mut placed = vec![0u8; count];
            sequence = Vec::with_capacity(count);
            for _ in 0..count {
                let mut pick: isize = -1;
                for i in 0..count {
                    if placed[i] != 0 {
                        continue;
                    }
                    if pick < 0 || waiting[i] < waiting[pick as usize] {
                        pick = i as isize;
                    }
                    if waiting[i] == 0 {
                        break;
                    }
                }
                let pick = pick as usize;
                placed[pick] = 1;
                sequence.push(pick);
                for &j in &after[pick] {
                    waiting[j] -= 1;
                }
            }
        }
        let mut taken: crate::grid::hash::HashSet<i32> = crate::grid::hash::HashSet::default();
        let mut on_track: Vec<Vec<usize>> = Vec::new();
        let mut rows = 0;
        for &at in &sequence {
            let k = list[at];
            let mut t = 0i32;
            if let Some(ab) = above.get(at) {
                for &i in ab {
                    if pieces.track[list[i]] >= t {
                        t = pieces.track[list[i]] + 1;
                    }
                }
            }
            if weighed {
                taken.clear();
                for &i in &clashes[at] {
                    taken.insert(pieces.track[list[i]]);
                }
                while taken.contains(&t) {
                    t += 1;
                }
            } else {
                while on_track
                    .get(t as usize)
                    .is_some_and(|row| row.iter().any(|&o| self.clash(k, o)))
                {
                    t += 1;
                }
                while on_track.len() <= t as usize {
                    on_track.push(Vec::new());
                }
                on_track[t as usize].push(k);
            }
            pieces.track[k] = t;
            if t >= rows {
                rows = t + 1;
            }
        }
        let mut first = vec![rows; count];
        let mut last = vec![-1i32; count];
        for i in 0..count {
            let root = find(&mut group, i);
            first[root] = first[root].min(pieces.track[list[i]]);
            last[root] = last[root].max(pieces.track[list[i]]);
        }
        for i in 0..count {
            let root = find(&mut group, i);
            pieces.levels[list[i]] = last[root] - first[root] + 1;
            if curved {
                pieces.track[list[i]] -= first[root];
            }
        }
        rows
    }

    fn sample(&self, k: usize, h: f64, out: &mut [f64]) {
        let (from, to) = (self.from, self.to);
        let c = ease(to[k] - from[k], h);
        for i in 0..=SAMPLES {
            let t = i as f64 / SAMPLES as f64;
            let uu = 1.0 - t;
            out[2 * i] = from[k] + (to[k] - from[k]) * t * t * (3.0 - 2.0 * t);
            out[2 * i + 1] = h * (3.0 * c * t * uu * uu + 3.0 * (1.0 - c) * t * t * uu + t * t * t);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn near(
        &self,
        a: usize,
        b: usize,
        height: f64,
        limit: f64,
        lead: f64,
        la: &mut [f64],
        lb: &mut [f64],
    ) -> bool {
        let h = jmax(height / 2.0, height - 2.0 * lead);
        self.sample(a, h, la);
        self.sample(b, h, lb);
        reaches(la, lb, limit) || reaches(lb, la, limit)
    }
}

fn reaches(points: &[f64], line: &[f64], limit: f64) -> bool {
    let bound = limit * limit * (1.0 + 1e-9);
    for i in 0..=SAMPLES {
        let px = points[2 * i];
        let py = points[2 * i + 1];
        for j in 0..SAMPLES {
            let dx = line[2 * j + 2] - line[2 * j];
            let dy = line[2 * j + 3] - line[2 * j + 1];
            let t = jmax(
                0.0,
                jmin(
                    1.0,
                    ((px - line[2 * j]) * dx + (py - line[2 * j + 1]) * dy)
                        / or(dx * dx + dy * dy, 1.0),
                ),
            );
            let ex = px - line[2 * j] - t * dx;
            let ey = py - line[2 * j + 1] - t * dy;
            if ex * ex + ey * ey < bound && hypot(ex, ey) < limit {
                return true;
            }
        }
    }
    false
}

fn straighten(
    g: &Graph,
    xs: &mut [f64],
    empty: &[u8],
    first_dummy: &[i32],
    span: &[i32],
    sep: f64,
    on_line: &mut [u8],
) {
    let len = xs.len();
    let mut want = vec![0f64; len];
    let mut from = vec![0f64; len];
    let mut to = vec![0f64; len];
    for ei in 0..first_dummy.len() {
        let d0 = first_dummy[ei];
        if d0 < 0 {
            continue;
        }
        let d0 = u(d0);
        let end = d0 + span[ei] as usize - 1;
        let base = u(g.rank[d0]);
        let mut d = d0;
        while d < end {
            if empty[base + d - d0] == 0 {
                d += 1;
                continue;
            }
            let mut last = d;
            while last + 1 < end && empty[base + last + 1 - d0] != 0 {
                last += 1;
            }
            let above = u(g.pred_e[u(g.pred_start[d])]);
            let below = u(g.succ_e[u(g.succ_start[last])]);
            let x0 = xs[u(g.ef[above])] + g.efd[above];
            let x1 = xs[u(g.et[below])] + g.etd[below];
            let steps = (last - d + 2) as f64;
            for k in d..=last {
                want[k] = x0 + ((x1 - x0) * (k - d + 1) as f64) / steps;
                from[k] = x0;
                to[k] = x1;
            }
            d = last + 1;
        }
    }
    let mut twins: Vec<usize> = Vec::new();
    for r in 1..g.max_rank {
        if empty[r] == 0 {
            continue;
        }
        let s = u(g.layer_start[r]);
        let end = u(g.layer_start[r + 1]);
        let mut row: Vec<usize> = g.order[s..end].iter().map(|&v| u(v)).collect();
        row.sort_by(|&a, &b| {
            js_order(or(
                or(from[a] - from[b], to[a] - to[b]),
                a as f64 - b as f64,
            ))
        });
        let mut i = 0;
        while i < row.len() {
            twins.clear();
            let mut j = i;
            while j < row.len()
                && (from[row[j]] - from[row[i]]).abs() < TWIN
                && (to[row[j]] - to[row[i]]).abs() < TWIN
            {
                twins.push(row[j]);
                j += 1;
            }
            twins.sort_by(|&a, &b| g.pos[a].cmp(&g.pos[b]));
            let tl = twins.len();
            for k in 0..tl {
                let d = twins[k];
                xs[d] = want[d] + (k as f64 - (tl as f64 - 1.0) / 2.0) * sep;
                if tl == 1 || sep == 0.0 {
                    on_line[d] = 1;
                }
            }
            i = j;
        }
    }
}

fn past_labels(
    g: &Graph,
    xs: &mut [f64],
    first_dummy: &[i32],
    span: &[i32],
    clear: f64,
    on_line: &mut [u8],
) {
    let mut labelled = vec![0u8; g.max_rank + 1];
    let mut any = false;
    for r in 1..g.max_rank {
        let mut labels = false;
        let mut others = false;
        for i in u(g.layer_start[r])..u(g.layer_start[r + 1]) {
            let k = g.kind[u(g.order[i])];
            if k == LABEL {
                labels = true;
            } else if k != DUMMY {
                others = true;
            }
        }
        if labels && !others {
            labelled[r] = 1;
            any = true;
        }
    }
    if !any {
        return;
    }
    for ei in 0..first_dummy.len() {
        let d0 = first_dummy[ei];
        if d0 < 0 {
            continue;
        }
        let d0 = u(d0);
        let end = d0 + span[ei] as usize - 1;
        for d in d0..end {
            if g.kind[d] != DUMMY || labelled[u(g.rank[d])] == 0 {
                continue;
            }
            let mut first = d;
            let mut last = d;
            while first > d0 && on_line[first - 1] != 0 {
                first -= 1;
            }
            while last + 1 < end && on_line[last + 1] != 0 {
                last += 1;
            }
            let above = u(g.pred_e[u(g.pred_start[first])]);
            let below = u(g.succ_e[u(g.succ_start[last])]);
            let from = xs[u(g.ef[above])] + g.efd[above];
            let to = xs[u(g.et[below])] + g.etd[below];
            let lo = jmin(from, to) - clear;
            let hi = jmax(from, to) + clear;
            let mut free = true;
            let r = u(g.rank[d]);
            let mut i = u(g.layer_start[r]);
            while free && i < u(g.layer_start[r + 1]) {
                let label = u(g.order[i]);
                if g.kind[label] == LABEL
                    && xs[label] + g.w[label] / 2.0 > lo
                    && xs[label] - g.w[label] / 2.0 < hi
                {
                    free = false;
                }
                i += 1;
            }
            if !free {
                continue;
            }
            on_line[d] = 1;
            let steps = (last - first + 2) as f64;
            for k in first..=last {
                xs[k] = from + ((to - from) * (k - first + 1) as f64) / steps;
            }
        }
    }
}

struct Topo {
    layer_start: Vec<i32>,
    pred_start: Vec<i32>,
    pred_e: Vec<i32>,
    succ_start: Vec<i32>,
    succ_e: Vec<i32>,
    et: Vec<i32>,
    efd: Vec<f64>,
    grp: Option<Vec<i32>>,
    group_parent: Option<Vec<i32>>,
}

/// Returns (final crossings, crossings before grouping or reordering).
fn reduce_crossings(g: &mut Graph, nodes: &[LNode]) -> (i64, i64) {
    let n = g.n;
    let real = g.real;
    let max_rank = g.max_rank;
    let mut widest = 0;
    for r in 0..=max_rank {
        widest = widest.max(u(g.layer_start[r + 1] - g.layer_start[r]));
    }
    if widest < 2 {
        return (0, 0);
    }
    let seg_count = g.ef.len();
    let offsets = g.offsets;
    let mut place: Option<Vec<i32>> = offsets.then(|| vec![0i32; seg_count]);
    let mut place_in = vec![0i32; if offsets { seg_count } else { 0 }];
    let mut places = vec![0i32; if offsets { n } else { 0 }];
    let mut leaving = g.succ_e.clone();
    let mut mixed = vec![0u8; if offsets { n } else { 0 }];
    if offsets {
        let mut arriving = g.pred_e.clone();
        let by_offset = |list: &mut [i32], from: usize, to: usize, dx: &[f64]| -> bool {
            for k in from + 1..to {
                if dx[u(list[k])] == dx[u(list[from])] {
                    continue;
                }
                list[from..to].sort_by(|&a, &b| js_order(dx[u(a)] - dx[u(b)]));
                return true;
            }
            false
        };
        for v in 0..n {
            places[v] = 1;
            let (ps, pe) = (u(g.pred_start[v]), u(g.pred_start[v + 1]));
            if by_offset(&mut arriving, ps, pe, &g.etd) {
                for k in ps + 1..pe {
                    if g.etd[u(arriving[k])] != g.etd[u(arriving[k - 1])] {
                        places[v] += 1;
                    }
                    place_in[u(arriving[k])] = places[v] - 1;
                }
            }
            if by_offset(
                &mut leaving,
                u(g.succ_start[v]),
                u(g.succ_start[v + 1]),
                &g.efd,
            ) {
                mixed[v] = 1;
            }
        }
    }
    let mut size = 1usize;
    while size < (if offsets { widest + seg_count } else { widest }) {
        size <<= 1;
    }
    let mut tree = vec![0i32; 2 * size];
    let mut targets = vec![0i32; seg_count];
    // Read-only views of the graph, so the closures below need no borrow of `g`.
    let topo = Topo {
        layer_start: g.layer_start.clone(),
        pred_start: g.pred_start.clone(),
        pred_e: g.pred_e.clone(),
        succ_start: g.succ_start.clone(),
        succ_e: g.succ_e.clone(),
        et: g.et.clone(),
        efd: g.efd.clone(),
        grp: g.grp.clone(),
        group_parent: g.group_parent.clone(),
    };
    let tg = &topo;

    let count = |order: &[i32],
                 pos: &[i32],
                 place: &mut Option<Vec<i32>>,
                 tree: &mut [i32],
                 targets: &mut [i32]|
     -> i64 {
        let mut total: i64 = 0;
        let ls = &tg.layer_start;
        for r in 0..max_rank {
            let mut south_len = u(ls[r + 2] - ls[r + 1]);
            if let Some(place) = place.as_mut() {
                let mut next = 0i32;
                for i in u(ls[r + 1])..u(ls[r + 2]) {
                    let v = u(order[i]);
                    for k in u(tg.pred_start[v])..u(tg.pred_start[v + 1]) {
                        let pe = u(tg.pred_e[k]);
                        place[pe] = next + place_in[pe];
                    }
                    next += places[v];
                }
                south_len = u(next);
            }
            if south_len < 2 {
                continue;
            }
            let mut t = 0usize;
            for i in u(ls[r])..u(ls[r + 1]) {
                let v = u(order[i]);
                let from = u(tg.succ_start[v]);
                let to = u(tg.succ_start[v + 1]);
                let t0 = t;
                for k in from..to {
                    targets[t] = match place.as_ref() {
                        Some(place) => place[u(leaving[k])],
                        None => pos[u(tg.et[u(tg.succ_e[k])])],
                    };
                    t += 1;
                }
                let d = t - t0;
                if d < 2 {
                    continue;
                }
                if place.is_some() && mixed[v] != 0 {
                    for a in t0 + 1..t {
                        let item = targets[a];
                        let dx = tg.efd[u(leaving[from + a - t0])];
                        let mut b = a as isize - 1;
                        while b >= t0 as isize
                            && tg.efd[u(leaving[from + b as usize - t0])] == dx
                            && targets[b as usize] > item
                        {
                            targets[(b + 1) as usize] = targets[b as usize];
                            b -= 1;
                        }
                        targets[(b + 1) as usize] = item;
                    }
                } else if d <= 12 {
                    for a in t0 + 1..t {
                        let item = targets[a];
                        let mut b = a as isize - 1;
                        while b >= t0 as isize && targets[b as usize] > item {
                            targets[(b + 1) as usize] = targets[b as usize];
                            b -= 1;
                        }
                        targets[(b + 1) as usize] = item;
                    }
                } else {
                    targets[t0..t].sort_unstable();
                }
            }
            if t < 2 {
                continue;
            }
            let mut leaves = 1usize;
            while leaves < south_len {
                leaves <<= 1;
            }
            tree[..2 * leaves].fill(0);
            for k in 0..t {
                let mut i = u(targets[k]) + leaves;
                tree[i] += 1;
                while i > 1 {
                    if (i & 1) == 0 {
                        total += tree[i + 1] as i64;
                    }
                    i >>= 1;
                    tree[i] += 1;
                }
            }
        }
        total
    };

    let declared = count(&g.order, &g.pos, &mut place, &mut tree, &mut targets);
    let mut bary = vec![0f64; n];
    let mut moving = vec![0i32; widest];
    let mut spare = vec![0i32; widest];

    let groups = tg.group_parent.as_ref().map_or(0, |p| p.len());
    let mut depth = vec![0i32; groups];
    if let Some(gp) = tg.group_parent.as_ref() {
        for gr in 0..groups {
            let mut p = gr as i32;
            while p >= 0 {
                depth[gr] += 1;
                p = gp[u(p)];
            }
        }
    }
    let mut group_sum = vec![0f64; groups];
    let mut group_count = vec![0i32; groups];
    let mut group_first = vec![0i32; groups];
    let arrange = |order: &mut [i32],
                   pos: &mut [i32],
                   group_sum: &mut [f64],
                   group_count: &mut [i32],
                   group_first: &mut [i32],
                   r: usize,
                   key: &[f64]| {
        let grp = tg.grp.as_ref().unwrap();
        let gp = tg.group_parent.as_ref().unwrap();
        let s = u(tg.layer_start[r]);
        let e = u(tg.layer_start[r + 1]);
        for i in s..e {
            let mut gr = grp[u(order[i])];
            while gr >= 0 {
                group_sum[u(gr)] = 0.0;
                group_count[u(gr)] = 0;
                gr = gp[u(gr)];
            }
        }
        for i in s..e {
            let v = u(order[i]);
            let mut gr = grp[v];
            while gr >= 0 {
                if group_count[u(gr)] == 0 {
                    group_first[u(gr)] = i as i32;
                }
                group_sum[u(gr)] += key[v];
                group_count[u(gr)] += 1;
                gr = gp[u(gr)];
            }
        }
        let gs: &[f64] = group_sum;
        let gc: &[i32] = group_count;
        let gf: &[i32] = group_first;
        let pos_r: &[i32] = pos;
        let value = |item: usize| -> f64 {
            if item >= n {
                gs[item - n] / gc[item - n] as f64
            } else {
                key[item]
            }
        };
        let first = |item: usize| -> f64 {
            if item >= n {
                gf[item - n] as f64
            } else {
                (s as i32 + pos_r[item]) as f64
            }
        };
        let compare = |a: i32, b: i32| -> f64 {
            let mut ia = u(a);
            let mut ib = u(b);
            let mut ca = grp[u(a)];
            let mut cb = grp[u(b)];
            let mut da = if ca < 0 { 0 } else { depth[u(ca)] };
            let mut db = if cb < 0 { 0 } else { depth[u(cb)] };
            while da > db {
                ia = n + u(ca);
                ca = gp[u(ca)];
                da -= 1;
            }
            while db > da {
                ib = n + u(cb);
                cb = gp[u(cb)];
                db -= 1;
            }
            while ca != cb {
                ia = n + u(ca);
                ca = gp[u(ca)];
                ib = n + u(cb);
                cb = gp[u(cb)];
            }
            or(value(ia) - value(ib), first(ia) - first(ib))
        };
        let mut row: Vec<i32> = order[s..e].to_vec();
        js_sort(&mut row, compare);
        order[s..e].copy_from_slice(&row);
        for i in s..e {
            pos[u(order[i])] = (i - s) as i32;
        }
    };
    let has_grp = g.grp.is_some();
    if has_grp {
        let mut at = vec![0f64; n];
        for r in 0..=max_rank {
            for i in u(g.layer_start[r])..u(g.layer_start[r + 1]) {
                at[u(g.order[i])] = (i as i32 - g.layer_start[r]) as f64;
            }
            arrange(
                &mut g.order,
                &mut g.pos,
                &mut group_sum,
                &mut group_count,
                &mut group_first,
                r,
                &at,
            );
        }
    }
    let mut best = if has_grp {
        count(&g.order, &g.pos, &mut place, &mut tree, &mut targets)
    } else {
        declared
    };
    if best == 0 {
        return (0, declared);
    }
    let mut best_order = g.order.clone();
    let start = best.min(declared);

    let settle_positions = |order: &[i32], pos: &mut [i32]| {
        for r in 0..=max_rank {
            for i in tg.layer_start[r]..tg.layer_start[r + 1] {
                pos[u(order[u(i)])] = i - tg.layer_start[r];
            }
        }
    };

    let initial = g.order.clone();
    let small = n <= 600;
    let mut chosen = best_order.clone();
    let mut chosen_out = f64::INFINITY;
    let attempts = if small { 2 } else { 1 };
    for attempt in 0..attempts {
        if attempt > 0 {
            g.order.copy_from_slice(&initial);
            let (o, p) = (&g.order, &mut g.pos);
            settle_positions(o, p);
        }
        let mut found = start;
        let mut found_order = initial.clone();
        let mut i = 0;
        let mut stale = 0;
        while stale < 4 && i < MAX_SWEEPS {
            sweep(
                g,
                nodes,
                (i + attempt) % 2 == 0,
                i % 4 >= 2,
                &mut bary,
                &mut moving,
                &mut spare,
                &mut |order, pos, r, key| {
                    arrange(
                        order,
                        pos,
                        &mut group_sum,
                        &mut group_count,
                        &mut group_first,
                        r,
                        key,
                    )
                },
            );
            let c = count(&g.order, &g.pos, &mut place, &mut tree, &mut targets);
            if c < found {
                found = c;
                found_order.copy_from_slice(&g.order);
                stale = 0;
                if c == 0 {
                    break;
                }
            }
            i += 1;
            stale += 1;
        }
        g.order.copy_from_slice(&found_order);
        if small && found > 0 {
            let (o, p) = (&g.order, &mut g.pos);
            settle_positions(o, p);
            transpose(g, nodes);
            let c = count(&g.order, &g.pos, &mut place, &mut tree, &mut targets);
            if c < found {
                found = c;
                found_order.copy_from_slice(&g.order);
            }
        }
        let out = if small { out_of_order(g) as f64 } else { 0.0 };
        if attempt == 0 || found < best || (found == best && out < chosen_out) {
            best = found;
            chosen = found_order;
            chosen_out = out;
        }
    }
    g.order.copy_from_slice(&chosen);
    {
        let (o, p) = (&g.order, &mut g.pos);
        settle_positions(o, p);
    }
    best_order.copy_from_slice(&chosen);
    if has_grp {
        best = count(&g.order, &g.pos, &mut place, &mut tree, &mut targets);
    }

    if !small {
        return (best, declared);
    }
    for nd in nodes.iter().take(real) {
        if nd.pin != 0.0 {
            return (best, declared);
        }
    }
    if chosen_out == 0.0 || g.fixed[0] != 0 || g.fixed[max_rank] != 0 {
        return (best, declared);
    }
    for r in 0..=max_rank {
        g.order[u(g.layer_start[r])..u(g.layer_start[r + 1])].reverse();
    }
    {
        let (o, p) = (&g.order, &mut g.pos);
        settle_positions(o, p);
    }
    if count(&g.order, &g.pos, &mut place, &mut tree, &mut targets) > best
        || out_of_order(g) as f64 >= chosen_out
    {
        g.order.copy_from_slice(&best_order);
    }
    (best, declared)
}

/// Reorders one rank's movable nodes by their barycentres.
type Arrange<'a> = dyn FnMut(&mut [i32], &mut [i32], usize, &[f64]) + 'a;

#[allow(clippy::too_many_arguments)]
fn sweep(
    g: &mut Graph,
    nodes: &[LNode],
    down: bool,
    bias_right: bool,
    bary: &mut [f64],
    moving: &mut [i32],
    spare: &mut [i32],
    arrange: &mut Arrange,
) {
    let max_rank = g.max_rank;
    let real = g.real;
    for step in 1..=max_rank {
        let r = if down { step } else { max_rank - step };
        if g.fixed[r] != 0 {
            continue;
        }
        let s = u(g.layer_start[r]);
        let e = u(g.layer_start[r + 1]);
        let mut movable = 0usize;
        {
            let (start, list, other, other_dx) = if down {
                (&g.pred_start, &g.pred_e, &g.ef, &g.efd)
            } else {
                (&g.succ_start, &g.succ_e, &g.et, &g.etd)
            };
            for i in s..e {
                let v = u(g.order[i]);
                let pin = if v < real { nodes[v].pin } else { 0.0 };
                if pin != 0.0 {
                    bary[v] = pin * 1e9;
                    moving[movable] = v as i32;
                    movable += 1;
                    continue;
                }
                let from = u(start[v]);
                let to = u(start[v + 1]);
                if from == to {
                    if g.grp.is_some() {
                        let across = if down {
                            g.layer_start[r] - g.layer_start[r - 1]
                        } else {
                            g.layer_start[r + 2] - g.layer_start[r + 1]
                        };
                        bary[v] = ((i - s) as f64 * across as f64) / (e - s) as f64;
                        continue;
                    }
                    bary[v] = -1.0;
                    continue;
                }
                let mut sum = 0f64;
                for k in from..to {
                    let un = u(other[u(list[k])]);
                    sum += g.pos[un] as f64;
                    if g.offsets && g.w[un] > 0.0 {
                        sum += other_dx[u(list[k])] / g.w[un];
                    }
                }
                bary[v] = sum / (to - from) as f64;
                moving[movable] = v as i32;
                movable += 1;
            }
        }
        if g.grp.is_some() {
            arrange(&mut g.order, &mut g.pos, r, bary);
            continue;
        }
        if movable < 2 {
            continue;
        }
        sort_by_bary(moving, movable, bary, &g.pos, bias_right, spare);
        let mut k = 0;
        for i in s..e {
            if bary[u(g.order[i])] != -1.0 {
                g.order[i] = moving[k];
                k += 1;
            }
        }
        for i in s..e {
            g.pos[u(g.order[i])] = (i - s) as i32;
        }
    }
}

fn out_of_order(g: &Graph) -> i64 {
    let mut total = 0;
    for r in 0..=g.max_rank {
        let end = u(g.layer_start[r + 1]);
        for i in u(g.layer_start[r])..end {
            if u(g.order[i]) >= g.real {
                continue;
            }
            for j in i + 1..end {
                if g.order[j] < g.order[i] {
                    total += 1;
                }
            }
        }
    }
    total
}

fn transpose(g: &mut Graph, nodes: &[LNode]) {
    let real = g.real;
    let pin_of = |v: usize| if v < real { nodes[v].pin } else { 0.0 };
    let at = |g: &Graph, e: usize, up: bool| -> f64 {
        let un = u(if up { g.ef[e] } else { g.et[e] });
        if g.offsets && g.w[un] > 0.0 {
            g.pos[un] as f64 + (if up { g.efd[e] } else { g.etd[e] }) / g.w[un]
        } else {
            g.pos[un] as f64
        }
    };
    // The crossings with a left of b less those with b left of a.
    let saved = |g: &Graph, a: usize, b: usize| -> i32 {
        let mut c = 0;
        for k in u(g.pred_start[a])..u(g.pred_start[a + 1]) {
            let x = at(g, u(g.pred_e[k]), true);
            for j in u(g.pred_start[b])..u(g.pred_start[b + 1]) {
                let y = at(g, u(g.pred_e[j]), true);
                if x > y {
                    c += 1;
                } else if y > x {
                    c -= 1;
                }
            }
        }
        for k in u(g.succ_start[a])..u(g.succ_start[a + 1]) {
            let x = at(g, u(g.succ_e[k]), false);
            for j in u(g.succ_start[b])..u(g.succ_start[b + 1]) {
                let y = at(g, u(g.succ_e[j]), false);
                if x > y {
                    c += 1;
                } else if y > x {
                    c -= 1;
                }
            }
        }
        c
    };
    for _pass in 0..8 {
        let mut improved = false;
        for r in 0..=g.max_rank {
            if g.fixed[r] != 0 {
                continue;
            }
            let s = u(g.layer_start[r]);
            let mut i = s;
            while i + 1 < u(g.layer_start[r + 1]) {
                let a = u(g.order[i]);
                let b = u(g.order[i + 1]);
                if pin_of(a) != pin_of(b) || g.grp.as_ref().is_some_and(|grp| grp[a] != grp[b]) {
                    i += 1;
                    continue;
                }
                if saved(g, a, b) <= 0 {
                    i += 1;
                    continue;
                }
                g.order[i] = b as i32;
                g.order[i + 1] = a as i32;
                g.pos[b] = (i - s) as i32;
                g.pos[a] = (i + 1 - s) as i32;
                improved = true;
                i += 1;
            }
        }
        if !improved {
            break;
        }
    }
}

/// Brandes-Köpf horizontal coordinate assignment: four aligned layouts,
/// balanced.
fn position(g: &Graph, opt: &LayeredOptions) -> Vec<f64> {
    let n = g.n;
    let max_rank = g.max_rank;
    let segments = g.ef.len();
    // The room each node takes towards its left and right neighbour.
    let gap_l: Vec<f64> = (0..n).map(|i| half_room(g, opt, i, -1.0)).collect();
    let gap_r: Vec<f64> = (0..n).map(|i| half_room(g, opt, i, 1.0)).collect();
    // The neighbours are in left-to-right order (`sort_neighbours`).
    let g: &Graph = g;
    let (order, pos, kind) = (&g.order, &g.pos, &g.kind);

    let mut conflict = vec![0u8; segments];
    for r in 1..=max_rank {
        let prev_len = g.layer_start[r] - g.layer_start[r - 1];
        let s = u(g.layer_start[r]);
        let end = u(g.layer_start[r + 1]);
        let mut k0 = 0i32;
        let mut scan = s;
        for i in s..end {
            let v = u(order[i]);
            let mut inner: i32 = -1;
            if is_dummy(kind[v]) {
                let un = g.ef[u(g.pred_e[u(g.pred_start[v])])];
                if is_dummy(kind[u(un)]) {
                    inner = un;
                }
            }
            let k1 = if inner >= 0 { pos[u(inner)] } else { prev_len };
            if inner >= 0 || i == end - 1 {
                for j in scan..=i {
                    let wv = u(order[j]);
                    let w_dummy = is_dummy(kind[wv]);
                    for k in u(g.pred_start[wv])..u(g.pred_start[wv + 1]) {
                        let e = u(g.pred_e[k]);
                        let up = pos[u(g.ef[e])];
                        if (up < k0 || k1 < up) && !(w_dummy && is_dummy(kind[u(g.ef[e])])) {
                            conflict[e] = 1;
                        }
                    }
                }
                scan = i + 1;
                k0 = k1;
            }
        }
    }

    let mut results: Vec<Vec<f64>> = Vec::with_capacity(4);
    let mut root = vec![0usize; n];
    let mut align = vec![0usize; n];
    let mut shift = vec![0f64; n];
    let mut e_from = vec![0usize; n];
    let mut e_to = vec![0usize; n];
    let mut e_w = vec![0f64; n];
    let mut indeg = vec![0i32; n];
    let mut out_start = vec![0usize; n + 1];
    let mut out_e = vec![0usize; n];
    let mut fill = vec![0usize; n];
    let mut topo = vec![0usize; n];
    let mut x = vec![0f64; n];

    for variant in 0..4 {
        let up = variant < 2;
        let right = (variant & 1) == 1;
        let (start, list, other, own_dx, other_dx) = if up {
            (&g.pred_start, &g.pred_e, &g.ef, &g.etd, &g.efd)
        } else {
            (&g.succ_start, &g.succ_e, &g.et, &g.efd, &g.etd)
        };
        for i in 0..n {
            root[i] = i;
            align[i] = i;
            shift[i] = 0.0;
            indeg[i] = 0;
            out_start[i + 1] = 0;
            x[i] = 0.0;
        }

        for step in 0..=max_rank {
            let r = if up { step } else { max_rank - step };
            let s = u(g.layer_start[r]);
            let end = u(g.layer_start[r + 1]);
            let adjacent: isize = if up { r as isize - 1 } else { r as isize + 1 };
            let adjacent_last: i32 = if adjacent >= 0 && adjacent as usize <= max_rank {
                g.layer_start[adjacent as usize + 1] - g.layer_start[adjacent as usize] - 1
            } else {
                0
            };
            let mut prev_idx = -1i32;
            let idxs: Box<dyn Iterator<Item = usize>> = if right {
                Box::new((s..end).rev())
            } else {
                Box::new(s..end)
            };
            for i in idxs {
                let v = u(order[i]);
                let from = start[v];
                let d = start[v + 1] - from;
                if d == 0 {
                    continue;
                }
                let lo = from + ((d - 1) >> 1);
                let hi = from + (d >> 1);
                for pass in 0..2 {
                    if pass == 1 && lo == hi {
                        break;
                    }
                    let e = u(list[u(if (pass == 0) != right { lo } else { hi })]);
                    let wn = u(other[e]);
                    let idx = if right {
                        adjacent_last - pos[wn]
                    } else {
                        pos[wn]
                    };
                    if align[v] == v && prev_idx < idx && conflict[e] == 0 {
                        align[wn] = v;
                        root[v] = root[wn];
                        align[v] = root[v];
                        shift[v] = shift[wn] + other_dx[e] - own_dx[e];
                        prev_idx = idx;
                    }
                }
            }
        }

        let mut block_edges = 0usize;
        for r in 0..=max_rank {
            let s = u(g.layer_start[r]);
            let end = u(g.layer_start[r + 1]);
            for i in s + 1..end {
                let a = u(if right { order[i] } else { order[i - 1] });
                let b = u(if right { order[i - 1] } else { order[i] });
                let sep = gap_r[u(order[i - 1])] + gap_l[u(order[i])];
                e_from[block_edges] = root[a];
                e_to[block_edges] = root[b];
                e_w[block_edges] = if right {
                    sep - shift[a] + shift[b]
                } else {
                    sep + shift[a] - shift[b]
                };
                indeg[root[b]] += 1;
                out_start[root[a] + 1] += 1;
                block_edges += 1;
            }
        }
        for i in 0..n {
            out_start[i + 1] += out_start[i];
        }
        fill[..n].copy_from_slice(&out_start[..n]);
        for e in 0..block_edges {
            out_e[fill[e_from[e]]] = e;
            fill[e_from[e]] += 1;
        }

        let mut count = 0usize;
        for i in 0..n {
            if root[i] == i && indeg[i] == 0 {
                topo[count] = i;
                count += 1;
            }
        }
        let mut q = 0;
        while q < count {
            let v = topo[q];
            for k in out_start[v]..out_start[v + 1] {
                let e = out_e[k];
                let wn = e_to[e];
                if x[v] + e_w[e] > x[wn] {
                    x[wn] = x[v] + e_w[e];
                }
                indeg[wn] -= 1;
                if indeg[wn] == 0 {
                    topo[count] = wn;
                    count += 1;
                }
            }
            q += 1;
        }
        for q in (0..count).rev() {
            let v = topo[q];
            let mut min = f64::INFINITY;
            for k in out_start[v]..out_start[v + 1] {
                let e = out_e[k];
                let cand = x[e_to[e]] - e_w[e];
                if cand < min {
                    min = cand;
                }
            }
            if min != f64::INFINITY && min > x[v] {
                x[v] = min;
            }
        }
        let xs: Vec<f64> = (0..n)
            .map(|i| (if right { -x[root[i]] } else { x[root[i]] }) + shift[i])
            .collect();
        results.push(xs);
    }

    let mut narrowest = 0;
    let mut best_width = f64::INFINITY;
    let mut mins = [0f64; 4];
    let mut maxs = [0f64; 4];
    for k in 0..4 {
        let mut lo = f64::INFINITY;
        let mut hi = f64::NEG_INFINITY;
        let xs = &results[k];
        for i in 0..n {
            if xs[i] - g.left[i] < lo {
                lo = xs[i] - g.left[i];
            }
            if xs[i] + g.right[i] > hi {
                hi = xs[i] + g.right[i];
            }
        }
        mins[k] = lo;
        maxs[k] = hi;
        if hi - lo < best_width {
            best_width = hi - lo;
            narrowest = k;
        }
    }
    for k in 0..4 {
        let delta = if (k & 1) == 0 {
            mins[narrowest] - mins[k]
        } else {
            maxs[narrowest] - maxs[k]
        };
        if delta != 0.0 {
            for v in results[k].iter_mut() {
                *v += delta;
            }
        }
    }

    let mut out = vec![0f64; n];
    for i in 0..n {
        let mut a = results[0][i];
        let mut b = results[1][i];
        let mut c = results[2][i];
        let mut d = results[3][i];
        if a > b {
            std::mem::swap(&mut a, &mut b);
        }
        if c > d {
            std::mem::swap(&mut c, &mut d);
        }
        if a > c {
            std::mem::swap(&mut a, &mut c);
        }
        if b > d {
            std::mem::swap(&mut b, &mut d);
        }
        if b > c {
            std::mem::swap(&mut b, &mut c);
        }
        out[i] = (b + c) / 2.0;
    }
    out
}

/// How far each node's room reaches left and right of its middle, from its
/// width and, for the first `real`, its bias.
fn reach_of(nodes: &[LNode], w: &[f64], real: usize, n: usize) -> (Vec<f64>, Vec<f64>) {
    let mut left = vec![0f64; n];
    let mut right = vec![0f64; n];
    for i in 0..n {
        let half = w[i] / 2.0;
        let bias = if i < real { nodes[i].bias } else { 0.0 };
        left[i] = half - bias;
        right[i] = half + bias;
    }
    (left, right)
}

/// Puts each node's segments in `succ_e` and `pred_e` in the order of where
/// their other ends sit (`pos`), ties by segment, once the order is final.
fn sort_neighbours(g: &mut Graph) {
    let segments = g.ef.len();
    let mut key = vec![0i32; segments];
    for e in 0..segments {
        key[e] = g.pos[u(g.et[e])];
    }
    for v in 0..g.n {
        if g.succ_start[v + 1] - g.succ_start[v] > 1 {
            let (a, b) = (u(g.succ_start[v]), u(g.succ_start[v + 1]));
            sort_range(&mut g.succ_e, a, b, &key);
        }
    }
    for e in 0..segments {
        key[e] = g.pos[u(g.ef[e])];
    }
    for v in 0..g.n {
        if g.pred_start[v + 1] - g.pred_start[v] > 1 {
            let (a, b) = (u(g.pred_start[v]), u(g.pred_start[v + 1]));
            sort_range(&mut g.pred_e, a, b, &key);
        }
    }
}

/// Writes the offsets the ends settled on back to the edges that run through
/// segments.
fn write_back_ends(
    edges: &mut [LEdge],
    direct: &[u8],
    first_seg: &[i32],
    last_seg: &[i32],
    g: &Graph,
) {
    for (ei, e) in edges.iter_mut().enumerate() {
        if direct[ei] != 0 {
            continue;
        }
        let a_dx = g.efd[u(first_seg[ei])];
        let b_dx = g.etd[u(last_seg[ei])];
        e.tail_dx = if e.reversed { b_dx } else { a_dx };
        e.head_dx = if e.reversed { a_dx } else { b_dx };
    }
}

/// Edge-end labels (D102): a stretch of gaps too short for the labels at its
/// ends grows, at the gap next to the end.
fn room_for_ends(
    edges: &[LEdge],
    rank: &[i32],
    direct: &[u8],
    empty: Option<&[u8]>,
    gap_under: &mut [f64],
) {
    if edges
        .iter()
        .all(|e| !(e.tail_end > 0.0 || e.head_end > 0.0))
    {
        return;
    }
    let grow = |gap_under: &mut [f64], lo: usize, hi: usize, need: f64, at: usize| {
        let mut sum = 0.0;
        for r in lo..hi {
            sum += gap_under[r];
        }
        let short = need - sum;
        if short > 0.0 {
            gap_under[at] += short;
        }
    };
    // The labels at the ends below and above each node, summed in edge order.
    let mut below: crate::grid::hash::HashMap<usize, f64> = crate::grid::hash::HashMap::default();
    let mut above: crate::grid::hash::HashMap<usize, f64> = crate::grid::hash::HashMap::default();
    let add = |m: &mut crate::grid::hash::HashMap<usize, f64>, node: usize, v: f64| {
        if v > 0.0 {
            let at = m.entry(node).or_insert(0.0);
            *at += v;
        }
    };
    for (ei, e) in edges.iter().enumerate() {
        if direct[ei] != 0 {
            continue;
        }
        add(
            &mut below,
            if e.reversed { e.head } else { e.tail },
            if e.reversed { e.head_end } else { e.tail_end },
        );
        add(
            &mut above,
            if e.reversed { e.tail } else { e.head },
            if e.reversed { e.tail_end } else { e.head_end },
        );
    }
    let is_empty = |r: i32| empty.is_some_and(|em| em[u(r)] != 0);
    for (ei, e) in edges.iter().enumerate() {
        if direct[ei] != 0 || (e.tail_end <= 0.0 && e.head_end <= 0.0) {
            continue;
        }
        let a = if e.reversed { e.head } else { e.tail };
        let b = if e.reversed { e.tail } else { e.head };
        let ra = rank[a];
        let rb = rank[b];
        if rb <= ra {
            continue;
        }
        let upper = below.get(&a).copied().unwrap_or(0.0);
        let lower = above.get(&b).copied().unwrap_or(0.0);
        let mut next = ra + 1;
        while next < rb && is_empty(next) {
            next += 1;
        }
        let mut prev = rb - 1;
        while prev > ra && is_empty(prev) {
            prev -= 1;
        }
        if next == rb {
            grow(gap_under, u(ra), u(rb), upper + lower, u(ra));
        } else {
            grow(gap_under, u(ra), u(next), upper, u(ra));
            grow(gap_under, u(prev), u(rb), lower, u(rb - 1));
        }
    }
}

/// Marks the gaps whose outer track carries a marked end (a piece touching
/// its node on the track nearest that node): bit 1 at the top, 2 at the bottom.
fn mark_outer_heads(
    marked: &mut [u8],
    pieces: &Pieces,
    starts: &[i32],
    edges: &[LEdge],
    counts: &[i32],
) {
    for (i, edge) in edges.iter().enumerate() {
        let first = starts[i];
        let last = starts[i + 1] - 1;
        if first > last {
            continue;
        }
        let (first, last) = (u(first), u(last));
        let top = u(pieces.rank[first]);
        let bottom = u(pieces.rank[last]);
        if counts[top] > 1
            && pieces.track[first] == 0
            && edge.heads & (if edge.reversed { 1 } else { 2 }) != 0
        {
            marked[top] |= 1;
        }
        if counts[bottom] > 1
            && pieces.track[last] == counts[bottom] - 1
            && edge.heads & (if edge.reversed { 2 } else { 1 }) != 0
        {
            marked[bottom] |= 2;
        }
    }
}

/// Pulls what leads to a held end towards it (#650): sweeping up the ranks
/// from the held heads, then down from the held tails.
fn pull_to_held(g: &Graph, opt: &LayeredOptions, xs: &mut [f64], efh: &[u8], eth: &[u8]) {
    if !efh.contains(&1) && !eth.contains(&1) {
        return;
    }
    let max_rank = g.max_rank;
    let mut pulled = vec![0u8; g.n];
    let gap = |order: &[i32], i: usize| -> f64 {
        half_room(g, opt, u(order[i - 1]), 1.0) + half_room(g, opt, u(order[i]), -1.0)
    };
    let order = &g.order;
    let mut lo: Vec<f64> = Vec::new();
    let mut hi: Vec<f64> = Vec::new();
    let mut ends: Vec<f64> = Vec::new();
    for bit in [1u8, 2u8] {
        let down = bit > 1;
        let (from, list, other, held, away) = if down {
            (&g.pred_start, &g.pred_e, &g.ef, efh, &g.succ_start)
        } else {
            (&g.succ_start, &g.succ_e, &g.et, eth, &g.pred_start)
        };
        for step in 1..=max_rank {
            let r = if down { step } else { max_rank - step };
            let s = u(g.layer_start[r]);
            let end = u(g.layer_start[r + 1]);
            lo.clear();
            let mut any = false;
            for i in s..end {
                let v = u(order[i]);
                lo.push(xs[v]);
                if pulled[v] != 0 || g.kind[v] > LABEL || (g.kind[v] == 0 && away[v + 1] > away[v])
                {
                    continue;
                }
                ends.clear();
                let mut pull = false;
                for k in u(from[v])..u(from[v + 1]) {
                    let e = u(list[k]);
                    let w = u(other[e]);
                    if held[e] != 0 || pulled[w] == bit {
                        pull = true;
                    }
                    ends.push(
                        xs[w]
                            + if down {
                                g.efd[e] - g.etd[e]
                            } else {
                                g.etd[e] - g.efd[e]
                            },
                    );
                }
                if !pull {
                    continue;
                }
                ends.sort_by(|a, b| js_order(a - b));
                lo[i - s] = (ends[(ends.len() - 1) >> 1] + ends[ends.len() >> 1]) / 2.0;
                pulled[v] = bit;
                if (lo[i - s] - xs[v]).abs() > IN_LINE {
                    any = true;
                }
            }
            if !any {
                continue;
            }
            hi.clear();
            hi.extend_from_slice(&lo);
            for i in s + 1..end {
                lo[i - s] = jmax(lo[i - s], lo[i - s - 1] + gap(order, i));
            }
            for i in (s + 1..end).rev() {
                hi[i - s - 1] = jmin(hi[i - s - 1], hi[i - s] - gap(order, i));
            }
            for i in s..end {
                xs[u(order[i])] = (lo[i - s] + hi[i - s]) / 2.0;
            }
        }
    }
}
