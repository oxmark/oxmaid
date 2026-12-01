//! `direction/endpointClip.ts`: links clipped to, and docked on, the border
//! of their end nodes.

use super::geometry::{orthogonalize, same_point, same_x, same_y, simplify};
use super::{pt, Bounds, LNode, Layout, Pt};

const EPS: f64 = 1e-3;
const INSIDE_EPS: f64 = 0.5;
const CORNER_CLEARANCE: f64 = 4.0;

#[derive(Clone, Copy, PartialEq)]
enum Side {
    Top,
    Bottom,
    Left,
    Right,
}

/// `rectOfNodeBounds`: the node's box, when it has a size.
pub(super) fn node_rect(n: &LNode) -> Option<Bounds> {
    let (cx, cy) = (n.x.unwrap_or(0.0), n.y.unwrap_or(0.0));
    let (w, h) = (n.width.unwrap_or(0.0), n.height.unwrap_or(0.0));
    (w > 0.0 && h > 0.0).then(|| Bounds {
        left: cx - w / 2.0,
        right: cx + w / 2.0,
        top: cy - h / 2.0,
        bottom: cy + h / 2.0,
    })
}

fn point_inside(p: Pt, r: &Bounds, buffer: f64) -> bool {
    p.x > r.left + buffer
        && p.x < r.right - buffer
        && p.y > r.top + buffer
        && p.y < r.bottom - buffer
}

pub(super) fn dedupe_points(points: &[Pt], e: f64) -> Vec<Pt> {
    let mut out: Vec<Pt> = Vec::new();
    for &p in points {
        if out.last().map_or(true, |&l| !same_point(l, p, e)) {
            out.push(p);
        }
    }
    out
}

/// The end rectangles of each drawn link: `(edge index, source, target)`.
fn contexts(layout: &Layout, min_points: usize) -> Vec<(usize, Option<Bounds>, Option<Bounds>)> {
    let idx = layout.index();
    let rect = |id: &str| idx.get(id).and_then(|&i| node_rect(&layout.nodes[i]));
    layout
        .edges
        .iter()
        .enumerate()
        .filter(|(_, e)| {
            !e.is_layout_only && e.points.as_ref().is_some_and(|p| p.len() >= min_points)
        })
        .map(|(i, e)| (i, rect(&e.start), rect(&e.end)))
        .collect()
}

fn segment_enter_point(outside: Pt, inside: Pt, r: &Bounds) -> Pt {
    if same_y(outside, inside, EPS) {
        let x = if outside.x < r.left { r.left } else { r.right };
        return pt(x, outside.y);
    }
    if same_x(outside, inside, EPS) {
        let y = if outside.y < r.top { r.top } else { r.bottom };
        return pt(outside.x, y);
    }
    pt(
        r.right.min(r.left.max(outside.x)),
        r.bottom.min(r.top.max(outside.y)),
    )
}

fn clip_endpoint(points: Vec<Pt>, r: &Bounds, at_start: bool) -> Vec<Pt> {
    let n = points.len() as isize;
    let step: isize = if at_start { 1 } else { -1 };
    let mut outside = if at_start { 0 } else { n - 1 };
    while outside >= 0 && outside < n && point_inside(points[outside as usize], r, INSIDE_EPS) {
        outside += step;
    }
    if outside < 0 || outside >= n {
        return points;
    }
    let inside = outside - step;
    if inside < 0 || inside >= n {
        return points;
    }
    let (o, i) = (outside as usize, inside as usize);
    let entry = segment_enter_point(points[o], points[i], r);
    if at_start {
        let mut out = vec![entry];
        out.extend_from_slice(&points[o..]);
        out
    } else {
        let mut out = points[..=o].to_vec();
        out.push(entry);
        out
    }
}

/// `clipEdgeEndpointsToNodeBoundaries`.
pub(super) fn clip_edge_endpoints(layout: &mut Layout) {
    for (i, src, dst) in contexts(layout, 2) {
        let mut next = layout.edges[i].points.clone().unwrap_or_default();
        if let Some(r) = &src {
            next = clip_endpoint(next, r, true);
        }
        if let Some(r) = &dst {
            next = clip_endpoint(next, r, false);
        }
        next = simplify(&orthogonalize(&next));
        next = clear_straight(next, src.as_ref(), dst.as_ref()).0;
        layout.edges[i].points = Some(simplify(&orthogonalize(&next)));
    }
}

fn snap_endpoint(inner: Pt, endpoint: Pt, r: &Bounds, approach: bool) -> Option<Pt> {
    if same_y(inner, endpoint, EPS) {
        if endpoint.y < r.top - EPS || endpoint.y > r.bottom + EPS {
            return None;
        }
        if approach {
            if inner.x < r.left - EPS {
                return Some(pt(r.left, inner.y));
            }
            if inner.x > r.right + EPS {
                return Some(pt(r.right, inner.y));
            }
        }
        let to_left = (endpoint.x - r.left).abs() <= (endpoint.x - r.right).abs();
        return Some(pt(if to_left { r.left } else { r.right }, inner.y));
    }
    if same_x(inner, endpoint, EPS) {
        if endpoint.x < r.left - EPS || endpoint.x > r.right + EPS {
            return None;
        }
        if approach {
            if inner.y < r.top - EPS {
                return Some(pt(inner.x, r.top));
            }
            if inner.y > r.bottom + EPS {
                return Some(pt(inner.x, r.bottom));
            }
        }
        let to_top = (endpoint.y - r.top).abs() <= (endpoint.y - r.bottom).abs();
        return Some(pt(inner.x, if to_top { r.top } else { r.bottom }));
    }
    None
}

fn first_distinct_adjacent(points: &[Pt], index: usize, step: isize) -> Option<Pt> {
    let endpoint = points[index];
    let mut k = index as isize + step;
    while k >= 0 && (k as usize) < points.len() {
        let c = points[k as usize];
        if !same_point(c, endpoint, EPS) {
            return Some(c);
        }
        k += step;
    }
    let k = index as isize + step;
    (k >= 0 && (k as usize) < points.len()).then(|| points[k as usize])
}

fn clearance_range(min: f64, max: f64) -> (f64, f64) {
    let (lo, hi) = (min + CORNER_CLEARANCE, max - CORNER_CLEARANCE);
    if lo <= hi {
        (lo, hi)
    } else {
        ((min + max) / 2.0, (min + max) / 2.0)
    }
}

fn clamp_clearance(v: f64, min: f64, max: f64) -> f64 {
    let (lo, hi) = clearance_range(min, max);
    hi.min(lo.max(v))
}

fn side_range(r: &Bounds, side: Side) -> (f64, f64) {
    if horizontal_side(side) {
        clearance_range(r.top, r.bottom)
    } else {
        clearance_range(r.left, r.right)
    }
}

fn terminal_side(endpoint: Pt, adjacent: Pt, r: &Bounds) -> Option<Side> {
    let y_within = endpoint.y >= r.top - EPS && endpoint.y <= r.bottom + EPS;
    let x_within = endpoint.x >= r.left - EPS && endpoint.x <= r.right + EPS;
    if same_y(endpoint, adjacent, EPS) && y_within {
        if (endpoint.x - r.left).abs() < EPS {
            return Some(Side::Left);
        }
        if (endpoint.x - r.right).abs() < EPS {
            return Some(Side::Right);
        }
    }
    if same_x(endpoint, adjacent, EPS) && x_within {
        if (endpoint.y - r.top).abs() < EPS {
            return Some(Side::Top);
        }
        if (endpoint.y - r.bottom).abs() < EPS {
            return Some(Side::Bottom);
        }
    }
    None
}

fn horizontal_side(side: Side) -> bool {
    matches!(side, Side::Left | Side::Right)
}

fn clear_straight_axis(
    start: Pt,
    end: Pt,
    src: Option<&Bounds>,
    dst: Option<&Bounds>,
    horizontal: bool,
) -> Option<Vec<Pt>> {
    let mut ranges = Vec::new();
    if let Some(r) = src {
        if let Some(side) = terminal_side(start, end, r) {
            if horizontal_side(side) == horizontal {
                ranges.push(side_range(r, side));
            }
        }
    }
    if let Some(r) = dst {
        if let Some(side) = terminal_side(end, start, r) {
            if horizontal_side(side) == horizontal {
                ranges.push(side_range(r, side));
            }
        }
    }
    if ranges.is_empty() {
        return None;
    }
    let lo = ranges.iter().map(|r| r.0).fold(f64::NEG_INFINITY, f64::max);
    let hi = ranges.iter().map(|r| r.1).fold(f64::INFINITY, f64::min);
    if lo > hi {
        return None;
    }
    let current = if horizontal { start.y } else { start.x };
    let next = hi.min(lo.max(current));
    if (next - current).abs() < EPS {
        return None;
    }
    Some(if horizontal {
        vec![pt(start.x, next), pt(end.x, next)]
    } else {
        vec![pt(next, start.y), pt(next, end.y)]
    })
}

/// `clearStraightEndpointCornerConnections`, with whether it changed the
/// route.
fn clear_straight(points: Vec<Pt>, src: Option<&Bounds>, dst: Option<&Bounds>) -> (Vec<Pt>, bool) {
    if points.len() != 2 {
        return (points, false);
    }
    let (start, end) = (points[0], points[1]);
    let cleared = if same_y(start, end, EPS) {
        clear_straight_axis(start, end, src, dst, true)
    } else if same_x(start, end, EPS) {
        clear_straight_axis(start, end, src, dst, false)
    } else {
        None
    };
    match cleared {
        Some(p) => (p, true),
        None => (points, false),
    }
}

fn clear_endpoint_corner(points: Vec<Pt>, r: &Bounds, at_start: bool) -> Vec<Pt> {
    if points.len() < 2 {
        return points;
    }
    let index = if at_start { 0 } else { points.len() - 1 };
    let step: isize = if at_start { 1 } else { -1 };
    let endpoint = points[index];
    let Some(adjacent) = first_distinct_adjacent(&points, index, step) else {
        return points;
    };
    let Some(side) = terminal_side(endpoint, adjacent, r) else {
        return points;
    };
    let horizontal = horizontal_side(side);
    let adjusted = if horizontal {
        pt(endpoint.x, clamp_clearance(endpoint.y, r.top, r.bottom))
    } else {
        pt(clamp_clearance(endpoint.x, r.left, r.right), endpoint.y)
    };
    if same_point(endpoint, adjusted, EPS) {
        return points;
    }
    let mut next = points.clone();
    let mut k = index as isize;
    while k >= 0 && (k as usize) < points.len() {
        let p = points[k as usize];
        if horizontal && !same_y(p, endpoint, EPS) {
            break;
        }
        if !horizontal && !same_x(p, endpoint, EPS) {
            break;
        }
        if horizontal {
            next[k as usize].y = adjusted.y;
        } else {
            next[k as usize].x = adjusted.x;
        }
        k += step;
    }
    next
}

fn border_side(a: Pt, b: Pt, r: &Bounds) -> Option<Side> {
    let x_within = a.x.min(b.x) >= r.left - EPS && a.x.max(b.x) <= r.right + EPS;
    let y_within = a.y.min(b.y) >= r.top - EPS && a.y.max(b.y) <= r.bottom + EPS;
    if (a.y - r.top).abs() < EPS && (b.y - r.top).abs() < EPS && x_within {
        return Some(Side::Top);
    }
    if (a.y - r.bottom).abs() < EPS && (b.y - r.bottom).abs() < EPS && x_within {
        return Some(Side::Bottom);
    }
    if (a.x - r.left).abs() < EPS && (b.x - r.left).abs() < EPS && y_within {
        return Some(Side::Left);
    }
    if (a.x - r.right).abs() < EPS && (b.x - r.right).abs() < EPS && y_within {
        return Some(Side::Right);
    }
    None
}

fn leaves_outward(side: Side, from: Pt, to: Pt, r: &Bounds) -> bool {
    match side {
        Side::Top => same_x(from, to, EPS) && to.y < r.top - EPS,
        Side::Bottom => same_x(from, to, EPS) && to.y > r.bottom + EPS,
        Side::Left => same_y(from, to, EPS) && to.x < r.left - EPS,
        Side::Right => same_y(from, to, EPS) && to.x > r.right + EPS,
    }
}

fn collapse_own_border_stub(points: Vec<Pt>, r: &Bounds, at_start: bool) -> Vec<Pt> {
    if points.len() < 3 {
        return points;
    }
    if at_start {
        if let Some(side) = border_side(points[0], points[1], r) {
            if leaves_outward(side, points[1], points[2], r) {
                return points[1..].to_vec();
            }
        }
        return points;
    }
    let last = points.len() - 1;
    if let Some(side) = border_side(points[last - 1], points[last], r) {
        if leaves_outward(side, points[last - 1], points[last - 2], r) {
            return points[..last].to_vec();
        }
    }
    points
}

fn snap_and_collapse(points: Vec<Pt>, src: Option<&Bounds>, dst: Option<&Bounds>) -> Vec<Pt> {
    let mut next = points;
    if let Some(r) = src {
        if let Some(adjacent) = first_distinct_adjacent(&next, 0, 1) {
            if let Some(s) = snap_endpoint(adjacent, next[0], r, false) {
                next[0] = s;
            }
        }
        next = collapse_own_border_stub(next, r, true);
    }
    if let Some(r) = dst {
        let last = next.len() - 1;
        if let Some(adjacent) = first_distinct_adjacent(&next, last, -1) {
            if let Some(s) = snap_endpoint(adjacent, next[last], r, true) {
                next[last] = s;
            }
        }
        next = collapse_own_border_stub(next, r, false);
    }
    let len = next.len();
    let (cleared, changed) = clear_straight(next, src, dst);
    if changed || len == 2 {
        return cleared;
    }
    next = cleared;
    if let Some(r) = src {
        next = clear_endpoint_corner(next, r, true);
    }
    if let Some(r) = dst {
        next = clear_endpoint_corner(next, r, false);
    }
    next
}

/// `prepareEdgeEndpointsForRenderer`: routes of three points or more get
/// their end points doubled, as the renderer expects.
pub(super) fn prepare_edge_endpoints(layout: &mut Layout) {
    for (i, src, dst) in contexts(layout, 2) {
        let input = dedupe_points(layout.edges[i].points.as_deref().unwrap_or_default(), EPS);
        if input.is_empty() {
            layout.edges[i].points = Some(input);
            continue;
        }
        let next = snap_and_collapse(input, src.as_ref(), dst.as_ref());
        if next.len() < 3 {
            layout.edges[i].points = Some(next);
            continue;
        }
        let n = next.len();
        let mut out = vec![next[0], next[0]];
        out.extend_from_slice(&next[1..n - 1]);
        out.push(next[n - 1]);
        out.push(next[n - 1]);
        layout.edges[i].points = Some(out);
    }
}
