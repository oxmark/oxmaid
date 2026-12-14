//! `rendering-elements/routePath.ts` and `routeGeometry.ts`: the path Mermaid
//! draws for an axis-tagged route (the `layered` layout's edges).

use std::fmt::Write;

use super::RoutePoint;
use crate::elk::mermaid::line_with_offset::marker_offsets;

/// How far an edge runs straight before a marker at its end, where it has
/// the room.
const LEAD: f64 = 6.0;
/// The most a corner is rounded by in a stepped route.
const CORNER: f64 = 12.0;
/// The radius of the arc at a corner of a rounded route, less where a leg is
/// too short for it.
const RADIUS: f64 = 5.0;
/// How far the handles of a wide turn reach along its two legs.
const HANDLE: f64 = 0.62;

/// How the line between two route points is drawn, from the v12 `curve` name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CurveKind {
    Curved,
    Linear,
    Step,
    StepBefore,
    StepAfter,
    Rounded,
}

/// `curveKind`.
pub(crate) fn curve_kind(curve: Option<&str>) -> CurveKind {
    match curve {
        Some("linear") => CurveKind::Linear,
        Some("step") => CurveKind::Step,
        Some("stepBefore") => CurveKind::StepBefore,
        Some("stepAfter") => CurveKind::StepAfter,
        Some("rounded") => CurveKind::Rounded,
        _ => CurveKind::Curved,
    }
}

/// `markerTrim`: how far the line stops short of its end for a marker of
/// this type.
pub(crate) fn marker_trim(arrow_type: Option<&str>) -> f64 {
    arrow_type.and_then(marker_offsets).unwrap_or(0.0)
}

/// `ease`: how far along the flow the handles of a plain S reach, as a share
/// of the way it travels along it.
pub(crate) fn ease(across: f64, along: f64) -> f64 {
    let across = across.abs();
    let across = if across == 0.0 || across.is_nan() {
        1.0
    } else {
        across
    };
    0.25f64.max(0.5f64.min(4.0 * along.abs() / across))
}

/// The path of a route and the way its markers point.
#[derive(Clone, Debug)]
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

/// JavaScript's `Math.round`.
fn js_round(v: f64) -> f64 {
    let f = v.floor();
    if v - f >= 0.5 {
        f + 1.0
    } else {
        f
    }
}

/// A coordinate as `num` spells it: rounded to two decimals.
pub(crate) fn round2(value: f64) -> f64 {
    js_round(value * 100.0) / 100.0
}

/// `num`: a finite number with at most two decimals, without trailing zeros.
/// (Two-decimal values have a unique shortest spelling, which Rust's
/// `Display` writes as `String(n)` does.)
fn num(d: &mut String, value: f64) {
    let n = round2(value);
    if n == 0.0 {
        d.push('0');
    } else {
        let _ = write!(d, "{n}");
    }
}

/// The subset of v13's `PathBuilder` that `routePath` uses.
struct PathBuilder {
    d: String,
}

impl PathBuilder {
    fn pair(&mut self, x: f64, y: f64) {
        num(&mut self.d, x);
        self.d.push(',');
        num(&mut self.d, y);
    }
    fn move_to(&mut self, x: f64, y: f64) {
        self.d.push('M');
        self.pair(x, y);
    }
    fn line_to(&mut self, x: f64, y: f64) {
        self.d.push('L');
        self.pair(x, y);
    }
    fn curve_to(&mut self, x1: f64, y1: f64, x2: f64, y2: f64, x: f64, y: f64) {
        self.d.push('C');
        self.pair(x1, y1);
        self.d.push(' ');
        self.pair(x2, y2);
        self.d.push(' ');
        self.pair(x, y);
    }
    fn quad_to(&mut self, x1: f64, y1: f64, x: f64, y: f64) {
        self.d.push('Q');
        self.pair(x1, y1);
        self.d.push(' ');
        self.pair(x, y);
    }
    #[allow(clippy::too_many_arguments)]
    fn arc_to(
        &mut self,
        rx: f64,
        ry: f64,
        rotation: f64,
        large: bool,
        sweep: bool,
        x: f64,
        y: f64,
    ) {
        self.d.push('A');
        self.pair(rx, ry);
        self.d.push(' ');
        num(&mut self.d, rotation);
        self.d.push(' ');
        self.d.push(if large { '1' } else { '0' });
        self.d.push(',');
        self.d.push(if sweep { '1' } else { '0' });
        self.d.push(' ');
        self.pair(x, y);
    }
}

/// `stepCorner`: where a step curve turns between two coordinates.
fn step_corner(kind: CurveKind, from: f64, to: f64) -> f64 {
    match kind {
        CurveKind::StepBefore => from,
        CurveKind::StepAfter => to,
        _ => (from + to) / 2.0,
    }
}

fn near(ax: f64, ay: f64, bx: f64, by: f64) -> bool {
    (ax - bx).abs() < 0.01 && (ay - by).abs() < 0.01
}

/// `Math.sign(v) || 1`.
fn sign_or_one(v: f64) -> f64 {
    if v > 0.0 {
        1.0
    } else if v < 0.0 {
        -1.0
    } else {
        1.0
    }
}

/// `Math.sign`.
fn sign(v: f64) -> f64 {
    if v > 0.0 {
        1.0
    } else if v < 0.0 {
        -1.0
    } else {
        v
    }
}

/// The route's points, with the helpers `routePath` closes over.
struct Route {
    xs: Vec<f64>,
    ys: Vec<f64>,
    axes: Vec<u8>,
    linear: bool,
    rounded: bool,
}

impl Route {
    fn aligned(&self, i: usize) -> bool {
        // `X(-1)` is `undefined`: never aligned.
        i > 0
            && i < self.xs.len()
            && ((self.xs[i] - self.xs[i - 1]).abs() < 0.01
                || (self.ys[i] - self.ys[i - 1]).abs() < 0.01)
    }
    fn straight(&self, i: usize) -> bool {
        self.linear || self.rounded || self.aligned(i)
    }
    fn unit(&self, i: usize, j: usize, axis: u8) -> (f64, f64) {
        if !self.straight(i.max(j)) {
            return if axis == 0 {
                (0.0, sign_or_one(self.ys[j] - self.ys[i]))
            } else {
                (sign_or_one(self.xs[j] - self.xs[i]), 0.0)
            };
        }
        let dx = self.xs[j] - self.xs[i];
        let dy = self.ys[j] - self.ys[i];
        let len = crate::jsmath::hypot(dx, dy);
        let len = if len == 0.0 || len.is_nan() { 1.0 } else { len };
        (dx / len, dy / len)
    }
    fn length(&self, i: usize) -> f64 {
        (self.xs[i] - self.xs[i - 1]).abs() + (self.ys[i] - self.ys[i - 1]).abs()
    }
    fn turns(&self, i: usize, last: usize) -> bool {
        !self.linear
            && i > 0
            && i < last
            && self.aligned(i)
            && self.aligned(i + 1)
            && self.length(i) >= 0.01
            && self.length(i + 1) >= 0.01
            && ((self.xs[i] - self.xs[i - 1]).abs() < 0.01)
                != ((self.xs[i + 1] - self.xs[i]).abs() < 0.01)
    }
    fn along(&self, i: usize, ux: f64, uy: f64) -> f64 {
        (self.xs[i] - self.xs[i - 1]).abs() * ux.abs()
            + (self.ys[i] - self.ys[i - 1]).abs() * uy.abs()
    }
    fn insert(&mut self, at: usize, x: f64, y: f64, axis: u8) {
        self.xs.insert(at, x);
        self.ys.insert(at, y);
        self.axes.insert(at, axis);
    }
}

/// `routePath`: the path for a route, trimmed at both ends to leave room for
/// markers. Between two points not in line the route is one S along the flow
/// (or a step in a stepped route); where the route turns a corner it is
/// rounded.
pub(crate) fn route_path(
    route: &[RoutePoint],
    kind: CurveKind,
    start_trim: f64,
    end_trim: f64,
) -> EdgePath {
    let linear = kind == CurveKind::Linear;
    let stepped = matches!(
        kind,
        CurveKind::Step | CurveKind::StepBefore | CurveKind::StepAfter
    );
    let cornered = stepped || kind == CurveKind::Rounded;
    let cap = if stepped {
        route.len() * 3
    } else {
        route.len()
    } + 2;
    let mut r = Route {
        xs: Vec::with_capacity(cap),
        ys: Vec::with_capacity(cap),
        axes: Vec::with_capacity(cap),
        linear,
        rounded: kind == CurveKind::Rounded,
    };
    for p in route {
        let axis = u8::from(p.h);
        if let (true, Some(&px), Some(&py)) = (stepped, r.xs.last(), r.ys.last()) {
            if (p.x - px).abs() >= 0.01 && (p.y - py).abs() >= 0.01 {
                let my = step_corner(kind, py, p.y);
                let mx = step_corner(kind, px, p.x);
                let corners = if axis == 0 {
                    [px, my, p.x, my]
                } else {
                    [mx, py, mx, p.y]
                };
                for k in [0, 2] {
                    if near(corners[k], corners[k + 1], px, py)
                        || near(corners[k], corners[k + 1], p.x, p.y)
                    {
                        continue;
                    }
                    r.xs.push(corners[k]);
                    r.ys.push(corners[k + 1]);
                    r.axes.push(axis);
                }
            }
        }
        r.xs.push(p.x);
        r.ys.push(p.y);
        r.axes.push(axis);
    }
    let mut last = r.xs.len() - 1;
    let (sdx, sdy) = r.unit(0, 1, r.axes.get(1).copied().unwrap_or(0));
    let (edx, edy) = r.unit(last - 1, last, r.axes[last]);
    let (sx, sy) = (r.xs[0], r.ys[0]);
    let (ex, ey) = (r.xs[last], r.ys[last]);
    r.xs[0] = sx + sdx * start_trim;
    r.ys[0] = sy + sdy * start_trim;
    r.xs[last] = ex - edx * end_trim;
    r.ys[last] = ey - edy * end_trim;
    // A curve into a marker runs straight for a little way first, where there
    // is room.
    let lead = |run: f64| LEAD.min(run / 4.0);
    let arrives = if end_trim > 0.0 && (!r.straight(last) || r.turns(last - 1, last)) {
        lead(r.along(last, edx, edy))
    } else {
        0.0
    };
    let leaves = if start_trim > 0.0 && (!r.straight(1) || r.turns(1, last)) {
        lead(r.along(1, sdx, sdy))
    } else {
        0.0
    };
    if arrives >= 1.0 {
        let (x, y, axis) = (
            r.xs[last] - edx * arrives,
            r.ys[last] - edy * arrives,
            r.axes[last],
        );
        r.insert(last, x, y, axis);
        last += 1;
    }
    if leaves >= 1.0 {
        let (x, y, axis) = (r.xs[0] + sdx * leaves, r.ys[0] + sdy * leaves, r.axes[1]);
        r.insert(1, x, y, axis);
        last += 1;
    }

    let mut b = PathBuilder {
        d: String::with_capacity(16 * (last + 1)),
    };
    b.move_to(r.xs[0], r.ys[0]);
    let (mut at_x, mut at_y) = (r.xs[0], r.ys[0]);
    let line_to = |b: &mut PathBuilder, at_x: &mut f64, at_y: &mut f64, x: f64, y: f64| {
        if near(x, y, *at_x, *at_y) {
            return;
        }
        b.line_to(x, y);
        *at_x = x;
        *at_y = y;
    };
    for i in 1..=last {
        let (x, y) = (r.xs[i], r.ys[i]);
        if !r.straight(i) {
            let down = r.axes[i] == 0;
            let run = if down { y - at_y } else { x - at_x };
            let k = run.abs() * ease(if down { x - at_x } else { y - at_y }, run);
            let ux = if down { 0.0 } else { sign(run) * k };
            let uy = if down { sign(run) * k } else { 0.0 };
            b.curve_to(at_x + ux, at_y + uy, x - ux, y - uy, x, y);
            at_x = x;
            at_y = y;
            continue;
        }
        if !r.turns(i, last) {
            // A point part of the way along one straight run adds nothing.
            if i < last
                && r.aligned(i)
                && r.aligned(i + 1)
                && (x - r.xs[i - 1]) * (r.xs[i + 1] - x) + (y - r.ys[i - 1]) * (r.ys[i + 1] - y)
                    > 0.0
            {
                continue;
            }
            line_to(&mut b, &mut at_x, &mut at_y, x, y);
            continue;
        }
        let mut before = if r.turns(i - 1, last) {
            r.length(i) / 2.0
        } else {
            r.length(i)
        };
        let mut after = if r.turns(i + 1, last) {
            r.length(i + 1) / 2.0
        } else {
            r.length(i + 1)
        };
        if cornered {
            let cap = if kind == CurveKind::Rounded {
                RADIUS
            } else {
                CORNER
            };
            before = cap.min(before).min(after);
            after = before;
        }
        let (ux, uy) = r.unit(i - 1, i, r.axes[i]);
        let (vx, vy) = r.unit(i, i + 1, r.axes[i + 1]);
        line_to(
            &mut b,
            &mut at_x,
            &mut at_y,
            x - ux * before,
            y - uy * before,
        );
        at_x = x + vx * after;
        at_y = y + vy * after;
        // A right-angle turn, so the arc's radius is its leg; the sweep
        // follows the turn (y down).
        if kind == CurveKind::Rounded {
            b.arc_to(
                before,
                before,
                0.0,
                false,
                ux * vy - uy * vx > 0.0,
                at_x,
                at_y,
            );
        } else if cornered {
            b.quad_to(x, y, at_x, at_y);
        } else {
            b.curve_to(
                x - ux * before * (1.0 - HANDLE),
                y - uy * before * (1.0 - HANDLE),
                x + vx * after * (1.0 - HANDLE),
                y + vy * after * (1.0 - HANDLE),
                at_x,
                at_y,
            );
        }
    }
    EdgePath {
        d: b.d,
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

/// An edge drawn along an axis-tagged route (`insertEdge` with
/// `isAxisTaggedRoute`).
#[derive(Clone, Debug)]
pub(crate) struct RoutedEdge {
    /// The route, its ends on the shapes.
    pub route: Vec<RoutePoint>,
    /// What `routePath` draws for it.
    pub path: EdgePath,
    start_trim: f64,
    end_trim: f64,
}

impl RoutedEdge {
    pub(crate) fn new(
        route: Vec<RoutePoint>,
        curve: Option<&str>,
        arrow_type_start: Option<&str>,
        arrow_type_end: Option<&str>,
    ) -> RoutedEdge {
        let (start_trim, end_trim) = (marker_trim(arrow_type_start), marker_trim(arrow_type_end));
        let path = route_path(&route, curve_kind(curve), start_trim, end_trim);
        RoutedEdge {
            route,
            path,
            start_trim,
            end_trim,
        }
    }

    /// Points whose bounding box is the drawn path's: the trimmed ends and
    /// the inner route points.
    pub(crate) fn drawn_points(&self) -> impl Iterator<Item = crate::layout::Point> + '_ {
        let p = &self.path;
        let start = crate::layout::Point {
            x: p.sx - p.sdx * self.start_trim,
            y: p.sy - p.sdy * self.start_trim,
        };
        let end = crate::layout::Point {
            x: p.ex - p.edx * self.end_trim,
            y: p.ey - p.edy * self.end_trim,
        };
        let inner = &self.route[1..self.route.len().saturating_sub(1).max(1)];
        std::iter::once(start)
            .chain(
                inner
                    .iter()
                    .map(|q| crate::layout::Point { x: q.x, y: q.y }),
            )
            .chain(std::iter::once(end))
    }
}

/// `JSON.stringify(points)` of a route (`data-points`).
pub(crate) fn points_json(route: &[RoutePoint]) -> String {
    let mut out = String::with_capacity(2 + route.len() * 40);
    out.push('[');
    for (i, p) in route.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(r#"{"x":"#);
        crate::dom::push_js_num(&mut out, p.x);
        out.push_str(r#","y":"#);
        crate::dom::push_js_num(&mut out, p.y);
        out.push_str(if p.h {
            r#","axis":"h"}"#
        } else {
            r#","axis":"v"}"#
        });
    }
    out.push(']');
    out
}
