//! Ports `packages/core/src/layout/compass/route.ts` of Mermaid 13.0.0:
//! `compass`'s orthogonal router, label spots clear of nodes, and the
//! detours that slide runs off nodes and other edges (D507, D720, D721).

use super::metrics as m;
use crate::v13::core::layout::layered::layered::{jmax, jmin};
use crate::v13::core::layout::types::{Point, RoutePoint};
use std::cmp::Ordering;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Rect {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}

/// An end: where it is, its side's outward normal, and the box the route
/// stays out of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Port {
    pub x: f64,
    pub y: f64,
    pub dx: f64,
    pub dy: f64,
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}

impl Port {
    pub fn rect(&self) -> Rect {
        Rect {
            x0: self.x0,
            y0: self.y0,
            x1: self.x1,
            y1: self.y1,
        }
    }
}

pub(crate) fn rect_hits(a: &Rect, b: &Rect) -> bool {
    a.x0 < b.x1 && b.x0 < a.x1 && a.y0 < b.y1 && b.y0 < a.y1
}

/// A JavaScript comparator's result as an ordering (NaN counts as equal).
pub(crate) fn js_cmp(v: f64) -> Ordering {
    if v < 0.0 {
        Ordering::Less
    } else if v > 0.0 {
        Ordering::Greater
    } else {
        Ordering::Equal
    }
}

const OFFSET: f64 = 33554432.0; // 2^25
const SPAN: f64 = 67108864.0; // 2^26
/// A rect or query over more buckets than this is matched against every
/// rect instead (same answer: the first-added rect it overlaps), so a huge
/// box cannot make the bucket loops run for ever.
const MAX_BUCKETS: f64 = 4096.0;

/// Rects bucketed by a uniform grid of `cell`-sized squares (`Space`).
pub(crate) struct Space {
    cell: f64,
    pub rects: Vec<Rect>,
    owners: Vec<i64>,
    buckets: HashMap<u64, Vec<usize>>,
    big: Vec<usize>,
}

impl Space {
    pub fn new(cell: f64) -> Space {
        Space {
            cell: if cell > 0.0 && cell.is_finite() {
                cell
            } else {
                1.0
            },
            rects: Vec::new(),
            owners: Vec::new(),
            buckets: HashMap::new(),
            big: Vec::new(),
        }
    }

    fn span(&self, r: &Rect) -> [f64; 4] {
        let c = self.cell;
        [
            (r.x0 / c).floor(),
            (r.y0 / c).floor(),
            (r.x1 / c).floor(),
            (r.y1 / c).floor(),
        ]
    }

    fn key(cx: f64, cy: f64) -> u64 {
        ((cx + OFFSET) * SPAN + cy + OFFSET).to_bits()
    }

    /// How many buckets a span covers, or None when its loops never run.
    fn count([cx0, cy0, cx1, cy1]: [f64; 4]) -> Option<f64> {
        if cx0 <= cx1 && cy0 <= cy1 {
            Some((cx1 - cx0 + 1.0) * (cy1 - cy0 + 1.0))
        } else {
            None
        }
    }

    pub fn add(&mut self, r: Rect, owner: i64) {
        let k = self.rects.len();
        self.rects.push(r);
        self.owners.push(owner);
        let span = self.span(&r);
        match Self::count(span) {
            None => {}
            Some(n) if n > MAX_BUCKETS => self.big.push(k),
            Some(_) => {
                let [cx0, cy0, cx1, cy1] = span;
                let mut cx = cx0;
                while cx <= cx1 {
                    let mut cy = cy0;
                    while cy <= cy1 {
                        self.buckets.entry(Self::key(cx, cy)).or_default().push(k);
                        cy += 1.0;
                    }
                    cx += 1.0;
                }
            }
        }
    }

    /// The first-added rect `r` overlaps, other than those `skip` says.
    pub fn hit_by(&self, r: &Rect, skip: &dyn Fn(i64, &Rect) -> bool) -> Option<Rect> {
        let mut best: Option<usize> = None;
        let consider = |k: usize, best: &mut Option<usize>| {
            if best.is_none_or(|b| k < b) {
                let rect = &self.rects[k];
                if rect_hits(rect, r) && !skip(self.owners[k], rect) {
                    *best = Some(k);
                }
            }
        };
        let span = self.span(r);
        match Self::count(span) {
            None => return None,
            Some(n) if n > MAX_BUCKETS => {
                for k in 0..self.rects.len() {
                    // Only rects that bucket somewhere can be found.
                    if Self::count(self.span(&self.rects[k])).is_some() {
                        consider(k, &mut best);
                    }
                }
            }
            Some(_) => {
                let [cx0, cy0, cx1, cy1] = span;
                let mut cx = cx0;
                while cx <= cx1 {
                    let mut cy = cy0;
                    while cy <= cy1 {
                        if let Some(list) = self.buckets.get(&Self::key(cx, cy)) {
                            for &k in list {
                                consider(k, &mut best);
                            }
                        }
                        cy += 1.0;
                    }
                    cx += 1.0;
                }
                for &k in &self.big {
                    consider(k, &mut best);
                }
            }
        }
        best.map(|k| self.rects[k])
    }

    /// `hit(r, skip)` with an owner to skip (-2: none).
    pub fn hit(&self, r: &Rect, skip: i64) -> Option<Rect> {
        self.hit_by(r, &|o, _| o == skip)
    }
}

fn turn(s: &Port, e: &Port) -> Vec<f64> {
    let stub = m::STUB;
    let cx = if s.dx != 0.0 { e.x } else { s.x };
    let cy = if s.dx != 0.0 { s.y } else { e.y };
    if (cx - s.x) * s.dx + (cy - s.y) * s.dy > 0.0 && (cx - e.x) * e.dx + (cy - e.y) * e.dy > 0.0 {
        return vec![s.x, s.y, cx, cy, e.x, e.y];
    }
    let s1x = s.x + s.dx * stub;
    let s1y = s.y + s.dy * stub;
    let e1x = e.x + e.dx * stub;
    let e1y = e.y + e.dy * stub;
    if s.dx != 0.0 {
        vec![s.x, s.y, s1x, s1y, s1x, e1y, e1x, e1y, e.x, e.y]
    } else {
        vec![s.x, s.y, s1x, s1y, e1x, s1y, e1x, e1y, e.x, e.y]
    }
}

fn facing(s: &Port, e: &Port, offset: f64) -> Vec<f64> {
    if offset.abs() < 0.5 {
        return vec![s.x, s.y, e.x, e.y];
    }
    if s.dx != 0.0 {
        let lo = if s.dx > 0.0 { s.x1 } else { e.x1 };
        let hi = if s.dx > 0.0 { e.x0 } else { s.x0 };
        let mx = if lo < hi {
            (lo + hi) / 2.0
        } else {
            (s.x + e.x) / 2.0
        };
        return vec![s.x, s.y, mx, s.y, mx, e.y, e.x, e.y];
    }
    let lo = if s.dy > 0.0 { s.y1 } else { e.y1 };
    let hi = if s.dy > 0.0 { e.y0 } else { s.y0 };
    let my = if lo < hi {
        (lo + hi) / 2.0
    } else {
        (s.y + e.y) / 2.0
    };
    vec![s.x, s.y, s.x, my, e.x, my, e.x, e.y]
}

fn alike(s: &Port, e: &Port) -> Vec<f64> {
    let stub = m::STUB;
    if s.dx != 0.0 {
        let x = if s.dx > 0.0 {
            jmax(s.x, e.x) + stub
        } else {
            jmin(s.x, e.x) - stub
        };
        return vec![s.x, s.y, x, s.y, x, e.y, e.x, e.y];
    }
    let y = if s.dy > 0.0 {
        jmax(s.y, e.y) + stub
    } else {
        jmin(s.y, e.y) - stub
    };
    vec![s.x, s.y, s.x, y, e.x, y, e.x, e.y]
}

fn lane(a0: f64, a1: f64, b0: f64, b1: f64) -> f64 {
    let stub = m::STUB;
    if a1 + stub <= b0 {
        return (a1 + b0) / 2.0;
    }
    if b1 + stub <= a0 {
        return (b1 + a0) / 2.0;
    }
    jmax(a1, b1) + stub
}

fn around(s: &Port, e: &Port) -> Vec<f64> {
    let stub = m::STUB;
    let s1x = s.x + s.dx * stub;
    let s1y = s.y + s.dy * stub;
    let e1x = e.x + e.dx * stub;
    let e1y = e.y + e.dy * stub;
    if s.dx != 0.0 {
        let y = lane(s.y0, s.y1, e.y0, e.y1);
        return vec![s.x, s.y, s1x, s.y, s1x, y, e1x, y, e1x, e.y, e.x, e.y];
    }
    let x = lane(s.x0, s.x1, e.x0, e.x1);
    vec![s.x, s.y, s.x, s1y, x, s1y, x, e1y, e.x, e1y, e.x, e.y]
}

/// An orthogonal route from one port to another.
pub(crate) fn route(s: &Port, e: &Port) -> Vec<f64> {
    if s.dx * e.dx + s.dy * e.dy == 0.0 {
        return turn(s, e);
    }
    let offset = if s.dx != 0.0 { e.y - s.y } else { e.x - s.x };
    if s.dx == -e.dx && s.dy == -e.dy {
        if (e.x - s.x) * s.dx + (e.y - s.y) * s.dy > 0.0 {
            return facing(s, e, offset);
        }
    } else if offset.abs() >= 1.0 {
        return alike(s, e);
    }
    around(s, e)
}

/// Drops repeated points and joins runs that continue in a straight line.
pub(crate) fn simplify(p: &[f64]) -> Vec<f64> {
    let mut out = vec![p[0], p[1]];
    let mut i = 2;
    while i < p.len() {
        let x = p[i];
        let y = p[i + 1];
        let n = out.len();
        let same_x = (x - out[n - 2]).abs() < 0.01;
        let same_y = (y - out[n - 1]).abs() < 0.01;
        i += 2;
        if same_x && same_y {
            continue;
        }
        if n >= 4
            && ((same_x && (out[n - 4] - out[n - 2]).abs() < 0.01)
                || (same_y && (out[n - 3] - out[n - 1]).abs() < 0.01))
        {
            out[n - 2] = x;
            out[n - 1] = y;
        } else {
            out.push(x);
            out.push(y);
        }
    }
    out
}

/// Flat `[x, y, …]` to route points.
pub(crate) fn to_route(p: &[f64]) -> Vec<RoutePoint> {
    let mut out = Vec::with_capacity(p.len() / 2);
    let mut i = 0;
    while i < p.len() {
        let j = if i == 0 { 2 } else { i };
        // Past the end, `p[j + 1]` is undefined and the test is false.
        let flat = j + 1 < p.len()
            && (p[j - 1] - p[j + 1]).abs() < 0.01
            && (p[j - 2] - p[j]).abs() >= 0.01;
        out.push(RoutePoint {
            x: p[i],
            y: p[i + 1],
            h: flat,
        });
        i += 2;
    }
    out
}

fn away(v: f64, lo: f64, hi: f64) -> f64 {
    if v >= (lo + hi) / 2.0 {
        1.0
    } else {
        -1.0
    }
}

/// Where a `w` × `h` label centred at `at` sits clear of every node.
pub(crate) fn clear_spot(
    points: &[f64],
    at: Point,
    w: f64,
    h: f64,
    upright: bool,
    nodes: &Space,
) -> Point {
    let box_of = |p: Point| Rect {
        x0: p.x - w / 2.0,
        y0: p.y - h / 2.0,
        x1: p.x + w / 2.0,
        y1: p.y + h / 2.0,
    };
    let hit = |p: Point| nodes.hit(&box_of(p), -2);
    if hit(at).is_none() {
        return at;
    }
    let mut runs: Vec<usize> = Vec::new();
    let mut i = 0;
    while i + 3 < points.len() {
        runs.push(i);
        i += 2;
    }
    let length =
        |i: usize| (points[i] - points[i + 2]).abs() + (points[i + 1] - points[i + 3]).abs();
    runs.sort_by(|&a, &b| {
        let d = length(b) - length(a);
        if d != 0.0 && !d.is_nan() {
            js_cmp(d)
        } else {
            a.cmp(&b)
        }
    });
    for &i in &runs {
        if let Some(spot) = run_spot(points, i, w, h, &hit) {
            return spot;
        }
    }
    let mut p = at;
    let first = hit(p).expect("hit above");
    let dir = if upright {
        away(p.x, first.x0, first.x1)
    } else {
        away(p.y, first.y0, first.y1)
    };
    let clear = m::LABEL_CLEAR;
    while let Some(n) = hit(p) {
        if upright {
            p.x = if dir > 0.0 {
                n.x1 + w / 2.0 + clear
            } else {
                n.x0 - w / 2.0 - clear
            };
        } else {
            p.y = if dir > 0.0 {
                n.y1 + h / 2.0 + clear
            } else {
                n.y0 - h / 2.0 - clear
            };
        }
    }
    p
}

fn run_spot(
    points: &[f64],
    i: usize,
    w: f64,
    h: f64,
    hit: &dyn Fn(Point) -> Option<Rect>,
) -> Option<Point> {
    let vertical = (points[i] - points[i + 2]).abs() < 0.01;
    let off = (if vertical { w } else { h }) / 2.0 + m::LABEL_CLEAR;
    for t in [1.0 / 2.0, 1.0 / 4.0, 3.0 / 4.0, 1.0 / 8.0, 7.0 / 8.0] {
        let px = points[i] + (points[i + 2] - points[i]) * t;
        let py = points[i + 1] + (points[i + 3] - points[i + 1]) * t;
        for side in [0.0, 1.0, -1.0] {
            let p = if vertical {
                Point {
                    x: px + side * off,
                    y: py,
                }
            } else {
                Point {
                    x: px,
                    y: py + side * off,
                }
            };
            if hit(p).is_none() {
                return Some(p);
            }
        }
    }
    None
}

fn run_box(p: &[f64], k: usize) -> Rect {
    let (x0, x1) = if p[2 * k] < p[2 * k + 2] {
        (p[2 * k], p[2 * k + 2])
    } else {
        (p[2 * k + 2], p[2 * k])
    };
    let (y0, y1) = if p[2 * k + 1] < p[2 * k + 3] {
        (p[2 * k + 1], p[2 * k + 3])
    } else {
        (p[2 * k + 3], p[2 * k + 1])
    };
    Rect { x0, y0, x1, y1 }
}

/// `Math.sign`, NaN kept.
fn sign(v: f64) -> f64 {
    if v > 0.0 {
        1.0
    } else if v < 0.0 {
        -1.0
    } else {
        v
    }
}

fn run_way(p: &[f64], k: usize) -> f64 {
    sign(p[2 * k + 2] - p[2 * k] + p[2 * k + 3] - p[2 * k + 1])
}

fn kept(p: &[f64], q: &[f64], j: usize) -> bool {
    run_way(p, j) == 0.0 || run_way(q, j) == run_way(p, j)
}

fn elbows(p: &[f64]) -> Vec<f64> {
    let stub = m::STUB;
    let mut q = p.to_vec();
    let n = q.len();
    for (i, j) in [(n - 2, n - 4), (0, 2)] {
        let ux = sign(q[j] - q[i]);
        let uy = sign(q[j + 1] - q[i + 1]);
        if (q[j] - q[i]).abs() + (q[j + 1] - q[i + 1]).abs() <= stub {
            continue;
        }
        let x = q[i] + ux * stub;
        let y = q[i + 1] + uy * stub;
        let at = i.max(j);
        q.splice(at..at, [x, y, x, y]);
    }
    q
}

/// What a run of a route with box `r` lies on, if anything.
pub(crate) type Blocked<'a> = &'a dyn Fn(&Rect) -> Option<Rect>;

fn detour(p: &[f64], blocked: Blocked, fixes: &[bool]) -> Option<Vec<f64>> {
    if is_clear(p, blocked) {
        return None;
    }
    let mut out = elbows(p);
    let mut moved = false;
    let mut k = 1;
    // `out.length / 2 - 3`, re-read each turn: a slide keeps the length.
    while (k as f64) <= (out.len() / 2) as f64 - 3.0 {
        if let Some(b) = blocked(&run_box(&out, k)) {
            if let Some(q) = slid(&out, k, b, blocked, fixes) {
                out = q;
                moved = true;
            }
        }
        k += 1;
    }
    moved.then_some(out)
}

/// Whether no run of `p` is blocked.
pub(crate) fn is_clear(p: &[f64], blocked: Blocked) -> bool {
    let n = p.len() / 2;
    (0..n.saturating_sub(1)).all(|k| blocked(&run_box(p, k)).is_none())
}

/// `p` detoured past what `blocked` reports and simplified again, or `None`
/// when `p` stays as it is.
pub(crate) fn cleared(p: &[f64], blocked: Blocked, partial: bool) -> Option<Vec<f64>> {
    let fixes: &[bool] = if partial { &[true] } else { &[false, true] };
    let moved = detour(p, blocked, fixes)?;
    let q = simplify(&moved);
    if partial || is_clear(&q, blocked) {
        Some(q)
    } else {
        None
    }
}

/// Whether run boxes `a` and `b` run together along one line for longer
/// than a stub.
pub(crate) fn alongside(a: &Rect, b: &Rect) -> bool {
    let flat = a.y1 - a.y0 < 0.5 && b.y1 - b.y0 < 0.5 && (a.y0 - b.y0).abs() < 0.5;
    let upright = a.x1 - a.x0 < 0.5 && b.x1 - b.x0 < 0.5 && (a.x0 - b.x0).abs() < 0.5;
    if flat {
        return jmin(a.x1, b.x1) - jmax(a.x0, b.x0) > m::STUB;
    }
    upright && jmin(a.y1, b.y1) - jmax(a.y0, b.y0) > m::STUB
}

/// Folds the jog next to `port` into the port, in place (D721).
pub(crate) fn fold_jog(p: &mut [f64], port: &Port, last: bool) {
    if p.len() < 6 {
        return;
    }
    let i = if last { p.len() as i64 - 2 } else { 0 };
    let d: i64 = if last { -2 } else { 2 };
    let c: i64 = if port.dx != 0.0 { 1 } else { 0 };
    let at = |k: i64| p[k as usize];
    let v = at(i + 2 * d + c);
    let stub_out = (at(i + d + c) - at(i + c)).abs() < 0.01;
    let jog_across = (at(i + 2 * d + 1 - c) - at(i + d + 1 - c)).abs() < 0.01;
    let (lo, hi) = if c == 1 {
        (port.y0, port.y1)
    } else {
        (port.x0, port.x1)
    };
    if !stub_out || !jog_across || v <= lo || v >= hi {
        return;
    }
    p[(i + c) as usize] = v;
    p[(i + d + c) as usize] = v;
}

fn slid(p: &[f64], k: usize, b: Rect, blocked: Blocked, fixes: &[bool]) -> Option<Vec<f64>> {
    let flat = (p[2 * k + 1] - p[2 * k + 3]).abs() < 0.01;
    let at = p[2 * k + usize::from(flat)];
    let past = |r: &Rect, dir: f64, room: f64| -> f64 {
        let (lo, hi) = if flat { (r.y0, r.y1) } else { (r.x0, r.x1) };
        if dir > 0.0 {
            hi + room
        } else {
            lo - room
        }
    };
    let (gap, stub) = (m::GAP, m::STUB);
    let mut tries = [
        (1.0, gap / 2.0),
        (-1.0, gap / 2.0),
        (1.0, stub),
        (-1.0, stub),
    ];
    tries.sort_by(|u, v| js_cmp((past(&b, u.0, u.1) - at).abs() - (past(&b, v.0, v.1) - at).abs()));
    for &fix in fixes {
        for &(dir, room) in &tries {
            if let Some(q) = slide_run(p, k, b, blocked, &|r: &Rect| past(r, dir, room), fix) {
                return Some(q);
            }
        }
    }
    None
}

fn slide_run(
    p: &[f64],
    k: usize,
    b: Rect,
    blocked: Blocked,
    to: &dyn Fn(&Rect) -> f64,
    fix: bool,
) -> Option<Vec<f64>> {
    let c = usize::from((p[2 * k + 1] - p[2 * k + 3]).abs() < 0.01);
    let mut q = p.to_vec();
    let mut hit = Some(b);
    while let Some(h) = hit {
        let v = to(&h);
        q[2 * k + c] = v;
        q[2 * k + 2 + c] = v;
        hit = blocked(&run_box(&q, k));
    }
    if !kept(p, &q, k - 1) || !kept(p, &q, k + 1) {
        return None;
    }
    if fix {
        q = slid_neighbours(q, k, blocked);
    }
    [k - 1, k, k + 1]
        .iter()
        .all(|&j| blocked(&run_box(&q, j)).is_none())
        .then_some(q)
}

fn slid_neighbours(p: Vec<f64>, k: usize, blocked: Blocked) -> Vec<f64> {
    let last = p.len() as i64 / 2 - 2;
    let mut q = p;
    for j in [k as i64 - 1, k as i64 + 1] {
        let on = if j > 0 && j < last {
            blocked(&run_box(&q, j as usize))
        } else {
            None
        };
        if let Some(on) = on {
            if let Some(r) = slid(&q, j as usize, on, blocked, &[false]) {
                q = r;
            }
        }
    }
    q
}
