//! The C4 relation router (D455): a straight line where it crosses no other shape; past a
//! shape, an orthogonal elbow through a free lane, or a detour lane round the shapes in the way,
//! or a path through the channels between the shapes; ports spread along a side, reverse pairs
//! shifted apart, self-loops on the right side. Every comparison is charged to a work budget.
//!
//! Ports `packages/diagram-c4/src/layout/route.ts`. Outlines are compared by their `id`, as the
//! TypeScript compares the objects.

use std::cell::Cell;
use std::collections::HashMap;

use crate::v13::core::svg::escape::{js_max, js_min};

use super::channels::{channel_path, Port};
use super::layout::M;
use super::shapes::{hit, hit_rect, inside_along, port_box, sides_of, Form, Outline, Sides};

/// How a relation is drawn (`C4RouteKind`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RouteKind {
    Line,
    Bent,
    Loop,
}

/// A routed relation (`Route`).
#[derive(Debug, Clone)]
pub(crate) struct Route {
    pub kind: RouteKind,
    /// x, y pairs, from the outline of `a` to the outline of `b`.
    pub points: Vec<f64>,
    /// A self-loop's control points.
    pub controls: Option<Vec<f64>>,
    pub sdx: f64,
    pub sdy: f64,
    pub edx: f64,
    pub edy: f64,
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
    pub nx: f64,
    pub ny: f64,
    pub lean: f64,
    pub room: f64,
}

/// `Math.sign`.
pub(crate) fn sign(v: f64) -> f64 {
    if v > 0.0 {
        1.0
    } else if v < 0.0 {
        -1.0
    } else {
        v
    }
}

/// `Math.hypot` of two.
pub(crate) fn hypot(x: f64, y: f64) -> f64 {
    x.hypot(y)
}

/// `crosses`: whether a polyline crosses the rectangle.
pub(crate) fn crosses(points: &[f64], b: &Sides) -> bool {
    let mut i = 2;
    while i + 1 < points.len() {
        let (px, py) = (points[i - 2], points[i - 1]);
        if hit_rect(b, (px, py), (points[i] - px, points[i + 1] - py)) <= 1.0 {
            return true;
        }
        i += 2;
    }
    false
}

/// `lineOf`: the corners, or a self-loop's ends and control points.
pub(crate) fn line_of(points: &[f64], controls: Option<&[f64]>) -> Vec<f64> {
    match controls {
        Some(c) if c.len() >= 4 => {
            let mut out = Vec::with_capacity(4 + c.len());
            out.extend_from_slice(&points[..2]);
            out.extend_from_slice(c);
            out.extend_from_slice(&points[2..4]);
            out
        }
        _ => points.to_vec(),
    }
}

fn contains(outer: &Outline, inner: &Outline) -> bool {
    outer.x <= inner.x
        && outer.y <= inner.y
        && outer.x + outer.width >= inner.x + inner.width
        && outer.y + outer.height >= inner.y + inner.height
}

fn cx(b: &Outline) -> f64 {
    b.x + b.width / 2.0
}

fn cy(b: &Outline) -> f64 {
    b.y + b.height / 2.0
}

type Line = [f64; 4];

fn nearest_side(outer: &Outline, inner: &Outline) -> (f64, f64) {
    let left = inner.x - outer.x;
    let right = outer.x + outer.width - inner.x - inner.width;
    let top = inner.y - outer.y;
    let bottom = outer.y + outer.height - inner.y - inner.height;
    let least = js_min(js_min(left, right), js_min(top, bottom));
    if least == left || least == right {
        return (
            if least == left {
                outer.x
            } else {
                outer.x + outer.width
            },
            cy(inner),
        );
    }
    (
        cx(inner),
        if least == bottom {
            outer.y + outer.height
        } else {
            outer.y
        },
    )
}

fn unit_normal([px, py, qx, qy]: Line) -> (f64, f64) {
    let len = hypot(qx - px, qy - py);
    let len = if len == 0.0 || len.is_nan() { 1.0 } else { len };
    (-(qy - py) / len, (qx - px) / len)
}

fn nested_line(outer: &Outline, inner: &Outline, down: bool, shift: f64) -> Line {
    let (ox, oy) = nearest_side(outer, inner);
    let n = unit_normal([ox, oy, cx(inner), cy(inner)]);
    let s = if down { shift } else { -shift };
    let (sx, sy) = (ox + n.0 * s, oy + n.1 * s);
    let (ix, iy) = (cx(inner) + n.0 * s, cy(inner) + n.1 * s);
    let t = js_min(hit(inner, (sx, sy), (ix, iy)), 1.0);
    let mx = sx + (ix - sx) * t;
    let my = sy + (iy - sy) * t;
    if down {
        [sx, sy, mx, my]
    } else {
        [mx, my, sx, sy]
    }
}

fn base_line(oa: &Outline, ob: &Outline) -> Line {
    let a = port_box(oa);
    let b = port_box(ob);
    let x0 = js_max(a.x, b.x);
    let x1 = js_min(a.x + a.width, b.x + b.width);
    let y0 = js_max(a.y, b.y);
    let y1 = js_min(a.y + a.height, b.y + b.height);
    if x0 < x1 {
        return [(x0 + x1) / 2.0, cy(&a), (x0 + x1) / 2.0, cy(&b)];
    }
    if y0 < y1 {
        return [cx(&a), (y0 + y1) / 2.0, cx(&b), (y0 + y1) / 2.0];
    }
    [cx(&a), cy(&a), cx(&b), cy(&b)]
}

fn apart_line(a: &Outline, b: &Outline, shift: f64) -> Line {
    let [mut px, mut py, mut qx, mut qy] = base_line(a, b);
    let len = hypot(qx - px, qy - py);
    let len = if len == 0.0 || len.is_nan() { 1.0 } else { len };
    let nx = (-(qy - py) / len) * shift;
    let ny = ((qx - px) / len) * shift;
    let mut ta = hit(a, (qx + nx, qy + ny), (px + nx, py + ny));
    let mut tb = hit(b, (px + nx, py + ny), (qx + nx, qy + ny));
    if ta <= 1.0 && tb <= 1.0 {
        px += nx;
        py += ny;
        qx += nx;
        qy += ny;
    } else {
        [px, py, qx, qy] = [cx(a), cy(a), cx(b), cy(b)];
        ta = js_min(hit(a, (qx, qy), (px, py)), 1.0);
        tb = js_min(hit(b, (px, py), (qx, qy)), 1.0);
    }
    [
        qx + (px - qx) * ta,
        qy + (py - qy) * ta,
        px + (qx - px) * tb,
        py + (qy - py) * tb,
    ]
}

fn connect(a: &Outline, b: &Outline, shift: f64) -> Line {
    let down = contains(a, b);
    if down || contains(b, a) {
        return if down {
            nested_line(a, b, true, shift)
        } else {
            nested_line(b, a, false, shift)
        };
    }
    apart_line(a, b, shift)
}

/// `pairRoom`: how far the straight line between a and b can move to either side and still
/// meet both outlines.
pub(crate) fn pair_room(a: &Outline, b: &Outline) -> f64 {
    let down = contains(a, b);
    if down || contains(b, a) {
        let inner = if down { b } else { a };
        let middle = (cx(inner), cy(inner));
        let (ox, oy) = nearest_side(if down { a } else { b }, inner);
        let n = unit_normal([ox, oy, middle.0, middle.1]);
        let (u, v) = inside_along(inner, middle, n);
        return js_max(0.0, js_min(u, v) - M::PORT_INSET);
    }
    let line = base_line(a, b);
    let n = unit_normal(line);
    let (u, v) = inside_along(&port_box(a), (line[0], line[1]), n);
    let (s, t) = inside_along(&port_box(b), (line[2], line[3]), n);
    let reach = js_min(js_min(u, v), js_min(s, t));
    js_max(0.0, reach - M::PORT_INSET)
}

/// The sides of a box a line leaves or reaches (`SIDE`).
pub(crate) const LEFT: u8 = 0;
pub(crate) const RIGHT: u8 = 1;
pub(crate) const TOP: u8 = 2;
pub(crate) const BOTTOM: u8 = 3;

/// The router's work counter (`Work`).
pub(crate) struct Work {
    spent: Cell<f64>,
    budget: f64,
}

impl Work {
    pub(crate) fn new(budget: f64) -> Work {
        Work {
            spent: Cell::new(0.0),
            budget,
        }
    }

    pub(crate) fn charge(&self, n: f64) {
        self.spent.set(self.spent.get() + n);
    }

    pub(crate) fn done(&self) -> bool {
        self.spent.get() >= self.budget
    }
}

/// `Mark`.
struct Mark {
    upright: usize,
    level: usize,
    claims: [(usize, usize); 2],
}

/// What the routes so far take up (`Lanes`).
pub(crate) struct Lanes<'w> {
    upright: Vec<f64>,
    level: Vec<f64>,
    frames_upright: std::rc::Rc<Vec<f64>>,
    frames_level: std::rc::Rc<Vec<f64>>,
    taken: HashMap<usize, Vec<f64>>,
    pub work: &'w Work,
}

impl<'w> Lanes<'w> {
    pub(crate) fn new(work: &'w Work) -> Lanes<'w> {
        Lanes {
            upright: Vec::new(),
            level: Vec::new(),
            frames_upright: std::rc::Rc::new(Vec::new()),
            frames_level: std::rc::Rc::new(Vec::new()),
            taken: HashMap::new(),
            work,
        }
    }

    fn mark(&self, ends: [&Outline; 2]) -> Mark {
        let len = |o: &Outline| self.taken.get(&o.id).map_or(0, Vec::len);
        Mark {
            upright: self.upright.len(),
            level: self.level.len(),
            claims: [(ends[0].id, len(ends[0])), (ends[1].id, len(ends[1]))],
        }
    }

    fn fork(&self, m: &Mark) -> Lanes<'w> {
        let mut taken = self.taken.clone();
        for &(id, length) in &m.claims {
            let v = self
                .taken
                .get(&id)
                .map_or_else(Vec::new, |v| v[..length.min(v.len())].to_vec());
            taken.insert(id, v);
        }
        let out = Lanes {
            upright: self.upright[..m.upright].to_vec(),
            level: self.level[..m.level].to_vec(),
            frames_upright: self.frames_upright.clone(),
            frames_level: self.frames_level.clone(),
            taken,
            work: self.work,
        };
        self.work
            .charge((m.upright + m.level) as f64 / 3.0 + self.taken.len() as f64);
        out
    }

    fn adopt(&mut self, fork: Lanes<'w>) {
        self.upright = fork.upright;
        self.level = fork.level;
        self.taken = fork.taken;
    }

    fn near(&self, list: &[f64], gap: f64, at: f64, lo: f64, hi: f64) -> bool {
        self.work.charge(list.len() as f64 / 3.0);
        list.chunks_exact(3)
            .any(|s| (s[0] - at).abs() < gap && s[1] < hi && s[2] > lo)
    }

    pub(crate) fn free(&self, upright: bool, at: f64, a0: f64, a1: f64) -> bool {
        let lo = js_min(a0, a1);
        let hi = js_max(a0, a1);
        let (own, frames) = if upright {
            (&self.upright, &self.frames_upright)
        } else {
            (&self.level, &self.frames_level)
        };
        !self.near(own, M::NEAR, at, lo, hi) && !self.near(frames, M::FRAME_NEAR, at, lo, hi)
    }

    fn free_path(&self, points: &[f64]) -> bool {
        let mut i = 2;
        while i + 1 < points.len() {
            let (px, py, qx, qy) = (points[i - 2], points[i - 1], points[i], points[i + 1]);
            let clear = if px == qx {
                self.free(true, px, py, qy)
            } else {
                py != qy || self.free(false, py, px, qx)
            };
            if !clear {
                return false;
            }
            i += 2;
        }
        true
    }

    fn crossings(&self, points: &[f64]) -> f64 {
        let mut count = 0.0;
        let mut i = 2;
        while i + 1 < points.len() {
            let upright = points[i] == points[i - 2];
            let at = if upright { points[i] } else { points[i + 1] };
            let (u, v) = if upright {
                (points[i - 1], points[i + 1])
            } else {
                (points[i - 2], points[i])
            };
            let lo = js_min(u, v);
            let hi = js_max(u, v);
            let list = if upright { &self.level } else { &self.upright };
            self.work.charge(list.len() as f64 / 3.0);
            for s in list.chunks_exact(3) {
                if s[0] > lo && s[0] < hi && s[1] < at && s[2] > at {
                    count += 1.0;
                }
            }
            i += 2;
        }
        count
    }

    pub(crate) fn frame(&mut self, b: &Outline) {
        let (x, y, w, h) = (b.x, b.y, b.width, b.height);
        std::rc::Rc::make_mut(&mut self.frames_upright).extend_from_slice(&[
            x,
            y,
            y + h,
            x + w,
            y,
            y + h,
        ]);
        std::rc::Rc::make_mut(&mut self.frames_level).extend_from_slice(&[
            y,
            x,
            x + w,
            y + h,
            x,
            x + w,
        ]);
    }

    fn take(&mut self, points: &[f64]) {
        let mut i = 2;
        while i + 1 < points.len() {
            if points[i] == points[i - 2] {
                self.upright.extend_from_slice(&[
                    points[i],
                    js_min(points[i - 1], points[i + 1]),
                    js_max(points[i - 1], points[i + 1]),
                ]);
            } else if points[i + 1] == points[i - 1] {
                self.level.extend_from_slice(&[
                    points[i + 1],
                    js_min(points[i - 2], points[i]),
                    js_max(points[i - 2], points[i]),
                ]);
            }
            i += 2;
        }
    }

    /// Where on one side of a shape a line can leave or arrive, nearest `want` first.
    fn ports(&self, b: &Outline, side: u8, want: f64, lo: f64, hi: f64) -> Vec<f64> {
        let used: &[f64] = self.taken.get(&b.id).map_or(&[], Vec::as_slice);
        let mut out = Vec::new();
        let mut k = 0;
        while k < M::PORT_TRIES && out.len() < M::PORT_CANDIDATES {
            let dir = if k & 1 == 1 { 1.0 } else { -1.0 };
            let at = want + dir * k.div_ceil(2) as f64 * M::PORT_STEP;
            k += 1;
            if at < lo || at > hi {
                continue;
            }
            let clear = !used
                .chunks_exact(2)
                .any(|u| u[0] == side as f64 && (u[1] - at).abs() < M::PORT_STEP);
            if clear {
                out.push(at);
            }
        }
        if out.is_empty() {
            out.push(want);
        }
        out
    }

    /// The stretches taken so far.
    pub(crate) fn stretches(&self) -> (&[f64], &[f64]) {
        (&self.upright, &self.level)
    }

    fn claim(&mut self, b: &Outline, side: u8, at: f64) {
        self.taken
            .entry(b.id)
            .or_default()
            .extend_from_slice(&[side as f64, at]);
    }
}

/// `clearOf`: whether a polyline crosses none of `others` but the ends.
fn clear_of(points: &[f64], others: &[Outline], a: &Outline, b: &Outline, work: &Work) -> bool {
    work.charge(others.len() as f64);
    for o in others {
        if o.id != a.id && o.id != b.id && crosses(points, &sides_of(o)) {
            return false;
        }
    }
    true
}

fn manhattan(points: &[f64]) -> f64 {
    let mut length = 0.0;
    let mut i = 2;
    while i + 1 < points.len() {
        length += (points[i] - points[i - 2]).abs() + (points[i + 1] - points[i - 1]).abs();
        i += 2;
    }
    length
}

/// `keepsApart`: whether a path keeps `near` from every one of `boxes`.
fn keeps_apart(points: &[f64], boxes: &[&Outline], work: &Work) -> bool {
    work.charge(boxes.len() as f64);
    boxes.iter().all(|b| {
        let s = sides_of(b);
        let mut i = 2;
        while i + 1 < points.len() {
            let (px, py, qx, qy) = (points[i - 2], points[i - 1], points[i], points[i + 1]);
            let dx = js_max(js_max(s.x0 - js_max(px, qx), 0.0), js_min(px, qx) - s.x1);
            let dy = js_max(js_max(s.y0 - js_max(py, qy), 0.0), js_min(py, qy) - s.y1);
            if hypot(dx, dy) < M::NEAR {
                return false;
            }
            i += 2;
        }
        true
    })
}

/// `bent`: a route with corners; `along` is the stretch its label sits on.
fn bent(points: Vec<f64>, along: usize, nx: f64, lean: f64, room: f64) -> Route {
    let n = points.len();
    Route {
        kind: RouteKind::Bent,
        sdx: -sign(points[2] - points[0]),
        sdy: -sign(points[3] - points[1]),
        edx: sign(points[n - 2] - points[n - 4]),
        edy: sign(points[n - 1] - points[n - 3]),
        x0: points[along],
        y0: points[along + 1],
        x1: points[along + 2],
        y1: points[along + 3],
        nx,
        ny: 0.0,
        lean,
        room,
        points,
        controls: None,
    }
}

/// `across`: lanes across the gap from lo to hi, the middle first.
fn across(lo: f64, hi: f64) -> Vec<f64> {
    let mut out = Vec::new();
    let mid = (lo + hi) / 2.0;
    let step = js_max(M::LANE_STEP, (hi - lo) / M::LANE_SPLIT);
    for k in 0..M::ACROSS_TRIES {
        let dir = if k & 1 == 1 { 1.0 } else { -1.0 };
        let at = mid + dir * k.div_ceil(2) as f64 * step;
        if at >= lo + M::NEAR && at <= hi - M::NEAR {
            out.push(at);
        }
    }
    out
}

/// `portsOn`.
fn ports_on(lanes: &Lanes<'_>, b: &Outline, side: u8, want: f64) -> Vec<f64> {
    let upright = side == LEFT || side == RIGHT;
    let port = if upright { port_box(b) } else { *b };
    let (lo, hi) = if upright {
        (port.y + M::PORT_INSET, port.y + port.height - M::PORT_INSET)
    } else {
        (port.x + M::PORT_INSET, port.x + port.width - M::PORT_INSET)
    };
    lanes.ports(b, side, js_min(hi, js_max(lo, want)), lo, hi)
}

/// One try of a lane between two ports (`tryLane`).
type TryLane<'a> = dyn FnMut(f64, f64, f64, &mut Option<Best>, &mut usize) + 'a;

struct Best {
    points: Vec<f64>,
    cost: f64,
    upright: bool,
    sides: (u8, u8),
}

/// `elbow`.
fn elbow(a: &Outline, b: &Outline, others: &[Outline], lanes: &mut Lanes<'_>) -> Option<Route> {
    let (ax, ay, bx, by) = (cx(a), cy(a), cx(b), cy(b));
    let rest: Vec<&Outline> = others
        .iter()
        .filter(|o| o.id != a.id && o.id != b.id)
        .collect();
    let mut best: Option<Best> = None;
    let mut serial = 0usize;
    let sweep = |apart: bool, best: &mut Option<Best>, serial: &mut usize| {
        let consider = |points: Vec<f64>,
                        upright: bool,
                        sides: (u8, u8),
                        best: &mut Option<Best>,
                        serial: &mut usize| {
            if lanes.work.done() {
                return;
            }
            if !clear_of(&points, others, a, b, lanes.work) {
                return;
            }
            if !lanes.free_path(&points) || (apart && !keeps_apart(&points, &rest, lanes.work)) {
                return;
            }
            let cost = lanes.crossings(&points) * M::ELBOW_CROSSING_COST + manhattan(&points);
            if best.as_ref().is_none_or(|bst| cost < bst.cost) {
                *best = Some(Best {
                    points,
                    cost,
                    upright,
                    sides,
                });
                *serial += 1;
            }
        };
        // Each pair of ports in turn, with each lane across the gap: the first pair with a
        // clear lane wins.
        let search = |ports0: &[f64],
                      ports1: &[f64],
                      lanes_across: &[f64],
                      try_lane: &mut TryLane<'_>,
                      best: &mut Option<Best>,
                      serial: &mut usize| {
            for &p0 in ports0 {
                for &p1 in ports1 {
                    let before = *serial;
                    for &lane in lanes_across {
                        try_lane(p0, p1, lane, best, serial);
                        if *serial != before {
                            return;
                        }
                    }
                }
            }
        };
        if a.x + a.width <= b.x || b.x + b.width <= a.x {
            let right = bx > ax;
            let down = sign(by - ay);
            let sides = if right { (RIGHT, LEFT) } else { (LEFT, RIGHT) };
            let p0 = ports_on(lanes, a, sides.0, ay + (down * a.height) / 4.0);
            let p1 = ports_on(lanes, b, sides.1, by - (down * b.height) / 4.0);
            let gap = if right {
                across(a.x + a.width, b.x)
            } else {
                across(b.x + b.width, a.x)
            };
            search(
                &p0,
                &p1,
                &gap,
                &mut |y0, y1, lane, best, serial| {
                    let x0 = lane + (ax - lane) * js_min(hit(a, (lane, y0), (ax, y0)), 1.0);
                    let x1 = lane + (bx - lane) * js_min(hit(b, (lane, y1), (bx, y1)), 1.0);
                    consider(
                        vec![x0, y0, lane, y0, lane, y1, x1, y1],
                        true,
                        sides,
                        best,
                        serial,
                    );
                },
                best,
                serial,
            );
        }
        if a.y + a.height <= b.y || b.y + b.height <= a.y {
            let below = by > ay;
            let sideways = sign(bx - ax);
            let sides = if below { (BOTTOM, TOP) } else { (TOP, BOTTOM) };
            let p0 = ports_on(lanes, a, sides.0, ax + (sideways * a.width) / 4.0);
            let p1 = ports_on(lanes, b, sides.1, bx - (sideways * b.width) / 4.0);
            let gap = if below {
                across(a.y + a.height, b.y)
            } else {
                across(b.y + b.height, a.y)
            };
            search(
                &p0,
                &p1,
                &gap,
                &mut |x0, x1, lane, best, serial| {
                    let y0 = lane + (ay - lane) * js_min(hit(a, (x0, lane), (x0, ay)), 1.0);
                    let y1 = lane + (by - lane) * js_min(hit(b, (x1, lane), (x1, by)), 1.0);
                    consider(
                        vec![x0, y0, x0, lane, x1, lane, x1, y1],
                        false,
                        sides,
                        best,
                        serial,
                    );
                },
                best,
                serial,
            );
        }
    };
    sweep(true, &mut best, &mut serial);
    if best.is_none() {
        sweep(false, &mut best, &mut serial);
    }
    let Best {
        points,
        upright,
        sides,
        ..
    } = best?;
    lanes.take(&points);
    lanes.claim(a, sides.0, if upright { points[1] } else { points[0] });
    lanes.claim(b, sides.1, if upright { points[7] } else { points[6] });
    Some(bent(
        points,
        2,
        0.0,
        0.0,
        if upright { M::NARROW } else { M::WIDE },
    ))
}

/// A self-loop's place among the self-loops on its shape (`LoopPlace`).
#[derive(Debug, Clone, Copy)]
pub(crate) struct LoopPlace {
    pub nth: usize,
    pub count: usize,
}

fn loop_stretch(a: &Outline, count: usize) -> (f64, f64) {
    if count == 1 {
        return (cy(a), js_max(0.0, a.height / 2.0 - M::LOOP_SPREAD_INSET));
    }
    let at = (a.x + a.width - M::SHAPE_RADIUS, cy(a));
    let (up, down) = inside_along(a, at, (0.0, 1.0));
    (
        cy(a) + (down - up) / 2.0,
        js_max(0.0, (up + down) / 2.0 - M::LOOP_SPREAD_INSET),
    )
}

/// `loop`: a self-loop on the right side of `a`.
fn self_loop(a: &Outline, place: LoopPlace) -> Route {
    let (nth, count) = (place.nth as f64, place.count as f64);
    let (middle, half) = loop_stretch(a, place.count);
    let spread = js_min(half / (2.0 * count - 1.0), M::LOOP_SPREAD);
    let x = a.x + a.width;
    let y = middle + (4.0 * nth - 2.0 * (count - 1.0)) * spread;
    let far = x + M::LOOP;
    let end_at = |yy: f64| far + (cx(a) - far) * js_min(hit(a, (far, yy), (cx(a), yy)), 1.0);
    let sx = end_at(y - spread);
    let ex = end_at(y + spread);
    let len = hypot(M::LOOP, spread);
    let len = if len == 0.0 || len.is_nan() { 1.0 } else { len };
    let ux = M::LOOP / len;
    let uy = spread / len;
    Route {
        kind: RouteKind::Loop,
        points: vec![sx, y - spread, ex, y + spread],
        controls: Some(vec![far, y - spread * 2.0, far, y + spread * 2.0]),
        sdx: -ux,
        sdy: uy,
        edx: -ux,
        edy: -uy,
        x0: far + M::LOOP_LABEL_GAP,
        y0: y,
        x1: far + M::LOOP_LABEL_GAP,
        y1: y,
        nx: 1.0,
        ny: 0.0,
        lean: 0.0,
        room: M::LOOP_ROOM,
    }
}

/// `RouteOptions`.
pub(crate) struct RouteOptions<'o> {
    pub shift: f64,
    pub loop_place: Option<LoopPlace>,
    pub others: Option<&'o [Outline]>,
    pub headers: &'o [Outline],
}

/// `route`: routes a relation from a to b.
pub(crate) fn route(a: &Outline, b: &Outline, o: RouteOptions<'_>, lanes: &mut Lanes<'_>) -> Route {
    if a.id == b.id {
        return self_loop(a, o.loop_place.unwrap_or(LoopPlace { nth: 0, count: 1 }));
    }
    let shift = o.shift;
    let along = |blocks: Option<&[Outline]>, on: &mut Lanes<'_>| -> Route {
        let line = connect(a, b, shift);
        if let Some(blocks) = blocks {
            if let Some(r) = around(a, b, blocks, on, line, shift) {
                return r;
            }
        }
        straight(line, shift, on)
    };
    let mark = lanes.mark([a, b]);
    let plain = along(o.others, lanes);
    let Some(others) = o.others else {
        return plain;
    };
    if lanes.work.done() || clear_of(&plain.points, o.headers, a, b, lanes.work) {
        return plain;
    }
    let mut trial = lanes.fork(&mark);
    let mut all = Vec::with_capacity(others.len() + o.headers.len());
    all.extend_from_slice(others);
    all.extend_from_slice(o.headers);
    let steered = along(Some(&all), &mut trial);
    if !steers_clear(&steered, a, b, others, o.headers, lanes.work) {
        return plain;
    }
    lanes.adopt(trial);
    steered
}

/// `steersClear`.
fn steers_clear(
    r: &Route,
    a: &Outline,
    b: &Outline,
    others: &[Outline],
    headers: &[Outline],
    work: &Work,
) -> bool {
    if !clear_of(&r.points, headers, a, b, work) || !clear_of(&r.points, others, a, b, work) {
        return false;
    }
    let rest: Vec<&Outline> = others
        .iter()
        .filter(|o| o.id != a.id && o.id != b.id)
        .collect();
    r.kind == RouteKind::Line || keeps_apart(&r.points, &rest, work)
}

fn grown(b: &Outline, by: f64) -> Sides {
    let s = sides_of(b);
    Sides {
        x0: s.x0 - by,
        y0: s.y0 - by,
        x1: s.x1 + by,
        y1: s.y1 + by,
    }
}

/// `pastHeaders`.
fn past_headers(
    a: &Outline,
    b: &Outline,
    others: &[Outline],
    lanes: &Lanes<'_>,
    shift: f64,
    in_the_way: &dyn Fn(&Outline) -> bool,
) -> Option<Line> {
    if shift != 0.0
        || others
            .iter()
            .any(|o| o.form != Form::Header && in_the_way(o))
    {
        return None;
    }
    let room = pair_room(a, b);
    let rest: Vec<&Outline> = others
        .iter()
        .filter(|o| o.id != a.id && o.id != b.id)
        .collect();
    let mut k = 1usize;
    while !lanes.work.done() && k.div_ceil(2) as f64 * M::LANE_STEP <= room {
        let dir = if k & 1 == 1 { 1.0 } else { -1.0 };
        let line = connect(a, b, dir * k.div_ceil(2) as f64 * M::LANE_STEP);
        lanes.work.charge(rest.len() as f64);
        if rest.iter().all(|o| !crosses(&line, &grown(o, M::NEAR))) && lanes.free_path(&line) {
            return Some(line);
        }
        k += 1;
    }
    None
}

/// `around`: the way round the shapes in the way of the straight line from a to b.
fn around(
    a: &Outline,
    b: &Outline,
    others: &[Outline],
    lanes: &mut Lanes<'_>,
    line: Line,
    shift: f64,
) -> Option<Route> {
    let [sx, sy, ex, ey] = line;
    let in_the_way = |o: &Outline| {
        o.id != a.id && o.id != b.id && hit_rect(&sides_of(o), (sx, sy), (ex - sx, ey - sy)) <= 1.0
    };
    lanes.work.charge(others.len() as f64);
    if contains(a, b) || contains(b, a) || !others.iter().any(in_the_way) {
        return None;
    }
    if let Some(past) = past_headers(a, b, others, lanes, shift, &in_the_way) {
        return Some(straight(past, 0.0, lanes));
    }
    let upright = sx == ex;
    if upright || sy == ey {
        return Some(detour(a, b, others, lanes, upright, line, &in_the_way));
    }
    if let Some(r) = elbow(a, b, others, lanes) {
        return Some(r);
    }
    channel(a, b, others, lanes)
}

/// `straight`.
fn straight(line: Line, shift: f64, lanes: &mut Lanes<'_>) -> Route {
    let [sx, sy, ex, ey] = line;
    let len = hypot(ex - sx, ey - sy);
    let len = if len == 0.0 || len.is_nan() { 1.0 } else { len };
    let dx = (ex - sx) / len;
    let dy = (ey - sy) / len;
    if sx == ex || sy == ey {
        lanes.take(&line);
    }
    Route {
        kind: RouteKind::Line,
        points: vec![sx, sy, ex, ey],
        controls: None,
        sdx: -dx,
        sdy: -dy,
        edx: dx,
        edy: dy,
        x0: sx,
        y0: sy,
        x1: ex,
        y1: ey,
        nx: sign(shift) * -dy,
        ny: sign(shift) * dx,
        lean: 0.0,
        room: if dx.abs() > dy.abs() {
            M::NARROW
        } else {
            M::WIDE
        },
    }
}

fn detour_side(upright: bool, forward: bool) -> u8 {
    match (upright, forward) {
        (true, true) => RIGHT,
        (true, false) => LEFT,
        (false, true) => BOTTOM,
        (false, false) => TOP,
    }
}

struct Way {
    points: Vec<f64>,
    side: u8,
    p0: f64,
    p1: f64,
    step: usize,
}

/// `detour`: an upright or level line past shapes: a lane round them on one side.
fn detour(
    a: &Outline,
    b: &Outline,
    others: &[Outline],
    lanes: &mut Lanes<'_>,
    upright: bool,
    line: Line,
    in_the_way: &dyn Fn(&Outline) -> bool,
) -> Route {
    let [sx, sy, ex, ey] = line;
    let lane_on = |forward: bool, lanes: &Lanes<'_>| -> f64 {
        let mut lane = if forward {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        };
        let mut widen = |o: &Outline| {
            let edge = if upright { o.x } else { o.y };
            lane = if forward {
                js_max(lane, edge + if upright { o.width } else { o.height })
            } else {
                js_min(lane, edge)
            };
        };
        widen(a);
        widen(b);
        lanes.work.charge(others.len() as f64);
        for o in others {
            if in_the_way(o) {
                widen(o);
            }
        }
        lane
    };
    let lo = if upright {
        js_min(a.y, b.y)
    } else {
        js_min(a.x, b.x)
    };
    let hi = if upright {
        js_max(a.y + a.height, b.y + b.height)
    } else {
        js_max(a.x + a.width, b.x + b.width)
    };
    let outside = |forward: bool, lane: f64, lanes: &Lanes<'_>| -> bool {
        lanes.work.charge(others.len() as f64);
        for o in others {
            if o.id == a.id || o.id == b.id {
                continue;
            }
            let near = if upright {
                o.y < hi && o.y + o.height > lo
            } else {
                o.x < hi && o.x + o.width > lo
            };
            let start = if upright { o.x } else { o.y };
            let end = start + if upright { o.width } else { o.height };
            if near && (if forward { end > lane } else { start < lane }) {
                return false;
            }
        }
        true
    };
    let (ax, ay, bx, by) = (cx(a), cy(a), cx(b), cy(b));
    let towards = if upright {
        sign(by - ay)
    } else {
        sign(bx - ax)
    };
    let along = |forward: bool, lanes: &Lanes<'_>| -> Way {
        let lane = lane_on(forward, lanes);
        let sgn = if forward { 1.0 } else { -1.0 };
        let side = detour_side(upright, forward);
        let (p0, p1) = if upright {
            (
                ports_on(lanes, a, side, ay + (towards * a.height) / 4.0)[0],
                ports_on(lanes, b, side, by - (towards * b.height) / 4.0)[0],
            )
        } else {
            (
                ports_on(lanes, a, side, ax + (towards * a.width) / 4.0)[0],
                ports_on(lanes, b, side, bx - (towards * b.width) / 4.0)[0],
            )
        };
        let points_at = |at: f64| -> Vec<f64> {
            if upright {
                let x0 = at + (ax - at) * js_min(hit(a, (at, p0), (ax, p0)), 1.0);
                let x1 = at + (bx - at) * js_min(hit(b, (at, p1), (bx, p1)), 1.0);
                return vec![x0, p0, at, p0, at, p1, x1, p1];
            }
            let y0 = at + (ay - at) * js_min(hit(a, (p0, at), (p0, ay)), 1.0);
            let y1 = at + (by - at) * js_min(hit(b, (p1, at), (p1, by)), 1.0);
            vec![p0, y0, p0, at, p1, at, p1, y1]
        };
        let mut points = points_at(lane + sgn * M::LANE);
        for k in 0..=M::LANE_TRIES {
            let at = lane + sgn * (M::LANE + k as f64 * M::LANE_STEP);
            let tried = points_at(at);
            if !clear_of(&tried, others, a, b, lanes.work) {
                continue;
            }
            points = tried;
            if lanes.free(upright, at, p0, p1) {
                return Way {
                    points,
                    side,
                    p0,
                    p1,
                    step: k,
                };
            }
        }
        Way {
            points,
            side,
            p0,
            p1,
            step: M::LANE_TRIES + 1,
        }
    };
    let natural = if upright { ey > sy } else { ex < sx };
    let out = outside(natural, lane_on(natural, lanes), lanes);
    let back = outside(!natural, lane_on(!natural, lanes), lanes);
    let first = along(natural, lanes);
    let other = (out == back).then(|| along(!natural, lanes));
    let cost = |w: &Way| lanes.crossings(&w.points) * M::DETOUR_CROSSING_COST + w.step as f64;
    let mut forward = natural;
    if back && !out {
        forward = !natural;
    } else if let Some(o) = &other {
        if cost(o) < cost(&first) {
            forward = !natural;
        }
    }
    let way = if forward == natural {
        first
    } else {
        match other {
            Some(o) => o,
            None => along(!natural, lanes),
        }
    };
    let sgn = if forward { 1.0 } else { -1.0 };
    lanes.take(&way.points);
    lanes.claim(a, way.side, way.p0);
    lanes.claim(b, way.side, way.p1);
    if upright {
        bent(way.points, 2, sgn, M::LEAN, M::NARROW)
    } else {
        bent(way.points, 2, 0.0, 0.0, M::WIDE)
    }
}

/// `portToward`.
fn port_toward(lanes: &Lanes<'_>, b: &Outline, side: u8, to: &Outline) -> (Port, f64) {
    let sideways = side == LEFT || side == RIGHT;
    let want = if sideways {
        cy(b) + (sign(cy(to) - cy(b)) * b.height) / 4.0
    } else {
        cx(b) + (sign(cx(to) - cx(b)) * b.width) / 4.0
    };
    let at = ports_on(lanes, b, side, want)[0];
    let port = match side {
        LEFT => Port {
            x: b.x,
            y: at,
            dx: -1,
            dy: 0,
        },
        RIGHT => Port {
            x: b.x + b.width,
            y: at,
            dx: 1,
            dy: 0,
        },
        TOP => Port {
            x: at,
            y: b.y,
            dx: 0,
            dy: -1,
        },
        _ => Port {
            x: at,
            y: b.y + b.height,
            dx: 0,
            dy: 1,
        },
    };
    (port, at)
}

/// `settle`: each inner stretch moved off the lanes other routes took.
fn settle(
    path: Vec<f64>,
    others: &[Outline],
    a: &Outline,
    b: &Outline,
    lanes: &Lanes<'_>,
) -> Vec<f64> {
    let mut points = path;
    let mut i = 2;
    while i + 4 < points.len() {
        let upright = points[i] == points[i + 2];
        let c = if upright { 0 } else { 1 };
        let at = points[i + c];
        let (s0, s1) = (points[i + 1 - c], points[i + 3 - c]);
        if !lanes.free(upright, at, s0, s1) {
            for k in 1..=2 * M::LANE_TRIES {
                let dir = if k & 1 == 1 { 1.0 } else { -1.0 };
                let moved = at + dir * k.div_ceil(2) as f64 * M::LANE_STEP;
                let mut tried = points.clone();
                tried[i + c] = moved;
                tried[i + 2 + c] = moved;
                if clear_of(&tried, others, a, b, lanes.work) && lanes.free(upright, moved, s0, s1)
                {
                    points = tried;
                    break;
                }
            }
        }
        i += 2;
    }
    points
}

/// `onOutline` of the router: the end of the stretch from (px, py) into the box along the
/// port's line.
fn on_outline(b: &Outline, port: &Port, px: f64, py: f64) -> (f64, f64) {
    let qx = if port.dx != 0 { cx(b) } else { px };
    let qy = if port.dx != 0 { py } else { cy(b) };
    let t = js_min(hit(b, (px, py), (qx, qy)), 1.0);
    (px + (qx - px) * t, py + (qy - py) * t)
}

/// `channel`: a path through the channels between the shapes.
fn channel(a: &Outline, b: &Outline, others: &[Outline], lanes: &mut Lanes<'_>) -> Option<Route> {
    let sides = [LEFT, RIGHT, TOP, BOTTOM];
    let starts: Vec<(Port, f64)> = sides.iter().map(|&s| port_toward(lanes, a, s, b)).collect();
    let ends: Vec<(Port, f64)> = sides.iter().map(|&s| port_toward(lanes, b, s, a)).collect();
    let mut blocks: Vec<Outline> = others.to_vec();
    for o in [a, b] {
        if !others.iter().any(|x| x.id == o.id) {
            blocks.push(*o);
        }
    }
    let sp: Vec<Port> = starts.iter().map(|p| p.0).collect();
    let ep: Vec<Port> = ends.iter().map(|p| p.0).collect();
    let (upright, level) = lanes.stretches();
    let found = channel_path(&sp, &ep, &blocks, upright, level, lanes.work)?;
    let mut points = settle(found.points, others, a, b, lanes);
    let n = points.len();
    let start = &starts[found.start];
    let end = &ends[found.end];
    let (x, y) = on_outline(a, &start.0, points[2], points[3]);
    points[0] = x;
    points[1] = y;
    let (x, y) = on_outline(b, &end.0, points[n - 4], points[n - 3]);
    points[n - 2] = x;
    points[n - 1] = y;
    if !clear_of(&points, others, a, b, lanes.work) {
        return None;
    }
    lanes.take(&points);
    lanes.claim(a, sides[found.start], start.1);
    lanes.claim(b, sides[found.end], end.1);
    let mut along = if n > 6 { 2 } else { 0 };
    let length =
        |i: usize| (points[i + 2] - points[i]).abs() + (points[i + 3] - points[i + 1]).abs();
    let mut i = along;
    while i + if n > 6 { 6 } else { 4 } <= n {
        if length(i) > length(along) {
            along = i;
        }
        i += 2;
    }
    let room = if points[along] == points[along + 2] {
        M::NARROW
    } else {
        M::WIDE
    };
    Some(bent(points, along, 0.0, 0.0, room))
}
