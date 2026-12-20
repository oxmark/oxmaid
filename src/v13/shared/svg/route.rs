//! Edge paths from layout routes, trimmed at each end for an end marker:
//! `packages/shared/src/svg/route.ts` (`routePath`, `drawRoute`, `drawEdgeRoute`, the curve
//! names and their routing).

use crate::v13::core::layout::types::{EdgeCurve, EdgeRouting, LayoutModelEdge, RoutePoint};
use crate::v13::core::svg::escape::{js_max, js_min};
use crate::v13::core::svg::PathBuilder;

/// How far an edge runs straight before a marker at its end, where it has the room.
pub(crate) const LEAD: f64 = 6.0;
const STEP_INSET: f64 = 12.0;
const RADIUS: f64 = 5.0;
const HANDLE: f64 = 0.62;

const D3_CURVES: &[&str] = &[
    "basis",
    "bumpX",
    "bumpY",
    "cardinal",
    "catmullRom",
    "monotoneX",
    "monotoneY",
    "natural",
];

fn is_stepped(kind: EdgeCurve) -> bool {
    matches!(
        kind,
        EdgeCurve::Step | EdgeCurve::StepBefore | EdgeCurve::StepAfter
    )
}

/// `DEFAULT_CURVE`.
pub(crate) const DEFAULT_CURVE: EdgeCurve = EdgeCurve::Rounded;

/// `curveKind`: the curve for a v12 `curve` name; `None` in the second place when the name is
/// unknown (`CURVE_UNKNOWN`, drawn with [`DEFAULT_CURVE`]).
pub(crate) fn curve_kind(curve: Option<&str>) -> (EdgeCurve, bool) {
    let Some(c) = curve else {
        return (EdgeCurve::Curved, true);
    };
    if D3_CURVES.contains(&c) {
        return (EdgeCurve::Curved, true);
    }
    match c {
        "linear" => (EdgeCurve::Linear, true),
        "rounded" => (EdgeCurve::Rounded, true),
        "step" => (EdgeCurve::Step, true),
        "stepBefore" => (EdgeCurve::StepBefore, true),
        "stepAfter" => (EdgeCurve::StepAfter, true),
        _ => (DEFAULT_CURVE, false),
    }
}

/// `curveResolver(global, fallback)(...own)`: the first set name of `own`, else `global`,
/// else `fallback`.
pub(crate) fn resolve_curve(
    own: &[Option<&str>],
    global: Option<&str>,
    fallback: EdgeCurve,
) -> EdgeCurve {
    match own.iter().flatten().next().copied().or(global) {
        None => fallback,
        Some(name) => curve_kind(Some(name)).0,
    }
}

/// `curveRouting`.
pub(crate) fn curve_routing(kind: EdgeCurve) -> EdgeRouting {
    match kind {
        EdgeCurve::Linear => EdgeRouting::Straight,
        EdgeCurve::Curved => EdgeRouting::Curved,
        _ => EdgeRouting::Stepped,
    }
}

/// `EdgePath`: the path and where each marker points.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct EdgePath {
    pub d: String,
    /// Start tip and the way a start marker points.
    pub sx: f64,
    pub sy: f64,
    pub sdx: f64,
    pub sdy: f64,
    /// End tip and the way an end marker points.
    pub ex: f64,
    pub ey: f64,
    pub edx: f64,
    pub edy: f64,
}

fn ease(across: f64, along: f64) -> f64 {
    let a = across.abs();
    js_max(
        0.25,
        js_min(
            0.5,
            (4.0 * along.abs()) / (if a == 0.0 || a.is_nan() { 1.0 } else { a }),
        ),
    )
}

/// `Math.sign`.
fn sign(x: f64) -> f64 {
    if x > 0.0 {
        1.0
    } else if x < 0.0 {
        -1.0
    } else {
        x
    }
}

/// `Math.sign(x) || 1`.
fn sign_or_one(x: f64) -> f64 {
    let s = sign(x);
    if s == 0.0 || s.is_nan() {
        1.0
    } else {
        s
    }
}

fn step_corner(kind: EdgeCurve, from: f64, to: f64, start_trim: f64, end_trim: f64) -> f64 {
    let sg = sign(to - from);
    let inset = js_min(
        STEP_INSET,
        js_max(0.0, (to - from).abs() - start_trim - end_trim) / 4.0,
    );
    match kind {
        EdgeCurve::StepBefore => from + sg * (start_trim + inset),
        EdgeCurve::StepAfter => to - sg * (end_trim + inset),
        _ => (from + to) / 2.0,
    }
}

fn moved_step(
    kind: EdgeCurve,
    route: Vec<RoutePoint>,
    start_trim: f64,
    end_trim: f64,
) -> Vec<RoutePoint> {
    if kind == EdgeCurve::Step || route.len() != 4 {
        return route;
    }
    let (a, b, c, d) = (route[0], route[1], route[2], route[3]);
    let eq = |u: f64, v: f64| (u - v).abs() < 0.01;
    let between = |at: f64, from: f64, to: f64| {
        let sg = sign(to - from);
        sg != 0.0
            && sg * (at - (from + sg * start_trim)) > 0.0
            && sg * (to - sg * end_trim - at) > 0.0
    };
    if eq(a.x, b.x) && eq(b.y, c.y) && eq(c.x, d.x) {
        if !between(b.y, a.y, d.y) {
            return route;
        }
        let y = step_corner(kind, a.y, d.y, start_trim, end_trim);
        return vec![a, RoutePoint { y, ..b }, RoutePoint { y, ..c }, d];
    }
    if eq(a.y, b.y) && eq(b.x, c.x) && eq(c.y, d.y) {
        if !between(b.x, a.x, d.x) {
            return route;
        }
        let x = step_corner(kind, a.x, d.x, start_trim, end_trim);
        return vec![a, RoutePoint { x, ..b }, RoutePoint { x, ..c }, d];
    }
    route
}

fn near(ax: f64, ay: f64, bx: f64, by: f64) -> bool {
    (ax - bx).abs() < 0.01 && (ay - by).abs() < 0.01
}

/// `Legs`.
struct Legs {
    kind: EdgeCurve,
    p: Vec<RoutePoint>,
    last: usize,
    ux: f64,
    uy: f64,
    linear: bool,
}

impl Legs {
    fn new(kind: EdgeCurve, route: Vec<RoutePoint>, start_trim: f64, end_trim: f64) -> Legs {
        let mut l = Legs {
            kind,
            p: Vec::new(),
            last: 0,
            ux: 0.0,
            uy: 0.0,
            linear: kind == EdgeCurve::Linear,
        };
        if is_stepped(kind) {
            let points = moved_step(kind, route, start_trim, end_trim);
            let n = points.len();
            l.p = Vec::with_capacity(n + 4);
            for (i, p) in points.into_iter().enumerate() {
                l.step(
                    p,
                    if i == 1 { start_trim } else { 0.0 },
                    if i + 1 == n { end_trim } else { 0.0 },
                );
                l.p.push(p);
            }
        } else {
            l.p = route;
        }
        l.last = l.p.len().saturating_sub(1);
        l
    }

    fn step(&mut self, p: RoutePoint, start_trim: f64, end_trim: f64) {
        let Some(last) = self.p.len().checked_sub(1) else {
            return;
        };
        let px = self.x(last);
        let py = self.y(last);
        let offset = (p.x - px).abs() >= 0.01 && (p.y - py).abs() >= 0.01;
        if !offset {
            return;
        }
        if !p.h {
            let ty = step_corner(self.kind, py, p.y, start_trim, end_trim);
            self.turn(px, ty, px, py, p);
            self.turn(p.x, ty, px, py, p);
            return;
        }
        let tx = step_corner(self.kind, px, p.x, start_trim, end_trim);
        self.turn(tx, py, px, py, p);
        self.turn(tx, p.y, px, py, p);
    }

    fn turn(&mut self, x: f64, y: f64, px: f64, py: f64, p: RoutePoint) {
        if near(x, y, px, py) || near(x, y, p.x, p.y) {
            return;
        }
        self.p.push(RoutePoint { x, y, h: p.h });
    }

    fn x(&self, i: usize) -> f64 {
        self.p[i].x
    }

    fn y(&self, i: usize) -> f64 {
        self.p[i].y
    }

    fn axis(&self, i: usize) -> u8 {
        u8::from(self.p.get(i).is_some_and(|p| p.h))
    }

    fn mv(&mut self, i: usize, x: f64, y: f64) {
        let h = self.p[i].h;
        self.p[i] = RoutePoint { x, y, h };
    }

    fn aligned(&self, i: usize) -> bool {
        (self.x(i) - self.x(i - 1)).abs() < 0.01 || (self.y(i) - self.y(i - 1)).abs() < 0.01
    }

    fn straight(&self, i: usize) -> bool {
        self.linear || self.kind == EdgeCurve::Rounded || self.aligned(i)
    }

    fn unit(&mut self, i: usize, j: usize, axis: u8) {
        if !self.straight(i.max(j)) {
            self.ux = if axis == 0 {
                0.0
            } else {
                sign_or_one(self.x(j) - self.x(i))
            };
            self.uy = if axis == 0 {
                sign_or_one(self.y(j) - self.y(i))
            } else {
                0.0
            };
            return;
        }
        let dx = self.x(j) - self.x(i);
        let dy = self.y(j) - self.y(i);
        let h = crate::fdlibm::hypot(dx, dy);
        let len = if h == 0.0 || h.is_nan() { 1.0 } else { h };
        self.ux = dx / len;
        self.uy = dy / len;
    }

    fn length(&self, i: usize) -> f64 {
        (self.x(i) - self.x(i - 1)).abs() + (self.y(i) - self.y(i - 1)).abs()
    }

    fn turns(&self, i: usize) -> bool {
        !self.linear
            && i > 0
            && i < self.last
            && self.aligned(i)
            && self.aligned(i + 1)
            && self.length(i) >= 0.01
            && self.length(i + 1) >= 0.01
            && (((self.x(i) - self.x(i - 1)).abs() < 0.01)
                != ((self.x(i + 1) - self.x(i)).abs() < 0.01))
    }

    fn mid_run(&self, i: usize) -> bool {
        if i >= self.last || !self.aligned(i) || !self.aligned(i + 1) {
            return false;
        }
        let x = self.x(i);
        let y = self.y(i);
        (x - self.x(i - 1)) * (self.x(i + 1) - x) + (y - self.y(i - 1)) * (self.y(i + 1) - y) > 0.0
    }

    fn along(&self, i: usize, ux: f64, uy: f64) -> f64 {
        (self.x(i) - self.x(i - 1)).abs() * ux.abs() + (self.y(i) - self.y(i - 1)).abs() * uy.abs()
    }

    fn insert(&mut self, at: usize, x: f64, y: f64) {
        let h = self.p[at].h;
        self.p.insert(at, RoutePoint { x, y, h });
        self.last += 1;
    }
}

fn lead(run: f64) -> f64 {
    js_min(LEAD, run / 4.0)
}

/// `routePath`: the path for a route of two or more points, trimmed at both ends for markers.
pub(crate) fn route_path(
    route: &[RoutePoint],
    kind: EdgeCurve,
    start_trim: f64,
    end_trim: f64,
    radius: Option<f64>,
) -> EdgePath {
    draw_route(route.to_vec(), kind, start_trim, end_trim, radius)
}

/// `drawEdgeRoute`: a laid-out edge's path with the engine's curve and corner radius over a
/// self-loop's rounded curve and the edge's own `curve`.
pub(crate) fn draw_edge_route(
    route: &LayoutModelEdge,
    source: &str,
    target: &str,
    curve: EdgeCurve,
    start_trim: f64,
    end_trim: f64,
) -> EdgePath {
    let kind = route.curve.unwrap_or(if source == target {
        EdgeCurve::Rounded
    } else {
        curve
    });
    route_path(&route.points, kind, start_trim, end_trim, route.radius)
}

/// `drawRoute`: [`route_path`] on a route the caller hands over.
pub(crate) fn draw_route(
    route: Vec<RoutePoint>,
    kind: EdgeCurve,
    start_trim: f64,
    end_trim: f64,
    radius: Option<f64>,
) -> EdgePath {
    let mut r = Legs::new(kind, route, start_trim, end_trim);
    if r.p.len() < 2 {
        // Every caller passes two or more points; nothing to draw otherwise.
        let (x, y) = r.p.first().map_or((0.0, 0.0), |p| (p.x, p.y));
        return EdgePath {
            d: PathBuilder::new().move_to(x, y).done(),
            sx: x,
            sy: y,
            sdx: 0.0,
            sdy: 0.0,
            ex: x,
            ey: y,
            edx: 0.0,
            edy: 0.0,
        };
    }
    let mut last = r.last;
    let a1 = r.axis(1);
    r.unit(0, 1, a1);
    let (sdx, sdy) = (r.ux, r.uy);
    let al = r.axis(last);
    r.unit(last - 1, last, al);
    let (edx, edy) = (r.ux, r.uy);
    let (sx, sy) = (r.x(0), r.y(0));
    let (ex, ey) = (r.x(last), r.y(last));
    r.mv(0, sx + sdx * start_trim, sy + sdy * start_trim);
    r.mv(last, ex - edx * end_trim, ey - edy * end_trim);
    let arrives = if end_trim > 0.0 && (!r.straight(last) || r.turns(last - 1)) {
        lead(r.along(last, edx, edy))
    } else {
        0.0
    };
    let leaves = if start_trim > 0.0 && (!r.straight(1) || r.turns(1)) {
        lead(r.along(1, sdx, sdy))
    } else {
        0.0
    };
    if arrives >= 1.0 {
        let (x, y) = (r.x(last) - edx * arrives, r.y(last) - edy * arrives);
        r.insert(last, x, y);
        last += 1;
    }
    if leaves >= 1.0 {
        let (x, y) = (r.x(0) + sdx * leaves, r.y(0) + sdy * leaves);
        r.insert(1, x, y);
    }
    let _ = last;
    EdgePath {
        d: draw(&mut r, kind, radius),
        sx,
        sy,
        sdx: -sdx,
        sdy: -sdy,
        ex,
        ey,
        edx,
        edy,
    }
}

struct Pen {
    b: PathBuilder,
    at_x: f64,
    at_y: f64,
    stepped: bool,
    kind: EdgeCurve,
}

impl Pen {
    fn line_to(&mut self, x: f64, y: f64) {
        if near(x, y, self.at_x, self.at_y) {
            return;
        }
        self.b.line_to(x, y);
        self.at_x = x;
        self.at_y = y;
    }

    fn sweep(&mut self, r: &Legs, i: usize) {
        let (at_x, at_y) = (self.at_x, self.at_y);
        let x = r.x(i);
        let y = r.y(i);
        let down = r.axis(i) == 0;
        let run = if down { y - at_y } else { x - at_x };
        let k = run.abs() * ease(if down { x - at_x } else { y - at_y }, run);
        let ux = if down { 0.0 } else { sign(run) * k };
        let uy = if down { sign(run) * k } else { 0.0 };
        self.b.curve_to(at_x + ux, at_y + uy, x - ux, y - uy, x, y);
        self.at_x = x;
        self.at_y = y;
    }

    fn corner(&mut self, r: &mut Legs, i: usize, radius: f64) {
        let kind = self.kind;
        let x = r.x(i);
        let y = r.y(i);
        let mut before = if r.turns(i - 1) {
            r.length(i) / 2.0
        } else {
            r.length(i)
        };
        let mut after = if r.turns(i + 1) {
            r.length(i + 1) / 2.0
        } else {
            r.length(i + 1)
        };
        if kind == EdgeCurve::Rounded {
            before = js_min(js_min(radius, before), after);
            after = before;
        }
        if self.stepped || before == 0.0 || before.is_nan() {
            self.line_to(x, y);
            return;
        }
        let ai = r.axis(i);
        r.unit(i - 1, i, ai);
        let (ux, uy) = (r.ux, r.uy);
        let an = r.axis(i + 1);
        r.unit(i, i + 1, an);
        let (vx, vy) = (r.ux, r.uy);
        self.line_to(x - ux * before, y - uy * before);
        let at_x = x + vx * after;
        let at_y = y + vy * after;
        self.at_x = at_x;
        self.at_y = at_y;
        if kind == EdgeCurve::Rounded {
            self.b.arc_to(
                before,
                before,
                0.0,
                false,
                ux * vy - uy * vx > 0.0,
                at_x,
                at_y,
            );
        } else {
            self.b.curve_to(
                x - ux * before * (1.0 - HANDLE),
                y - uy * before * (1.0 - HANDLE),
                x + vx * after * (1.0 - HANDLE),
                y + vy * after * (1.0 - HANDLE),
                at_x,
                at_y,
            );
        }
    }
}

fn draw(r: &mut Legs, kind: EdgeCurve, radius: Option<f64>) -> String {
    let mut pen = Pen {
        b: PathBuilder::new(),
        at_x: r.x(0),
        at_y: r.y(0),
        stepped: is_stepped(kind),
        kind,
    };
    pen.b.move_to(pen.at_x, pen.at_y);
    let radius = radius.unwrap_or(RADIUS);
    for i in 1..=r.last {
        if !r.straight(i) {
            pen.sweep(r, i);
        } else if r.turns(i) {
            pen.corner(r, i, radius);
        } else if !r.mid_run(i) {
            let (x, y) = (r.x(i), r.y(i));
            pen.line_to(x, y);
        }
    }
    pen.b.done()
}
