//! What `insertEdge` (`rendering-elements/edges.js`) does with a grid-routed
//! edge: its ends clipped to the node outlines along their terminal axes
//! (`orthogonalEdgeClipping.js`), then its path drawn with the configured
//! curve (`generateRoundedPath` with the edge's corner radius for `rounded`,
//! otherwise `fixCorners` and d3's `line()` with the marker offsets of
//! `getLineFunctionsWithOffset`).

use std::fmt::Write;

use crate::browser_math::{BrowserMath, BrowserMath64};
use crate::elk::mermaid::intersect::{Bounds, Outline};
use crate::elk::mermaid::line_jump::resolve_edge_corner_radius;
use crate::elk::mermaid::line_with_offset::marker_offsets;
use crate::elk::mermaid::P;

const ENDPOINT_EPSILON: f64 = 1e-6;

/// Appends `v` as JavaScript's `String(v)` spells it.
fn push_num(out: &mut String, v: f64) {
    if v.abs() <= 9_007_199_254_740_992.0 && v.trunc() == v {
        if v == 0.0 {
            out.push('0');
        } else {
            let _ = write!(out, "{}", v as i64);
        }
    } else {
        out.push_str(&crate::dom::js_num(v));
    }
}

fn push_pair(out: &mut String, cmd: char, x: f64, y: f64) {
    out.push(cmd);
    push_num(out, x);
    out.push(',');
    push_num(out, y);
}

fn same_point(a: P, b: P) -> bool {
    (a.x - b.x).abs() <= ENDPOINT_EPSILON && (a.y - b.y).abs() <= ENDPOINT_EPSILON
}

fn append_distinct(points: &mut Vec<P>, p: P) {
    if points.last().is_none_or(|&last| !same_point(last, p)) {
        points.push(p);
    }
}

/// A node an edge ends at: its laid out box and outline.
#[derive(Clone, Copy)]
pub(crate) struct EndNode<'a> {
    pub bounds: Bounds,
    pub outline: &'a Outline,
}

/// `outlineEndpoint`: where the terminal segment `adjacent → port` crosses
/// the node outline, and the elbow that keeps the route orthogonal.
fn outline_endpoint(node: EndNode, port: P, adjacent: P) -> Option<(P, P)> {
    if !node.outline.is_some() {
        return None;
    }
    let vertical = (port.x - adjacent.x).abs() <= ENDPOINT_EPSILON;
    let horizontal = (port.y - adjacent.y).abs() <= ENDPOINT_EPSILON;
    if !vertical && !horizontal {
        return None;
    }
    let inward = if vertical {
        js_sign(port.y - adjacent.y)
    } else {
        js_sign(port.x - adjacent.x)
    };
    if inward == 0.0 || inward.is_nan() {
        return None;
    }
    let b = node.bounds;
    let axis_size = if vertical { b.height } else { b.width };
    let terminal_length = if vertical {
        (port.y - adjacent.y).abs()
    } else {
        (port.x - adjacent.x).abs()
    };
    let can_query = b.width.is_finite()
        && b.width > 0.0
        && b.height.is_finite()
        && b.height > 0.0
        && axis_size.is_finite()
        && terminal_length.is_finite();
    let outline = if can_query {
        let reach = inward * (axis_size + terminal_length + 1.0);
        let origin = if vertical {
            P::new(port.x, port.y + reach)
        } else {
            P::new(port.x + reach, port.y)
        };
        node.outline.intersect_from(b, adjacent, origin)?
    } else {
        node.outline.intersect(b, adjacent)?
    };
    if !(outline.x.is_finite() && outline.y.is_finite())
        || (b.x.is_finite() && b.y.is_finite() && same_point(outline, P::new(b.x, b.y)))
    {
        return None;
    }
    if (vertical && (outline.x - port.x).abs() > ENDPOINT_EPSILON)
        || (horizontal && (outline.y - port.y).abs() > ENDPOINT_EPSILON)
    {
        return None;
    }
    let depth = if vertical {
        (outline.y - port.y) * inward
    } else {
        (outline.x - port.x) * inward
    };
    if depth <= ENDPOINT_EPSILON {
        return None;
    }
    let elbow = if vertical {
        P::new(outline.x, adjacent.y)
    } else {
        P::new(adjacent.x, outline.y)
    };
    Some((outline, elbow))
}

fn js_sign(v: f64) -> f64 {
    if v > 0.0 {
        1.0
    } else if v < 0.0 {
        -1.0
    } else {
        v
    }
}

/// `clipOrthogonalEndpointsToNodeOutlines(points, tail, head)`.
pub(crate) fn clip_orthogonal_endpoints(
    points: &[P],
    tail: Option<EndNode>,
    head: Option<EndNode>,
) -> Vec<P> {
    let n = points.len();
    if n < 2 {
        return points.to_vec();
    }
    let (first, second) = (points[0], points[1]);
    let (penultimate, last) = (points[n - 2], points[n - 1]);
    let source = tail.and_then(|t| outline_endpoint(t, first, second));
    let target = head.and_then(|h| outline_endpoint(h, last, penultimate));
    if source.is_none() && target.is_none() {
        return points.to_vec();
    }
    let mut clipped = Vec::with_capacity(n + 2);
    if n == 2 {
        let clipped_first = source.map_or(first, |s| s.0);
        let clipped_last = target.map_or(last, |t| t.0);
        let vertical = (first.x - last.x).abs() <= ENDPOINT_EPSILON;
        let horizontal = (first.y - last.y).abs() <= ENDPOINT_EPSILON;
        if !vertical && !horizontal {
            return points.to_vec();
        }
        append_distinct(&mut clipped, clipped_first);
        if vertical {
            let middle = (clipped_first.y + clipped_last.y) / 2.0;
            append_distinct(&mut clipped, P::new(clipped_first.x, middle));
            append_distinct(&mut clipped, P::new(clipped_last.x, middle));
        } else {
            let middle = (clipped_first.x + clipped_last.x) / 2.0;
            append_distinct(&mut clipped, P::new(middle, clipped_first.y));
            append_distinct(&mut clipped, P::new(middle, clipped_last.y));
        }
        append_distinct(&mut clipped, clipped_last);
        return clipped;
    }
    match source {
        Some((outline, elbow)) => {
            append_distinct(&mut clipped, outline);
            append_distinct(&mut clipped, elbow);
        }
        None => append_distinct(&mut clipped, first),
    }
    for &p in &points[1..n - 1] {
        append_distinct(&mut clipped, p);
    }
    match target {
        Some((outline, elbow)) => {
            append_distinct(&mut clipped, elbow);
            append_distinct(&mut clipped, outline);
        }
        None => append_distinct(&mut clipped, last),
    }
    clipped
}

/// The `d` of an edge drawn from its clipped points (`lineData`): the
/// `insertEdge` branch for `curve` (`resolveEdgeCurveType`).
pub(crate) fn edge_path(
    points: &[P],
    curve: Option<&str>,
    corner_radius: Option<f64>,
    skip_corner_fix: bool,
    arrow_start: Option<&str>,
    arrow_end: Option<&str>,
) -> String {
    let line: Vec<P> = points.iter().copied().filter(|p| !p.y.is_nan()).collect();
    const CURVES: [&str; 13] = [
        "linear",
        "basis",
        "cardinal",
        "bumpX",
        "bumpY",
        "catmullRom",
        "monotoneX",
        "monotoneY",
        "natural",
        "step",
        "stepAfter",
        "stepBefore",
        "rounded",
    ];
    let curve = curve.filter(|c| CURVES.contains(c)).unwrap_or("basis");
    if curve == "rounded" {
        let pts = apply_marker_offsets(&line, arrow_start, arrow_end);
        return rounded_path(&pts, resolve_edge_corner_radius(corner_radius));
    }
    let line = if skip_corner_fix {
        line
    } else {
        fix_corners(&line)
    };
    let pts = offset_points(&line, arrow_start, arrow_end);
    d3_line(&pts, curve)
}

/// `applyMarkerOffsetsToPoints`.
pub(crate) fn apply_marker_offsets(points: &[P], start: Option<&str>, end: Option<&str>) -> Vec<P> {
    let mut out = points.to_vec();
    let n = points.len();
    let offset = |t: Option<&str>| t.and_then(marker_offsets).filter(|&o| o != 0.0);
    if n >= 2 {
        if let Some(o) = offset(start) {
            let angle = (points[1].y - points[0].y).browser_atan2(points[1].x - points[0].x);
            out[0].x = points[0].x + o * angle.browser_cos();
            out[0].y = points[0].y + o * angle.browser_sin();
        }
        if let Some(o) = offset(end) {
            let (p1, p2) = (points[n - 1], points[n - 2]);
            let angle = (p1.y - p2.y).browser_atan2(p1.x - p2.x);
            out[n - 1].x = p1.x - o * angle.browser_cos();
            out[n - 1].y = p1.y - o * angle.browser_sin();
        }
    }
    out
}

/// `generateRoundedPath(points, radius)`.
pub(crate) fn rounded_path(points: &[P], radius: f64) -> String {
    let mut path = String::with_capacity(points.len() * 40);
    let size = points.len();
    if size < 2 {
        return path;
    }
    let eps = 1e-5;
    for i in 0..size {
        let c = points[i];
        if i == 0 {
            push_pair(&mut path, 'M', c.x, c.y);
        } else if i == size - 1 {
            push_pair(&mut path, 'L', c.x, c.y);
        } else {
            let (prev, next) = (points[i - 1], points[i + 1]);
            let (dx1, dy1) = (c.x - prev.x, c.y - prev.y);
            let (dx2, dy2) = (next.x - c.x, next.y - c.y);
            let len1 = dx1.hypot(dy1);
            let len2 = dx2.hypot(dy2);
            if len1 < eps || len2 < eps {
                push_pair(&mut path, 'L', c.x, c.y);
                continue;
            }
            let (nx1, ny1) = (dx1 / len1, dy1 / len1);
            let (nx2, ny2) = (dx2 / len2, dy2 / len2);
            let dot = (nx1 * nx2 + ny1 * ny2).clamp(-1.0, 1.0);
            let angle = dot.browser_acos();
            if angle < eps || (std::f64::consts::PI - angle).abs() < eps {
                push_pair(&mut path, 'L', c.x, c.y);
                continue;
            }
            let cut = (radius / (angle / 2.0).browser_sin())
                .min(len1 / 2.0)
                .min(len2 / 2.0);
            push_pair(&mut path, 'L', c.x - nx1 * cut, c.y - ny1 * cut);
            push_pair(&mut path, 'Q', c.x, c.y);
            path.push(' ');
            push_num(&mut path, c.x + nx2 * cut);
            path.push(',');
            push_num(&mut path, c.y + ny2 * cut);
        }
    }
    path
}

/// `fixCorners`.
pub(crate) fn fix_corners(points: &[P]) -> Vec<P> {
    let n = points.len();
    let is_corner = |i: usize| {
        if i == 0 || i + 1 >= n {
            return false;
        }
        let (prev, cur, next) = (points[i - 1], points[i], points[i + 1]);
        (prev.x == cur.x
            && cur.y == next.y
            && (cur.x - next.x).abs() > 5.0
            && (cur.y - prev.y).abs() > 5.0)
            || (prev.y == cur.y
                && cur.x == next.x
                && (cur.x - prev.x).abs() > 5.0
                && (cur.y - next.y).abs() > 5.0)
    };
    let adjacent = |a: P, b: P, dist: f64| {
        let xd = b.x - a.x;
        let yd = b.y - a.y;
        let len = (xd * xd + yd * yd).sqrt();
        let ratio = dist / len;
        P::new(b.x - ratio * xd, b.y - ratio * yd)
    };
    let mut out = Vec::with_capacity(n + 4);
    for i in 0..n {
        if !is_corner(i) {
            out.push(points[i]);
            continue;
        }
        let (prev, corner, next) = (points[i - 1], points[i], points[i + 1]);
        let np = adjacent(prev, corner, 5.0);
        let nn = adjacent(next, corner, 5.0);
        let xd = nn.x - np.x;
        let yd = nn.y - np.y;
        out.push(np);
        let a = 2.0f64.sqrt() * 2.0;
        let mut nc = corner;
        if (next.x - prev.x).abs() > 10.0 && (next.y - prev.y).abs() >= 10.0 {
            let r = 5.0;
            nc = if corner.x == np.x {
                P::new(
                    if xd < 0.0 { np.x - r + a } else { np.x + r - a },
                    if yd < 0.0 { np.y - a } else { np.y + a },
                )
            } else {
                P::new(
                    if xd < 0.0 { np.x - a } else { np.x + a },
                    if yd < 0.0 { np.y - r + a } else { np.y + r - a },
                )
            };
        }
        out.push(nc);
        out.push(nn);
    }
    out
}

/// `getLineFunctionsWithOffset` applied to every point.
fn offset_points(points: &[P], start: Option<&str>, end: Option<&str>) -> Vec<P> {
    let n = points.len();
    if n == 0 {
        return Vec::new();
    }
    let start_h = start.and_then(marker_offsets);
    let end_h = end.and_then(marker_offsets);
    let first = points[0];
    let last = points[n - 1];
    let dir_right = first.x.partial_cmp(&last.x) != Some(std::cmp::Ordering::Less);
    let dir_up = first.y.partial_cmp(&last.y) != Some(std::cmp::Ordering::Less);
    let angle = |a: P, b: P| {
        let dx = b.x - a.x;
        let dy = b.y - a.y;
        ((dy / dx).browser_atan(), dx, dy)
    };
    let sign = |v: f64| if v >= 0.0 { 1.0 } else { -1.0 };
    let mut out = Vec::with_capacity(n);
    for (i, &d) in points.iter().enumerate() {
        let mut ox = 0.0;
        let mut oy = 0.0;
        if i == 0 && start_h.is_some() {
            let (a, dx, dy) = if n > 1 {
                angle(points[0], points[1])
            } else {
                (0.0, 0.0, 0.0)
            };
            let h = start_h.unwrap_or(0.0);
            ox = h * a.browser_cos() * sign(dx);
            oy = h * a.browser_sin().abs() * sign(dy);
        } else if i == n - 1 && end_h.is_some() {
            let (a, dx, dy) = if n > 1 {
                angle(points[n - 1], points[n - 2])
            } else {
                (0.0, 0.0, 0.0)
            };
            let h = end_h.unwrap_or(0.0);
            ox = h * a.browser_cos() * sign(dx);
            oy = h * a.browser_sin().abs() * sign(dy);
        }
        let x_end = (d.x - last.x).abs();
        let y_end = (d.y - last.y).abs();
        let x_start = (d.x - first.x).abs();
        let y_start = (d.y - first.y).abs();
        if let Some(eh) = end_h {
            if x_end < eh && x_end > 0.0 && y_end < eh {
                ox -= (eh + 1.0 - x_end) * if dir_right { -1.0 } else { 1.0 };
            }
            if y_end < eh && y_end > 0.0 && x_end < eh {
                oy -= (eh + 1.0 - y_end) * if dir_up { -1.0 } else { 1.0 };
            }
        }
        if let Some(sh) = start_h {
            if x_start < sh && x_start > 0.0 && y_start < sh {
                ox += (sh + 1.0 - x_start) * if dir_right { -1.0 } else { 1.0 };
            }
            if y_start < sh && y_start > 0.0 && x_start < sh {
                oy += (sh + 1.0 - y_start) * if dir_up { -1.0 } else { 1.0 };
            }
        }
        out.push(P::new(d.x + ox, d.y + oy));
    }
    out
}

/// d3-path's rounding to three decimals (`Math.round(x * 1e3) / 1e3`).
fn round3(v: f64) -> f64 {
    crate::dagre::mermaid::js_round(v * 1000.0) / 1000.0
}

/// d3-path with `digits(3)`.
struct D3Path(String);

impl D3Path {
    fn cmd(&mut self, c: char, x: f64, y: f64) {
        push_pair(&mut self.0, c, round3(x), round3(y));
    }

    fn bezier(&mut self, x1: f64, y1: f64, x2: f64, y2: f64, x: f64, y: f64) {
        self.cmd('C', x1, y1);
        self.0.push(',');
        push_num(&mut self.0, round3(x2));
        self.0.push(',');
        push_num(&mut self.0, round3(y2));
        self.0.push(',');
        push_num(&mut self.0, round3(x));
        self.0.push(',');
        push_num(&mut self.0, round3(y));
    }
}

/// d3's `line().curve(curve)` over `points`. Curves without a port draw
/// straight segments.
fn d3_line(points: &[P], curve: &str) -> String {
    let mut p = D3Path(String::with_capacity(points.len() * 24));
    match curve {
        "basis" => basis(&mut p, points),
        "step" => step(&mut p, points, 0.5),
        "stepBefore" => step(&mut p, points, 0.0),
        "stepAfter" => step(&mut p, points, 1.0),
        _ => linear(&mut p, points),
    }
    p.0
}

fn linear(p: &mut D3Path, points: &[P]) {
    for (i, q) in points.iter().enumerate() {
        p.cmd(if i == 0 { 'M' } else { 'L' }, q.x, q.y);
    }
    if points.len() == 1 {
        p.0.push('Z');
    }
}

/// `curveStep`, `curveStepBefore` (`t = 0`) and `curveStepAfter` (`t = 1`).
fn step(p: &mut D3Path, points: &[P], t: f64) {
    let (mut px, mut py) = (f64::NAN, f64::NAN);
    for (i, q) in points.iter().enumerate() {
        let (x, y) = (q.x, q.y);
        if i == 0 {
            p.cmd('M', x, y);
        } else if t <= 0.0 {
            p.cmd('L', px, y);
            p.cmd('L', x, y);
        } else {
            let x1 = px * (1.0 - t) + x * t;
            p.cmd('L', x1, py);
            p.cmd('L', x1, y);
        }
        px = x;
        py = y;
    }
    if 0.0 < t && t < 1.0 && points.len() >= 2 {
        p.cmd('L', px, py);
    }
    if points.len() == 1 {
        p.0.push('Z');
    }
}

/// `curveBasis`.
fn basis(p: &mut D3Path, points: &[P]) {
    let (mut x0, mut y0, mut x1, mut y1) = (f64::NAN, f64::NAN, f64::NAN, f64::NAN);
    let curve = |p: &mut D3Path, x0: f64, y0: f64, x1: f64, y1: f64, x: f64, y: f64| {
        p.bezier(
            (2.0 * x0 + x1) / 3.0,
            (2.0 * y0 + y1) / 3.0,
            (x0 + 2.0 * x1) / 3.0,
            (y0 + 2.0 * y1) / 3.0,
            (x0 + 4.0 * x1 + x) / 6.0,
            (y0 + 4.0 * y1 + y) / 6.0,
        );
    };
    let mut state = 0;
    for q in points {
        let (x, y) = (q.x, q.y);
        match state {
            0 => {
                state = 1;
                p.cmd('M', x, y);
            }
            1 => state = 2,
            2 => {
                state = 3;
                p.cmd('L', (5.0 * x0 + x1) / 6.0, (5.0 * y0 + y1) / 6.0);
                curve(p, x0, y0, x1, y1, x, y);
            }
            _ => curve(p, x0, y0, x1, y1, x, y),
        }
        x0 = x1;
        x1 = x;
        y0 = y1;
        y1 = y;
    }
    match state {
        3 => {
            curve(p, x0, y0, x1, y1, x1, y1);
            p.cmd('L', x1, y1);
        }
        2 => p.cmd('L', x1, y1),
        1 => p.0.push('Z'),
        _ => {}
    }
}

/// The bounding box (left, top, right, bottom) of an absolute path made of
/// `M`, `L`, `Q` and line hop `A` commands: the points, the extrema of the
/// quadratic curves, and the far point of each semicircle hop.
pub(crate) fn path_bounds(d: &str) -> Option<(f64, f64, f64, f64)> {
    let mut b = (
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    );
    let mut add = |x: f64, y: f64| {
        b.0 = b.0.min(x);
        b.1 = b.1.min(y);
        b.2 = b.2.max(x);
        b.3 = b.3.max(y);
    };
    let mut cur = (0.0, 0.0);
    let mut nums: Vec<f64> = Vec::with_capacity(8);
    let bytes = d.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let cmd = bytes[i];
        i += 1;
        if !cmd.is_ascii_alphabetic() {
            continue;
        }
        nums.clear();
        let start = i;
        while i < bytes.len() && !(bytes[i].is_ascii_alphabetic() && bytes[i] != b'e') {
            i += 1;
        }
        nums.extend(
            d[start..i]
                .split(|c: char| c == ',' || c.is_whitespace())
                .filter_map(|t| t.parse::<f64>().ok()),
        );
        match cmd {
            b'M' | b'L' => {
                for p in nums.chunks_exact(2) {
                    cur = (p[0], p[1]);
                    add(p[0], p[1]);
                }
            }
            b'Q' => {
                for q in nums.chunks_exact(4) {
                    let (p0, c, p2) = (cur, (q[0], q[1]), (q[2], q[3]));
                    add(p2.0, p2.1);
                    let extremum = |a: f64, b: f64, e: f64| {
                        let den = a - 2.0 * b + e;
                        (den.abs() > 1e-12)
                            .then_some((a - b) / den)
                            .filter(|t| *t > 0.0 && *t < 1.0)
                    };
                    for t in [extremum(p0.0, c.0, p2.0), extremum(p0.1, c.1, p2.1)]
                        .into_iter()
                        .flatten()
                    {
                        let f = |u: f64, v: f64, w: f64| {
                            (1.0 - t) * (1.0 - t) * u + 2.0 * (1.0 - t) * t * v + t * t * w
                        };
                        add(f(p0.0, c.0, p2.0), f(p0.1, c.1, p2.1));
                    }
                    cur = p2;
                }
            }
            b'A' => {
                for a in nums.chunks_exact(7) {
                    let (r, sweep, end) = (a[0], a[4], (a[5], a[6]));
                    let (mx, my) = ((cur.0 + end.0) / 2.0, (cur.1 + end.1) / 2.0);
                    let (dx, dy) = (end.0 - cur.0, end.1 - cur.1);
                    let half = (dx * dx + dy * dy).sqrt() / 2.0;
                    if half > 0.0 && (half - r).abs() < 1e-6 {
                        // A semicircle: its far point is off the chord's
                        // middle, on the side the sweep turns to.
                        let (nx, ny) = (dy / (2.0 * half), -dx / (2.0 * half));
                        let s = if sweep != 0.0 { 1.0 } else { -1.0 };
                        add(mx + s * r * nx, my + s * r * ny);
                    }
                    cur = end;
                    add(end.0, end.1);
                }
            }
            _ => {}
        }
    }
    b.0.is_finite().then_some(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn step_matches_d3() {
        let pts = [
            P::new(108.0, 99.0),
            P::new(207.5, 99.0),
            P::new(207.5, 22.5),
        ];
        assert_eq!(
            d3_line(&pts, "step"),
            "M108,99L157.75,99L157.75,99L207.5,99L207.5,22.5L207.5,22.5"
        );
    }
}
