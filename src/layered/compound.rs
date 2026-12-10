//! `layered/compound.ts`: a graph whose nodes may be nested in groups, laid
//! out level by level with [`engine::layered`]. Ported number for number;
//! the structure follows the original so the two can be read side by side.

use super::engine::{
    self, ease, jmax, jmin, layout_inputs, ledge, lnode, LEdge, LNode, LayeredOptions,
    LayeredResult, END_PORT, NODE, START_PORT,
};
use super::Dir;
use crate::jsmath::hypot;
use std::collections::HashMap;

#[derive(Clone, Debug)]
pub(crate) struct CNode {
    pub w: f64,
    pub h: f64,
    pub parent: i32,
    pub is_group: bool,
    pub dir: Option<Dir>,
    pub pad_x: f64,
    pub pad_top: f64,
    pub pad_bottom: f64,
    pub min_w: f64,
    /// Declaration order; a group takes the smallest value among its members.
    pub seq: f64,
    /// How much of a side its edges may spread along, measured across the flow.
    pub span: f64,
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Debug)]
pub(crate) struct CEdge {
    pub src: usize,
    pub dst: usize,
    pub minlen: f64,
    pub label_w: f64,
    pub label_h: f64,
    /// x, y, axis triples; axis is 0 where the edge runs vertically into the
    /// point, 1 horizontally.
    pub route: Vec<f64>,
    pub label_x: f64,
    pub label_y: f64,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct CompoundResult {
    pub width: f64,
    pub height: f64,
}

type Side = u8;
const TOP: Side = 0;
const RIGHT: Side = 1;
const BOTTOM: Side = 2;
const LEFT: Side = 3;

#[derive(Clone, Debug)]
struct PortEdge {
    e: usize,
    inner: usize,
    out: bool,
    side: Side,
    /// Cross-flow position outside the group from a previous layout; NaN if unknown.
    hint: f64,
    px: f64,
    py: f64,
    route: Vec<f64>,
}

#[derive(Clone, Copy, Debug)]
struct LevelEdge {
    e: usize,
    a: usize,
    b: usize,
}

#[derive(Debug)]
struct Level {
    id: i32,
    dir: Dir,
    items: Vec<usize>,
    edges: Vec<LevelEdge>,
    ports: Vec<PortEdge>,
    /// `ei * 2 + (out ? 0 : 1)` → index in `ports`.
    port_of: HashMap<usize, usize>,
    /// Parallel to `edges`.
    routes: Vec<Vec<f64>>,
    x: f64,
    y: f64,
}

const MAX_PORTS: i64 = 40000;
const MAX_ORDERED_PORTS: i64 = 400;
const MAX_ORDERED_EDGES: usize = 500;
const FLAT_SLACK: f64 = 1.5;
const FLAT_SPARE: f64 = 4.0;

/// A level's offset and its ports' positions.
type LevelSnapshot = (f64, f64, Vec<(f64, f64)>);

struct Snapshot {
    nodes: Vec<[f64; 4]>,
    edges: Vec<(Vec<f64>, f64, f64)>,
    levels: Vec<LevelSnapshot>,
    total: CompoundResult,
}

fn snapshot(nodes: &[CNode], edges: &[CEdge], levels: &[Level], total: CompoundResult) -> Snapshot {
    Snapshot {
        nodes: nodes.iter().map(|c| [c.x, c.y, c.w, c.h]).collect(),
        edges: edges
            .iter()
            .map(|e| (e.route.clone(), e.label_x, e.label_y))
            .collect(),
        levels: levels
            .iter()
            .map(|l| (l.x, l.y, l.ports.iter().map(|p| (p.px, p.py)).collect()))
            .collect(),
        total,
    }
}

fn restore(
    s: Snapshot,
    nodes: &mut [CNode],
    edges: &mut [CEdge],
    levels: &mut [Level],
) -> CompoundResult {
    for (c, &[x, y, w, h]) in nodes.iter_mut().zip(&s.nodes) {
        c.x = x;
        c.y = y;
        c.w = w;
        c.h = h;
    }
    for (e, (route, lx, ly)) in edges.iter_mut().zip(s.edges) {
        e.route = route;
        e.label_x = lx;
        e.label_y = ly;
    }
    for (level, (x, y, ports)) in levels.iter_mut().zip(s.levels) {
        level.x = x;
        level.y = y;
        for (port, (px, py)) in level.ports.iter_mut().zip(ports) {
            port.px = px;
            port.py = py;
        }
    }
    s.total
}

const FAN: f64 = 24.0;
const IN_LINE: f64 = 0.5;
const CURVE_PIECES: usize = 3;
const CORNER_PIECES: usize = 2;
const STEP_PIECES: usize = 3;
const HANDLE: f64 = 0.62;
const MAX_INSERT: i32 = 128;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Style {
    Curved,
    Stepped,
    Linear,
}

pub(crate) fn style_of(opt: &LayeredOptions) -> Style {
    if opt.tracks {
        return Style::Stepped;
    }
    if opt.straight {
        Style::Linear
    } else {
        Style::Curved
    }
}

/// `Math.floor(x)` stored into an `Int32Array`.
#[inline]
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

/// Scratch arrays of [`route_crossings`], kept between calls.
#[derive(Default)]
struct Segs {
    ax: Vec<f64>,
    ay: Vec<f64>,
    bx: Vec<f64>,
    by: Vec<f64>,
    low: Vec<f64>,
    high: Vec<f64>,
    owner: Vec<i32>,
    ends: Vec<u8>,
    count: usize,
    top: f64,
    bottom: f64,
    from_x: f64,
    from_y: f64,
    to_x: f64,
    to_y: f64,
}

impl Segs {
    #[allow(clippy::too_many_arguments)]
    #[inline]
    fn add(&mut self, ei: i32, part: u8, mut x0: f64, mut y0: f64, x1: f64, y1: f64) {
        let on = x0 == self.to_x
            && y0 == self.to_y
            && ((y1 == y0 && self.from_y == y0) || (x1 == x0 && self.from_x == x0));
        if on && self.count > 0 {
            let p = self.count - 1;
            if self.owner[p] == ei
                && self.ends[p] == part
                && (x0 - self.from_x) * (x1 - x0) + (y0 - self.from_y) * (y1 - y0) > 0.0
            {
                self.count -= 1;
                x0 = self.from_x;
                y0 = self.from_y;
            }
        }
        self.from_x = x0;
        self.from_y = y0;
        self.to_x = x1;
        self.to_y = y1;
        let c = self.count;
        self.ends[c] = part;
        self.ax[c] = jmin(x0, x1);
        self.bx[c] = jmax(x0, x1);
        self.ay[c] = if x0 <= x1 { y0 } else { y1 };
        self.by[c] = if x0 <= x1 { y1 } else { y0 };
        self.low[c] = jmin(y0, y1);
        self.high[c] = jmax(y0, y1);
        if self.low[c] < self.top {
            self.top = self.low[c];
        }
        if self.high[c] > self.bottom {
            self.bottom = self.high[c];
        }
        self.owner[c] = ei;
        self.count += 1;
    }
}

pub(crate) fn route_crossings(nodes: &[CNode], edges: &[CEdge], style: Style) -> i64 {
    let mut size = 0usize;
    for e in edges {
        if e.src != e.dst && e.route.len() > 3 {
            size += (e.route.len() / 3 - 1) * STEP_PIECES;
        }
    }
    let mut s = Segs {
        ax: vec![0.0; size],
        ay: vec![0.0; size],
        bx: vec![0.0; size],
        by: vec![0.0; size],
        low: vec![0.0; size],
        high: vec![0.0; size],
        owner: vec![0; size],
        ends: vec![0; size],
        count: 0,
        top: f64::INFINITY,
        bottom: f64::NEG_INFINITY,
        from_x: f64::NAN,
        from_y: f64::NAN,
        to_x: f64::NAN,
        to_y: f64::NAN,
    };
    for (ei, e) in edges.iter().enumerate() {
        if e.src == e.dst {
            continue;
        }
        let r = &e.route[..];
        let ei = ei as i32;
        let aligned =
            |k: usize| (r[k] - r[k - 3]).abs() < 0.01 || (r[k + 1] - r[k - 2]).abs() < 0.01;
        let length = |k: usize| (r[k] - r[k - 3]).abs() + (r[k + 1] - r[k - 2]).abs();
        let turns = |k: usize| {
            style == Style::Curved
                && k > 0
                && k + 3 < r.len()
                && aligned(k)
                && aligned(k + 3)
                && length(k) >= 0.01
                && length(k + 3) >= 0.01
                && (((r[k] - r[k - 3]).abs() < 0.01) != ((r[k + 3] - r[k]).abs() < 0.01))
        };
        if r.is_empty() {
            continue;
        }
        let mut at_x = r[0];
        let mut at_y = r[1];
        let mut k = 3;
        while k < r.len() {
            let part = (if k == 3 { 1 } else { 0 }) | (if k + 3 == r.len() { 2 } else { 0 });
            let x0 = at_x;
            let y0 = at_y;
            let x1 = r[k];
            let y1 = r[k + 1];
            at_x = x1;
            at_y = y1;
            if aligned(k) || style == Style::Linear {
                if !turns(k) {
                    s.add(ei, part, x0, y0, x1, y1);
                    k += 3;
                    continue;
                }
                let before = if turns(k - 3) {
                    length(k) / 2.0
                } else {
                    length(k)
                };
                let after = if turns(k + 3) {
                    length(k + 3) / 2.0
                } else {
                    length(k + 3)
                };
                let ux = (x1 - r[k - 3]) / length(k);
                let uy = (y1 - r[k - 2]) / length(k);
                let vx = (r[k + 3] - x1) / length(k + 3);
                let vy = (r[k + 4] - y1) / length(k + 3);
                let sx = x1 - ux * before;
                let sy = y1 - uy * before;
                s.add(ei, part, x0, y0, sx, sy);
                let c1x = x1 - ux * before * (1.0 - HANDLE);
                let c1y = y1 - uy * before * (1.0 - HANDLE);
                let c2x = x1 + vx * after * (1.0 - HANDLE);
                let c2y = y1 + vy * after * (1.0 - HANDLE);
                at_x = x1 + vx * after;
                at_y = y1 + vy * after;
                let turn = part | (if k + 6 == r.len() { 2 } else { 0 });
                let mut px = sx;
                let mut py = sy;
                for i in 1..=CORNER_PIECES {
                    let t = i as f64 / CORNER_PIECES as f64;
                    let u = 1.0 - t;
                    let x = u * u * u * sx
                        + 3.0 * u * u * t * c1x
                        + 3.0 * u * t * t * c2x
                        + t * t * t * at_x;
                    let y = u * u * u * sy
                        + 3.0 * u * u * t * c1y
                        + 3.0 * u * t * t * c2y
                        + t * t * t * at_y;
                    s.add(ei, turn, px, py, x, y);
                    px = x;
                    py = y;
                }
                k += 3;
                continue;
            }
            if style == Style::Stepped {
                let down = r[k + 2] == 0.0;
                let mx = if down { x0 } else { (x0 + x1) / 2.0 };
                let my = if down { (y0 + y1) / 2.0 } else { y0 };
                s.add(ei, part, x0, y0, mx, my);
                let (nx, ny) = if down { (x1, my) } else { (mx, y1) };
                s.add(ei, part, mx, my, nx, ny);
                s.add(ei, part, nx, ny, x1, y1);
                k += 3;
                continue;
            }
            let down = r[k + 2] == 0.0;
            let c = if down {
                ease(x1 - x0, y1 - y0)
            } else {
                ease(y1 - y0, x1 - x0)
            };
            let mut px = x0;
            let mut py = y0;
            for i in 1..=CURVE_PIECES {
                let t = i as f64 / CURVE_PIECES as f64;
                let u = 1.0 - t;
                let across = t * t * (3.0 - 2.0 * t);
                let along = 3.0 * c * t * u * u + 3.0 * (1.0 - c) * t * t * u + t * t * t;
                let x = x0 + (x1 - x0) * (if down { across } else { along });
                let y = y0 + (y1 - y0) * (if down { along } else { across });
                s.add(ei, part, px, py, x, y);
                px = x;
                py = y;
            }
            k += 3;
        }
    }
    let count = s.count;
    let (top, bottom) = (s.top, s.bottom);
    let bands: f64 = if bottom > top {
        js_round((count as f64).sqrt())
    } else {
        1.0
    };
    let scale = if bottom > top {
        bands / (bottom - top)
    } else {
        0.0
    };
    let band_of = |y: f64| jmin(bands - 1.0, ((y - top) * scale).floor());
    let nb = bands as usize;
    let mut first = vec![0i32; count];
    let mut band_start = vec![0i32; nb + 1];
    for p in 0..count {
        first[p] = to_int32(band_of(s.low[p]));
        let last = band_of(s.high[p]);
        let mut b = first[p];
        while (b as f64) <= last {
            band_start[(b + 1) as usize] += 1;
            b += 1;
        }
    }
    for b in 0..nb {
        band_start[b + 1] += band_start[b];
    }
    let mut fill = band_start[..nb].to_vec();
    let mut in_band = vec![0i32; band_start[nb] as usize];
    for p in 0..count {
        let last = band_of(s.high[p]);
        let mut b = first[p];
        while (b as f64) <= last {
            in_band[fill[b as usize] as usize] = p as i32;
            fill[b as usize] += 1;
            b += 1;
        }
    }
    let mut runs = vec![0f64; edges.len() * 8];
    let in_line = |r: &[f64], a: usize, b: usize, c: usize| {
        ((r[a] - r[b]).abs() < IN_LINE && (r[a] - r[c]).abs() < IN_LINE)
            || ((r[a + 1] - r[b + 1]).abs() < IN_LINE && (r[a + 1] - r[c + 1]).abs() < IN_LINE)
    };
    for (ei, e) in edges.iter().enumerate() {
        let r = &e.route[..];
        if r.len() < 6 {
            continue;
        }
        let mut k = 3;
        while k + 3 < r.len() && in_line(r, 0, k, k + 3) {
            k += 3;
        }
        let last = r.len() - 3;
        let mut j = last as isize - 3;
        while j >= 3 && in_line(r, last, j as usize, j as usize - 3) {
            j -= 3;
        }
        let j = j as usize;
        runs[ei * 8..ei * 8 + 8].copy_from_slice(&[
            r[0],
            r[1],
            r[k],
            r[k + 1],
            r[j],
            r[j + 1],
            r[last],
            r[last + 1],
        ]);
    }
    let on_run = |ei: usize, end: u8, x: f64, y: f64| -> bool {
        let o = ei * 8 + if end == 1 { 0 } else { 4 };
        let x0 = runs[o];
        let y0 = runs[o + 1];
        let dx = runs[o + 2] - x0;
        let dy = runs[o + 3] - y0;
        let length = dx * dx + dy * dy;
        let t = if length > 0.0 {
            jmax(0.0, jmin(1.0, ((x - x0) * dx + (y - y0) * dy) / length))
        } else {
            0.0
        };
        hypot(x - x0 - t * dx, y - y0 - t * dy) < IN_LINE
    };
    let (ax, ay, bx, by, low, high, owner, ends) = (
        &s.ax, &s.ay, &s.bx, &s.by, &s.low, &s.high, &s.owner, &s.ends,
    );
    let mut total = 0i64;
    for band in 0..nb {
        let bs = band_start[band] as usize;
        let band_end = band_start[band + 1] as usize;
        if band_end as i32 - bs as i32 > MAX_INSERT {
            in_band[bs..band_end].sort_by(|&p, &q| {
                let d = ax[p as usize] - ax[q as usize];
                engine::js_order(engine::or(d, (p - q) as f64))
            });
        } else {
            for i in bs + 1..band_end {
                let p = in_band[i];
                let mut j = i;
                while j > bs && ax[in_band[j - 1] as usize] > ax[p as usize] {
                    in_band[j] = in_band[j - 1];
                    j -= 1;
                }
                in_band[j] = p;
            }
        }
        for si in bs..band_end {
            let p = in_band[si] as usize;
            let dx = bx[p] - ax[p];
            let dy = by[p] - ay[p];
            let here = first[p] as usize == band;
            for &q in &in_band[si + 1..band_end] {
                let q = q as usize;
                if ax[q] > bx[p] {
                    break;
                }
                if high[q] < low[p]
                    || low[q] > high[p]
                    || owner[p] == owner[q]
                    || (!here && first[q] as usize != band)
                {
                    continue;
                }
                let d1 = dx * (ay[q] - ay[p]) - dy * (ax[q] - ax[p]);
                let d2 = dx * (by[q] - ay[p]) - dy * (bx[q] - ax[p]);
                if (d1 > 0.0) == (d2 > 0.0) {
                    continue;
                }
                let ex = bx[q] - ax[q];
                let ey = by[q] - ay[q];
                let d3 = ex * (ay[p] - ay[q]) - ey * (ax[p] - ax[q]);
                let d4 = ex * (by[p] - ay[q]) - ey * (bx[p] - ax[q]);
                if (d3 > 0.0) == (d4 > 0.0) {
                    continue;
                }
                let ep = &edges[owner[p] as usize];
                let eq = &edges[owner[q] as usize];
                let at = d3 / (d3 - d4);
                let x = ax[p] + at * dx;
                let y = ay[p] + at * dy;
                let fan = |v: usize, pe: u8, qe: u8| -> bool {
                    ((ends[p] & pe) != 0 && (ends[q] & qe) != 0)
                        || ((x - nodes[v].x).abs() < nodes[v].w / 2.0 + FAN
                            && (y - nodes[v].y).abs() < nodes[v].h / 2.0 + FAN)
                        || (on_run(owner[p] as usize, pe, x, y)
                            && on_run(owner[q] as usize, qe, x, y))
                };
                if ep.src == eq.src && fan(ep.src, 1, 1) {
                    continue;
                }
                if ep.src == eq.dst && fan(ep.src, 1, 2) {
                    continue;
                }
                if ep.dst == eq.src && fan(ep.dst, 2, 1) {
                    continue;
                }
                if ep.dst == eq.dst && fan(ep.dst, 2, 2) {
                    continue;
                }
                total += 1;
            }
        }
    }
    total
}

/// `Math.round`.
#[inline]
pub(crate) fn js_round(x: f64) -> f64 {
    let f = x.floor();
    if x - f >= 0.5 {
        f + 1.0
    } else {
        f
    }
}

/// Match Mermaid: groups crossed by edges inherit their parent's direction.
pub(crate) fn inherit_crossed_directions(nodes: &mut [CNode], ends: &[(usize, usize)]) {
    let ancestors = |nodes: &[CNode], i: usize| -> Vec<usize> {
        let mut set: Vec<usize> = Vec::new();
        let mut p = nodes[i].parent;
        while p >= 0 && !set.contains(&(p as usize)) {
            set.push(p as usize);
            p = nodes[p as usize].parent;
        }
        set
    };
    for &(src, dst) in ends {
        if src == dst {
            continue;
        }
        let a = ancestors(nodes, src);
        let b = ancestors(nodes, dst);
        for &g in &a {
            if !b.contains(&g) {
                nodes[g].dir = None;
            }
        }
        for &g in &b {
            if !a.contains(&g) {
                nodes[g].dir = None;
            }
        }
    }
}

pub(crate) fn cnode(w: f64, h: f64) -> CNode {
    CNode {
        w,
        h,
        parent: -1,
        is_group: false,
        dir: None,
        pad_x: 0.0,
        pad_top: 0.0,
        pad_bottom: 0.0,
        min_w: 0.0,
        seq: 0.0,
        span: 0.0,
        x: 0.0,
        y: 0.0,
    }
}

fn start_side(dir: Dir) -> Side {
    match dir {
        Dir::TB => TOP,
        Dir::BT => BOTTOM,
        Dir::LR => LEFT,
        Dir::RL => RIGHT,
    }
}

fn opposite(side: Side) -> Side {
    (side + 2) & 3
}

fn is_vertical(dir: Dir) -> bool {
    matches!(dir, Dir::TB | Dir::BT)
}

/// The flat layout's port hints (`farHint`).
struct Far {
    ledge_of: Vec<i32>,
    points: Vec<Vec<f64>>,
    last: Vec<i32>,
}

struct Laid {
    given: Vec<f64>,
    lnodes: Vec<LNode>,
    ledges: Vec<LEdge>,
    size: LayeredResult,
}

fn same_inputs(a: &[f64], b: &[f64]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(x, y)| x.to_bits() == y.to_bits() || (x.is_nan() && y.is_nan()))
}

struct Ctx<'a> {
    nodes: &'a mut [CNode],
    edges: &'a mut [CEdge],
    order: Vec<Level>,
    /// Level index of each group (and of the root at `n`).
    level_of: Vec<usize>,
    local: Vec<i32>,
    key: Vec<f64>,
    keyed: bool,
    far: Option<Far>,
    ordered: bool,
    opt: &'a LayeredOptions,
    laid: HashMap<i32, Vec<Laid>>,
    total: CompoundResult,
}

impl Ctx<'_> {
    #[inline]
    fn level_of(&self, id: i32) -> usize {
        if id < 0 {
            self.level_of[self.nodes.len()]
        } else {
            self.level_of[id as usize]
        }
    }

    /// The port of edge `ei` on group `g`'s own level.
    #[inline]
    fn port_index(&self, g: usize, ei: usize, out: bool) -> (usize, usize) {
        let lq = self.level_of[g];
        let pi = self.order[lq].port_of[&(ei * 2 + if out { 0 } else { 1 })];
        (lq, pi)
    }

    #[inline]
    fn endpoint_below(&self, item: usize, ei: usize, out: bool) -> bool {
        let e = &self.edges[ei];
        (if out { e.src } else { e.dst }) != item
    }

    fn far_hint(&self, q: usize, port: &PortEdge) -> f64 {
        let far = self.far.as_ref().unwrap();
        let level = &self.order[q];
        let le = far.ledge_of[port.e];
        if le < 0 || level.id < 0 || !port.out || port.side != opposite(start_side(level.dir)) {
            return f64::NAN;
        }
        let points = &far.points[le as usize];
        let mut inside = self.key[self.edges[port.e].src];
        let mut outside = 0.0;
        let last = far.last[level.id as usize] as f64;
        let mut k = 0;
        while k < points.len() {
            if points[k] == last {
                inside = points[k + 1];
            }
            if points[k] == last + 1.0 {
                outside = points[k + 1];
            }
            k += 2;
        }
        inside + outside * 1e-6
    }

    fn offset(&self, item: usize, ei: usize, out: bool, sized: bool, vertical: bool) -> f64 {
        if !sized || !self.nodes[item].is_group || !self.endpoint_below(item, ei, out) {
            return 0.0;
        }
        let (lq, pi) = self.port_index(item, ei, out);
        let port = &self.order[lq].ports[pi];
        if vertical {
            port.px - self.nodes[item].w / 2.0
        } else {
            port.py - self.nodes[item].h / 2.0
        }
    }

    #[inline]
    fn held(&self, item: usize, ei: usize, out: bool) -> bool {
        self.nodes[item].is_group && self.endpoint_below(item, ei, out)
    }

    fn build(&mut self, q: usize, sized: bool) -> (Vec<LNode>, Vec<LEdge>, Vec<i32>) {
        let dir = self.order[q].dir;
        let vertical = is_vertical(dir);
        let start = start_side(dir);
        let mut lnodes: Vec<LNode> = Vec::with_capacity(self.order[q].items.len());
        let mut ledges: Vec<LEdge> = Vec::with_capacity(self.order[q].edges.len());
        for (i, &item) in self.order[q].items.iter().enumerate() {
            self.local[item] = i as i32;
            let node = &self.nodes[item];
            let mut ln = if sized {
                lnode(
                    if vertical { node.w } else { node.h },
                    if vertical { node.h } else { node.w },
                    NODE,
                )
            } else {
                lnode(0.0, 0.0, NODE)
            };
            ln.span = if node.is_group {
                jmin(node.span, ln.w - 2.0 * node.pad_x)
            } else {
                node.span
            };
            ln.key = if self.keyed { self.key[item] } else { f64::NAN };
            lnodes.push(ln);
        }
        let level = &self.order[q];
        for le in &level.edges {
            let e = &self.edges[le.e];
            let mut edge = ledge(
                self.local[le.a] as usize,
                self.local[le.b] as usize,
                e.minlen,
                0.0,
                0.0,
            );
            if sized {
                edge.label_w = if vertical { e.label_w } else { e.label_h };
                edge.label_h = if vertical { e.label_h } else { e.label_w };
                edge.tail_dx = self.offset(le.a, le.e, true, sized, vertical);
                edge.head_dx = self.offset(le.b, le.e, false, sized, vertical);
                edge.tail_fixed = self.held(le.a, le.e, true);
                edge.head_fixed = self.held(le.b, le.e, false);
            }
            ledges.push(edge);
        }
        let mut dummies = vec![-1i32; level.ports.len()];
        for (i, port) in level.ports.iter().enumerate() {
            if port.side == start || port.side == opposite(start) {
                let d = lnodes.len();
                let mut ln = lnode(
                    0.0,
                    0.0,
                    if port.side == start {
                        START_PORT
                    } else {
                        END_PORT
                    },
                );
                ln.key = if self.keyed {
                    let e = &self.edges[port.e];
                    self.key[if port.out { e.dst } else { e.src }]
                } else {
                    f64::NAN
                };
                ln.hint = if port.hint.is_nan() && self.keyed && self.far.is_some() {
                    self.far_hint(q, port)
                } else {
                    port.hint
                };
                lnodes.push(ln);
                dummies[i] = d as i32;
                let inner = self.local[port.inner] as usize;
                let mut edge = if port.out {
                    ledge(inner, d, 1.0, 0.0, 0.0)
                } else {
                    ledge(d, inner, 1.0, 0.0, 0.0)
                };
                if port.out {
                    edge.tail_dx = self.offset(port.inner, port.e, true, sized, vertical);
                    edge.tail_fixed = self.held(port.inner, port.e, true);
                } else {
                    edge.head_dx = self.offset(port.inner, port.e, false, sized, vertical);
                    edge.head_fixed = self.held(port.inner, port.e, false);
                }
                ledges.push(edge);
            } else {
                lnodes[self.local[port.inner] as usize].pin =
                    if port.side == TOP || port.side == LEFT {
                        -1.0
                    } else {
                        1.0
                    };
            }
        }
        (lnodes, ledges, dummies)
    }

    /// `layOut`: lays out a level, reusing an earlier identical layout.
    /// Returns the cache slot holding the result, or the fresh layout.
    fn lay_out(
        &mut self,
        id: i32,
        mut lnodes: Vec<LNode>,
        mut ledges: Vec<LEdge>,
    ) -> Result<(i32, usize), Laid> {
        if !self.ordered {
            let size = engine::layered(&mut lnodes, &mut ledges, self.opt);
            return Err(Laid {
                given: Vec::new(),
                lnodes,
                ledges,
                size,
            });
        }
        let given = layout_inputs(&lnodes, &ledges);
        let past = self.laid.entry(id).or_default();
        if let Some(i) = past.iter().position(|p| same_inputs(&p.given, &given)) {
            return Ok((id, i));
        }
        let size = engine::layered(&mut lnodes, &mut ledges, self.opt);
        past.push(Laid {
            given,
            lnodes,
            ledges,
            size,
        });
        Ok((id, past.len() - 1))
    }

    fn place(&mut self) {
        let n = self.nodes.len();
        // Rank parents first to determine which group sides edges cross.
        for q in 0..self.order.len() {
            for pi in 0..self.order[q].ports.len() {
                let port = &self.order[q].ports[pi];
                let (inner, e, out, side) = (port.inner, port.e, port.out, port.side);
                if self.nodes[inner].is_group && self.endpoint_below(inner, e, out) {
                    let (lq, i) = self.port_index(inner, e, out);
                    self.order[lq].ports[i].side = side;
                }
            }
            if self.order[q].edges.is_empty() {
                continue;
            }
            let mut needed = false;
            for le in &self.order[q].edges {
                let e = &self.edges[le.e];
                if (self.nodes[le.a].is_group && e.src != le.a)
                    || (self.nodes[le.b].is_group && e.dst != le.b)
                {
                    needed = true;
                }
            }
            if !needed {
                continue;
            }
            let (lnodes, mut ledges, _) = self.build(q, false);
            engine::orient(&lnodes, &mut ledges);
            let mut lnodes = lnodes;
            engine::rank(&mut lnodes, &ledges, 1);
            let start = start_side(self.order[q].dir);
            for i in 0..self.order[q].edges.len() {
                let le = self.order[q].edges[i];
                let a_above = !ledges[i].reversed;
                let (src, dst) = (self.edges[le.e].src, self.edges[le.e].dst);
                if self.nodes[le.a].is_group && src != le.a {
                    let (lq, pi) = self.port_index(le.a, le.e, true);
                    self.order[lq].ports[pi].side = if a_above { opposite(start) } else { start };
                }
                if self.nodes[le.b].is_group && dst != le.b {
                    let (lq, pi) = self.port_index(le.b, le.e, false);
                    self.order[lq].ports[pi].side = if a_above { start } else { opposite(start) };
                }
            }
        }

        // Lay out children first so their sizes are known.
        for q in (0..self.order.len()).rev() {
            let id = self.order[q].id;
            let dir = self.order[q].dir;
            let vertical = is_vertical(dir);
            let flip = matches!(dir, Dir::BT | Dir::RL);
            let (blnodes, bledges, dummies) = self.build(q, true);
            let laid = self.lay_out(id, blnodes, bledges);
            let laid_ref: &Laid;
            let fresh;
            match &laid {
                Ok((id, i)) => {
                    laid_ref = &self.laid[id][*i];
                }
                Err(l) => {
                    fresh = l;
                    laid_ref = fresh;
                }
            }
            // `self.laid` is not touched below, so the borrow is split by hand.
            let (lnodes, ledges, size) = (&laid_ref.lnodes, &laid_ref.ledges, laid_ref.size);
            let nodes = &mut *self.nodes;
            let edges = &mut *self.edges;
            let level_of = &self.level_of;
            let order = &mut self.order;
            let content_w = if vertical { size.width } else { size.height };
            let content_h = if vertical { size.height } else { size.width };
            let group = if id >= 0 { Some(id as usize) } else { None };
            let pad_x = group.map_or(0.0, |g| nodes[g].pad_x);
            let pad_top = group.map_or(0.0, |g| nodes[g].pad_top);
            let box_w = jmax(
                content_w + 2.0 * pad_x,
                group.map_or(0.0, |g| nodes[g].min_w),
            );
            let box_h = content_h + pad_top + group.map_or(0.0, |g| nodes[g].pad_bottom);
            let off_x = (box_w - content_w) / 2.0;
            let off_y = pad_top;
            let across = |ly: f64| if flip { size.height - ly } else { ly };
            let tx = |lx: f64, ly: f64| off_x + if vertical { lx } else { across(ly) };
            let ty = |lx: f64, ly: f64| off_y + if vertical { across(ly) } else { lx };
            let axis = if vertical { 0.0 } else { 1.0 };
            let convert = |points: &[f64]| -> Vec<f64> {
                let mut out = Vec::with_capacity(points.len() / 2 * 3);
                let mut i = 0;
                while i < points.len() {
                    out.push(tx(points[i], points[i + 1]));
                    out.push(ty(points[i], points[i + 1]));
                    out.push(axis);
                    i += 2;
                }
                out
            };

            let level = &mut order[q];
            for (i, &item) in level.items.iter().enumerate() {
                nodes[item].x = tx(lnodes[i].x, lnodes[i].y);
                nodes[item].y = ty(lnodes[i].x, lnodes[i].y);
            }
            level.routes.clear();
            for (i, le) in level.edges.iter().enumerate() {
                let edge = &ledges[i];
                level.routes.push(convert(&edge.points));
                let e = &mut edges[le.e];
                if e.label_w > 0.0 {
                    e.label_x = tx(edge.label_x, edge.label_y);
                    e.label_y = ty(edge.label_x, edge.label_y);
                }
            }
            let mut k = level.edges.len();
            for i in 0..order[q].ports.len() {
                let (inner_i, pe, pout, pside) = {
                    let p = &order[q].ports[i];
                    (p.inner, p.e, p.out, p.side)
                };
                if dummies[i] >= 0 {
                    let mut route = convert(&ledges[k].points);
                    k += 1;
                    let at = if pout { route.len() - 3 } else { 0 };
                    let mut bx = route[at];
                    let mut by = route[at + 1];
                    if pside == TOP {
                        by = 0.0;
                    } else if pside == BOTTOM {
                        by = box_h;
                    } else if pside == LEFT {
                        bx = 0.0;
                    } else {
                        bx = box_w;
                    }
                    if pout {
                        route.extend_from_slice(&[bx, by, axis]);
                    } else {
                        route.splice(0..0, [bx, by, axis]);
                    }
                    let port = &mut order[q].ports[i];
                    port.px = bx;
                    port.py = by;
                    port.route = route;
                    continue;
                }
                let item = &nodes[inner_i];
                let mut ix = item.x;
                let mut iy = item.y;
                let below = (if pout { edges[pe].src } else { edges[pe].dst }) != inner_i;
                if item.is_group && below {
                    let lq = level_of[inner_i];
                    let pi = order[lq].port_of[&(pe * 2 + if pout { 0 } else { 1 })];
                    let inner = &order[lq].ports[pi];
                    ix += inner.px - item.w / 2.0;
                    iy += inner.py - item.h / 2.0;
                } else if pside == TOP {
                    iy -= item.h / 2.0;
                } else if pside == BOTTOM {
                    iy += item.h / 2.0;
                } else if pside == LEFT {
                    ix -= item.w / 2.0;
                } else {
                    ix += item.w / 2.0;
                }
                let mut bx = ix;
                let mut by = iy;
                if pside == TOP {
                    by = 0.0;
                } else if pside == BOTTOM {
                    by = box_h;
                } else if pside == LEFT {
                    bx = 0.0;
                } else {
                    bx = box_w;
                }
                let a = if pside == TOP || pside == BOTTOM {
                    0.0
                } else {
                    1.0
                };
                let port = &mut order[q].ports[i];
                port.px = bx;
                port.py = by;
                port.route = if pout {
                    vec![ix, iy, a, bx, by, a]
                } else {
                    vec![bx, by, a, ix, iy, a]
                };
            }

            if let Some(g) = group {
                nodes[g].w = box_w;
                nodes[g].h = box_h;
            } else {
                self.total = CompoundResult {
                    width: box_w,
                    height: box_h,
                };
            }
        }

        for q in 0..self.order.len() {
            let ox = self.order[q].x;
            let oy = self.order[q].y;
            for ii in 0..self.order[q].items.len() {
                let item = self.order[q].items[ii];
                let node = &mut self.nodes[item];
                node.x += ox;
                node.y += oy;
                if node.is_group {
                    let (cx, cy) = (node.x - node.w / 2.0, node.y - node.h / 2.0);
                    let child = &mut self.order[self.level_of[item]];
                    child.x = cx;
                    child.y = cy;
                }
            }
        }

        fn append(route: &mut Vec<f64>, part: &[f64], ox: f64, oy: f64) {
            let mut i = 0;
            while i < part.len() {
                let x = part[i] + ox;
                let y = part[i + 1] + oy;
                let len = route.len();
                if !(len >= 3
                    && (route[len - 3] - x).abs() < 0.01
                    && (route[len - 2] - y).abs() < 0.01)
                {
                    route.extend_from_slice(&[x, y, part[i + 2]]);
                }
                i += 3;
            }
        }

        let mut path: Vec<usize> = Vec::new();
        for q in 0..self.order.len() {
            let level = &self.order[q];
            let lid = level.id;
            for (li, le) in level.edges.iter().enumerate() {
                let mut route: Vec<f64> = Vec::new();
                let src = self.edges[le.e].src;
                let dst = self.edges[le.e].dst;
                path.clear();
                let mut item = src;
                while self.nodes[item].parent != lid {
                    let p = self.nodes[item].parent;
                    path.push(self.level_of(p));
                    item = p as usize;
                }
                for &lq in &path {
                    let lv = &self.order[lq];
                    let pi = lv.port_of[&(le.e * 2)];
                    append(&mut route, &lv.ports[pi].route, lv.x, lv.y);
                }
                append(&mut route, &level.routes[li], level.x, level.y);
                path.clear();
                let mut item = dst;
                while self.nodes[item].parent != lid {
                    let p = self.nodes[item].parent;
                    path.push(self.level_of(p));
                    item = p as usize;
                }
                for &lq in path.iter().rev() {
                    let lv = &self.order[lq];
                    let pi = lv.port_of[&(le.e * 2 + 1)];
                    append(&mut route, &lv.ports[pi].route, lv.x, lv.y);
                }
                let e = &mut self.edges[le.e];
                e.route = route;
                if e.label_w > 0.0 {
                    e.label_x += level.x;
                    e.label_y += level.y;
                }
            }
        }
        let _ = n;
    }
}

/// Lays out a graph whose nodes may be nested in groups. Each group is laid
/// out on its own, in its own direction, and then placed in its parent as a
/// single box. An edge that crosses a group's border passes through a port
/// on the side facing its other end.
pub(crate) fn compound_layout(
    nodes: &mut [CNode],
    edges: &mut [CEdge],
    root_dir: Dir,
    opt: &LayeredOptions,
) -> CompoundResult {
    let n = nodes.len();
    // level_of[n] is the root's.
    let mut level_of = vec![usize::MAX; n + 1];
    let mut order: Vec<Level> = Vec::new();
    let make_level = |id: i32, dir: Dir| Level {
        id,
        dir,
        items: Vec::new(),
        edges: Vec::new(),
        ports: Vec::new(),
        port_of: HashMap::new(),
        routes: Vec::new(),
        x: 0.0,
        y: 0.0,
    };
    let mut root = make_level(-1, root_dir);

    let mut children: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut root_items: Vec<usize> = Vec::new();
    for i in 0..n {
        let p = nodes[i].parent;
        if p >= 0 && (p as usize) < n && p as usize != i && nodes[p as usize].is_group {
            children[p as usize].push(i);
        } else {
            nodes[i].parent = -1;
            root_items.push(i);
        }
    }
    root.items = root_items;
    level_of[n] = 0;
    order.push(root);
    let mut depth = vec![0i32; n];
    let mut placed = vec![0u8; n];
    let descend = |from: usize,
                   order: &mut Vec<Level>,
                   level_of: &mut Vec<usize>,
                   depth: &mut Vec<i32>,
                   placed: &mut Vec<u8>,
                   children: &mut Vec<Vec<usize>>,
                   nodes: &[CNode]| {
        let mut q = from;
        while q < order.len() {
            let lid = order[q].id;
            let ldir = order[q].dir;
            for ii in 0..order[q].items.len() {
                let item = order[q].items[ii];
                placed[item] = 1;
                depth[item] = if lid < 0 { 0 } else { depth[lid as usize] + 1 };
                if nodes[item].is_group {
                    let mut child = make_level(item as i32, nodes[item].dir.unwrap_or(ldir));
                    child.items = std::mem::take(&mut children[item]);
                    level_of[item] = order.len();
                    order.push(child);
                }
            }
            q += 1;
        }
    };
    descend(
        0,
        &mut order,
        &mut level_of,
        &mut depth,
        &mut placed,
        &mut children,
        nodes,
    );
    // Groups that contain each other are unreachable from the root; lift them out.
    for i in 0..n {
        if placed[i] != 0 {
            continue;
        }
        let former = nodes[i].parent as usize;
        children[former].retain(|&c| c != i);
        nodes[i].parent = -1;
        order[0].items.push(i);
        placed[i] = 1;
        depth[i] = 0;
        if nodes[i].is_group {
            let from = order.len();
            let mut child = make_level(i as i32, nodes[i].dir.unwrap_or(root_dir));
            child.items = std::mem::take(&mut children[i]);
            level_of[i] = order.len();
            order.push(child);
            descend(
                from,
                &mut order,
                &mut level_of,
                &mut depth,
                &mut placed,
                &mut children,
                nodes,
            );
        }
    }

    for q in (1..order.len()).rev() {
        let mut seq = f64::INFINITY;
        for &item in &order[q].items {
            if nodes[item].seq < seq {
                seq = nodes[item].seq;
            }
        }
        if seq != f64::INFINITY {
            nodes[order[q].id as usize].seq = seq;
        }
    }
    for level in order.iter_mut() {
        level.items.sort_by(|&a, &b| {
            engine::js_order(engine::or(nodes[a].seq - nodes[b].seq, a as f64 - b as f64))
        });
    }

    // Every group border an edge crosses costs a port. Past the budget, an
    // edge is drawn between the groups that hold its ends, at the level they
    // share.
    let mut ports: i64 = 0;
    for e in edges.iter_mut() {
        let mut a = e.src;
        let mut b = e.dst;
        let mut crossed: i64 = 0;
        while depth[a] > depth[b] {
            a = nodes[a].parent as usize;
            crossed += 1;
        }
        while depth[b] > depth[a] {
            b = nodes[b].parent as usize;
            crossed += 1;
        }
        while a != b && nodes[a].parent != nodes[b].parent {
            a = nodes[a].parent as usize;
            b = nodes[b].parent as usize;
            crossed += 2;
        }
        if a == b {
            continue;
        }
        if ports + crossed > MAX_PORTS {
            e.src = a;
            e.dst = b;
        } else {
            ports += crossed;
        }
    }

    let mut loops: Vec<usize> = Vec::new();
    let mut stray: Vec<usize> = Vec::new();
    let lvl = |level_of: &[usize], id: i32| -> usize {
        if id < 0 {
            level_of[n]
        } else {
            level_of[id as usize]
        }
    };
    for ei in 0..edges.len() {
        let e = &mut edges[ei];
        e.route = Vec::new();
        if e.src == e.dst {
            loops.push(ei);
            continue;
        }
        let mut a = e.src;
        let mut b = e.dst;
        let mut a_path: Vec<usize> = Vec::new();
        let mut b_path: Vec<usize> = Vec::new();
        while depth[a] > depth[b] {
            a_path.push(a);
            a = nodes[a].parent as usize;
        }
        while depth[b] > depth[a] {
            b_path.push(b);
            b = nodes[b].parent as usize;
        }
        if a == b {
            stray.push(ei);
            continue;
        }
        while nodes[a].parent != nodes[b].parent {
            a_path.push(a);
            b_path.push(b);
            a = nodes[a].parent as usize;
            b = nodes[b].parent as usize;
        }
        let lq = lvl(&level_of, nodes[a].parent);
        order[lq].edges.push(LevelEdge { e: ei, a, b });
        for (path, out) in [(&a_path, true), (&b_path, false)] {
            for &inner in path.iter() {
                let lq = lvl(&level_of, nodes[inner].parent);
                let level = &mut order[lq];
                level.ports.push(PortEdge {
                    e: ei,
                    inner,
                    out,
                    side: TOP,
                    hint: f64::NAN,
                    px: 0.0,
                    py: 0.0,
                    route: Vec::new(),
                });
                level
                    .port_of
                    .insert(ei * 2 + if out { 0 } else { 1 }, level.ports.len() - 1);
            }
        }
    }

    let ordered = ports > 1 && ports <= MAX_ORDERED_PORTS && edges.len() <= MAX_ORDERED_EDGES;

    // Use a flat layout to coordinate node and port order across groups.
    let mut key = vec![f64::NAN; n];
    let mut flat_crossings = 0.0;
    let mut far: Option<Far> = None;
    let mut flat = order.len() > 1 && ordered;
    for level in &order {
        if level.dir != root_dir {
            flat = false;
        }
    }
    if flat {
        let vertical = is_vertical(root_dir);
        let mut leaf = vec![-1i32; n];
        let mut group = vec![-1i32; n];
        let mut lnodes: Vec<LNode> = Vec::new();
        let mut of: Vec<i32> = Vec::new();
        let mut parent: Vec<i32> = Vec::new();
        for i in 0..n {
            if !nodes[i].is_group {
                continue;
            }
            group[i] = parent.len() as i32;
            parent.push(-1);
        }
        for i in 0..n {
            let p = nodes[i].parent;
            if nodes[i].is_group {
                parent[group[i] as usize] = if p >= 0 { group[p as usize] } else { -1 };
            } else {
                leaf[i] = lnodes.len() as i32;
                lnodes.push(lnode(
                    if vertical { nodes[i].w } else { nodes[i].h },
                    if vertical { nodes[i].h } else { nodes[i].w },
                    NODE,
                ));
                of.push(if p >= 0 { group[p as usize] } else { -1 });
            }
        }
        let mut ledges: Vec<LEdge> = Vec::new();
        let mut ledge_of = vec![-1i32; edges.len()];
        for (ei, e) in edges.iter().enumerate() {
            if e.src == e.dst || leaf[e.src] < 0 || leaf[e.dst] < 0 {
                continue;
            }
            ledge_of[ei] = ledges.len() as i32;
            ledges.push(ledge(
                leaf[e.src] as usize,
                leaf[e.dst] as usize,
                e.minlen,
                if vertical { e.label_w } else { e.label_h },
                if vertical { e.label_h } else { e.label_w },
            ));
        }
        let flat_opt = LayeredOptions {
            groups: Some((of, parent)),
            order_only: true,
            ..opt.clone()
        };
        let flat_layout = engine::layered(&mut lnodes, &mut ledges, &flat_opt);
        flat_crossings = jmin(flat_layout.crossings, flat_layout.declared);
        let mut sum = vec![0f64; n];
        let mut count = vec![0i32; n];
        let mut last = vec![-1i32; n];
        for i in 0..n {
            if leaf[i] < 0 {
                continue;
            }
            let ln = &lnodes[leaf[i] as usize];
            key[i] = ln.x;
            let mut p = nodes[i].parent;
            while p >= 0 {
                sum[p as usize] += key[i];
                count[p as usize] += 1;
                last[p as usize] = last[p as usize].max(ln.rank);
                p = nodes[p as usize].parent;
            }
        }
        for i in 0..n {
            if count[i] > 0 {
                key[i] = sum[i] / count[i] as f64;
            }
        }
        far = Some(Far {
            ledge_of,
            points: ledges.into_iter().map(|e| e.points).collect(),
            last,
        });
    }

    let mut cx = Ctx {
        nodes,
        edges,
        order,
        level_of,
        local: vec![0; n],
        key,
        keyed: false,
        far,
        ordered,
        opt,
        laid: HashMap::new(),
        total: CompoundResult::default(),
    };

    // The flat layout ignores group boxes, so independent ordering may yield
    // fewer crossings.
    let style = style_of(opt);
    cx.keyed = flat;
    cx.place();
    let mut crossings: i64 = -1;
    if flat {
        crossings = route_crossings(cx.nodes, cx.edges, style);
        if crossings as f64 > flat_crossings * FLAT_SLACK + FLAT_SPARE {
            let first = snapshot(cx.nodes, cx.edges, &cx.order, cx.total);
            cx.keyed = false;
            cx.place();
            let own = route_crossings(cx.nodes, cx.edges, style);
            if own >= crossings {
                cx.keyed = true;
                cx.total = restore(first, cx.nodes, cx.edges, &mut cx.order);
            } else {
                crossings = own;
            }
        }
    }

    // Refine port order using routes outside each group.
    if cx.keyed == flat && ordered {
        let mut again = false;
        let mut seen: Vec<(f64, f64)> = Vec::new();
        for q in 0..cx.order.len() {
            let level = &mut cx.order[q];
            if level.id < 0 {
                continue;
            }
            let bx_ = &cx.nodes[level.id as usize];
            let vertical = is_vertical(level.dir);
            let end = opposite(start_side(level.dir));
            seen.clear();
            let (lx, ly) = (level.x, level.y);
            for port in level.ports.iter_mut() {
                if port.side != end {
                    continue;
                }
                let route = &cx.edges[port.e].route;
                let bx = lx + port.px;
                let by = ly + port.py;
                let mut at: isize = -1;
                let mut k = 0;
                while k < route.len() && (at < 0 || port.out) {
                    if (route[k] - bx).abs() < 0.01 && (route[k + 1] - by).abs() < 0.01 {
                        at = k as isize;
                    }
                    k += 3;
                }
                if at < 0 {
                    continue;
                }
                let a = if vertical { 0 } else { 1 };
                let at = at as usize;
                let stepd: isize = if port.out { 3 } else { -3 };
                let mut next = at as isize + stepd;
                while next >= 0
                    && (next as usize) < route.len()
                    && (route[next as usize + a] - route[at + a]).abs() < IN_LINE
                {
                    next += stepd;
                }
                if next < 0 || next as usize >= route.len() {
                    continue;
                }
                port.hint = route[next as usize + a]
                    - if vertical {
                        bx_.x - bx_.w / 2.0
                    } else {
                        bx_.y - bx_.h / 2.0
                    };
                seen.push((if vertical { port.px } else { port.py }, port.hint));
            }
            seen.sort_by(|p, q| engine::js_order(p.0 - q.0));
            for i in 1..seen.len() {
                if seen[i - 1].1 > seen[i].1 {
                    again = true;
                }
            }
        }
        if again {
            let before = if crossings >= 0 {
                crossings
            } else {
                route_crossings(cx.nodes, cx.edges, style)
            };
            if before > 0 {
                let first = snapshot(cx.nodes, cx.edges, &cx.order, cx.total);
                cx.place();
                if route_crossings(cx.nodes, cx.edges, style) >= before {
                    cx.total = restore(first, cx.nodes, cx.edges, &mut cx.order);
                }
            }
        }
    }

    let total = cx.total;
    let nodes = cx.nodes;
    let edges = cx.edges;
    for &ei in &stray {
        let (a, b) = (&nodes[edges[ei].src], &nodes[edges[ei].dst]);
        let (ax, ay, bx, by) = (a.x, a.y, b.x, b.y);
        let e = &mut edges[ei];
        e.route = vec![ax, ay, 0.0, bx, by, 0.0];
        e.label_x = (ax + bx) / 2.0;
        e.label_y = (ay + by) / 2.0;
    }
    for &ei in &loops {
        let node = &nodes[edges[ei].src];
        let (x, y, w) = (node.x, node.y, node.w);
        let e = &mut edges[ei];
        e.label_x = x + w / 2.0 + 28.0 + e.label_w / 2.0;
        e.label_y = y;
    }
    total
}
