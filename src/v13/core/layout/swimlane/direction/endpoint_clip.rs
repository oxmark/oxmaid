//! `direction/endpointClip.ts`: route ends clipped to the node boxes and moved clear of
//! their corners, and the doubled end points the renderer expects.

use super::super::{jmax, jmin, pt, Edge, Node, Pt, RSide, Rect};
use super::geometry::{
    dedupe, orthogonalize, point_inside_rect, rect_of_node, same_point, same_x, same_y, simplify,
};
use super::label_anchoring::NodeMap;
use super::terminal_geometry::EPS;

const INSIDE_EPS: f64 = 0.5;
pub(crate) const CORNER_CLEARANCE: f64 = 4.0;

/// `endpointContextFor`: the source and target boxes of an edge with enough points.
pub(crate) fn end_rects(
    edge: &Edge,
    nodes: &[Node],
    map: &NodeMap,
    min_points: usize,
) -> Option<(Option<Rect>, Option<Rect>)> {
    if edge.is_layout_only || edge.points.as_ref().is_none_or(|p| p.len() < min_points) {
        return None;
    }
    let rect = |id: &str| {
        if id.is_empty() {
            None
        } else {
            map.get(nodes, id).and_then(rect_of_node)
        }
    };
    Some((rect(&edge.start), rect(&edge.end)))
}

fn enter_point(outside: Pt, inside: Pt, r: &Rect) -> Pt {
    if same_y(outside, inside, EPS) {
        return pt(if outside.x < r.left { r.left } else { r.right }, outside.y);
    }
    if same_x(outside, inside, EPS) {
        return pt(outside.x, if outside.y < r.top { r.top } else { r.bottom });
    }
    pt(
        jmin(r.right, jmax(r.left, outside.x)),
        jmin(r.bottom, jmax(r.top, outside.y)),
    )
}

fn clip_endpoint(points: Vec<Pt>, r: &Rect, at_start: bool) -> Vec<Pt> {
    let n = points.len() as i64;
    let step: i64 = if at_start { 1 } else { -1 };
    let mut out = if at_start { 0 } else { n - 1 };
    while out >= 0 && out < n && point_inside_rect(points[out as usize], r, INSIDE_EPS) {
        out += step;
    }
    if out < 0 || out >= n {
        return points;
    }
    let inside = out - step;
    if inside < 0 || inside >= n {
        return points;
    }
    let entry = enter_point(points[out as usize], points[inside as usize], r);
    let o = out as usize;
    if at_start {
        let mut v = vec![entry];
        v.extend_from_slice(&points[o..]);
        v
    } else {
        let mut v = points[..=o].to_vec();
        v.push(entry);
        v
    }
}

/// `clipEdgeEndpointsToNodeBoundaries`.
pub(crate) fn clip_edge_endpoints_to_node_boundaries(
    edges: &mut [Edge],
    nodes: &[Node],
    map: &NodeMap,
) {
    for e in edges.iter_mut() {
        let Some((sr, dr)) = end_rects(e, nodes, map, 2) else {
            continue;
        };
        let mut next = e.pts().to_vec();
        if let Some(r) = &sr {
            next = clip_endpoint(next, r, true);
        }
        if let Some(r) = &dr {
            next = clip_endpoint(next, r, false);
        }
        next = simplify(orthogonalize(&next));
        next = clear_straight(&next, sr.as_ref(), dr.as_ref()).unwrap_or(next);
        e.points = Some(simplify(orthogonalize(&next)));
    }
}

/// `snapEndpointToBoundary`: `None` when the end stays as it is.
fn snap_endpoint(inner: Pt, endpoint: Pt, r: &Rect, approach: bool) -> Option<Pt> {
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

/// `firstDistinctAdjacent`.
pub(crate) fn first_distinct_adjacent(points: &[Pt], end: usize, forward: bool) -> Option<Pt> {
    let endpoint = points[end];
    let mut i = end as i64;
    let step = if forward { 1 } else { -1 };
    i += step;
    while i >= 0 && (i as usize) < points.len() {
        if !same_point(points[i as usize], endpoint, EPS) {
            return Some(points[i as usize]);
        }
        i += step;
    }
    let j = end as i64 + step;
    (j >= 0 && (j as usize) < points.len()).then(|| points[j as usize])
}

/// `cornerClearanceRange`.
pub(crate) fn corner_clearance_range(min: f64, max: f64) -> (f64, f64) {
    let lo = min + CORNER_CLEARANCE;
    let hi = max - CORNER_CLEARANCE;
    if lo <= hi {
        (lo, hi)
    } else {
        ((min + max) / 2.0, (min + max) / 2.0)
    }
}

fn clamp_corner(v: f64, min: f64, max: f64) -> f64 {
    let (lo, hi) = corner_clearance_range(min, max);
    jmin(hi, jmax(lo, v))
}

fn range_for_side(r: &Rect, side: RSide) -> (f64, f64) {
    if side.horizontal() {
        corner_clearance_range(r.top, r.bottom)
    } else {
        corner_clearance_range(r.left, r.right)
    }
}

/// `terminalSideForSegment`.
pub(crate) fn terminal_side(endpoint: Pt, adjacent: Pt, r: &Rect) -> Option<RSide> {
    let y_within = endpoint.y >= r.top - EPS && endpoint.y <= r.bottom + EPS;
    let x_within = endpoint.x >= r.left - EPS && endpoint.x <= r.right + EPS;
    if same_y(endpoint, adjacent, EPS) && y_within {
        if (endpoint.x - r.left).abs() < EPS {
            return Some(RSide::Left);
        }
        if (endpoint.x - r.right).abs() < EPS {
            return Some(RSide::Right);
        }
    }
    if same_x(endpoint, adjacent, EPS) && x_within {
        if (endpoint.y - r.top).abs() < EPS {
            return Some(RSide::Top);
        }
        if (endpoint.y - r.bottom).abs() < EPS {
            return Some(RSide::Bottom);
        }
    }
    None
}

fn straight_range(
    start: Pt,
    end: Pt,
    sr: Option<&Rect>,
    dr: Option<&Rect>,
    horizontal: bool,
) -> Option<(f64, f64)> {
    let mut ranges: Vec<(f64, f64)> = Vec::new();
    if let Some(r) = sr {
        if let Some(side) = terminal_side(start, end, r) {
            if side.horizontal() == horizontal {
                ranges.push(range_for_side(r, side));
            }
        }
    }
    if let Some(r) = dr {
        if let Some(side) = terminal_side(end, start, r) {
            if side.horizontal() == horizontal {
                ranges.push(range_for_side(r, side));
            }
        }
    }
    if ranges.is_empty() {
        return None;
    }
    let lo = ranges.iter().fold(f64::NEG_INFINITY, |m, r| jmax(m, r.0));
    let hi = ranges.iter().fold(f64::INFINITY, |m, r| jmin(m, r.1));
    (lo <= hi).then_some((lo, hi))
}

fn clear_straight_axis(
    start: Pt,
    end: Pt,
    sr: Option<&Rect>,
    dr: Option<&Rect>,
    horizontal: bool,
) -> Option<Vec<Pt>> {
    let (lo, hi) = straight_range(start, end, sr, dr, horizontal)?;
    let current = if horizontal { start.y } else { start.x };
    let next = jmin(hi, jmax(lo, current));
    if (next - current).abs() < EPS {
        return None;
    }
    Some(if horizontal {
        vec![pt(start.x, next), pt(end.x, next)]
    } else {
        vec![pt(next, start.y), pt(next, end.y)]
    })
}

/// `clearStraightEndpointCornerConnections`: `None` when the points stay as they are.
pub(crate) fn clear_straight(
    points: &[Pt],
    sr: Option<&Rect>,
    dr: Option<&Rect>,
) -> Option<Vec<Pt>> {
    if points.len() != 2 {
        return None;
    }
    let (start, end) = (points[0], points[1]);
    if same_y(start, end, EPS) {
        return clear_straight_axis(start, end, sr, dr, true);
    }
    if same_x(start, end, EPS) {
        return clear_straight_axis(start, end, sr, dr, false);
    }
    None
}

fn clear_endpoint_corner(points: Vec<Pt>, r: &Rect, at_start: bool) -> Vec<Pt> {
    if points.len() < 2 {
        return points;
    }
    let end = if at_start { 0 } else { points.len() - 1 };
    let endpoint = points[end];
    let Some(adjacent) = first_distinct_adjacent(&points, end, at_start) else {
        return points;
    };
    let Some(side) = terminal_side(endpoint, adjacent, r) else {
        return points;
    };
    let horizontal = side.horizontal();
    let adjusted = if horizontal {
        pt(endpoint.x, clamp_corner(endpoint.y, r.top, r.bottom))
    } else {
        pt(clamp_corner(endpoint.x, r.left, r.right), endpoint.y)
    };
    if same_point(endpoint, adjusted, EPS) {
        return points;
    }
    let mut next = points.clone();
    let mut i = end as i64;
    let step = if at_start { 1 } else { -1 };
    while i >= 0 && (i as usize) < points.len() {
        let p = points[i as usize];
        if horizontal && !same_y(p, endpoint, EPS) {
            break;
        }
        if !horizontal && !same_x(p, endpoint, EPS) {
            break;
        }
        if horizontal {
            next[i as usize].y = adjusted.y;
        } else {
            next[i as usize].x = adjusted.x;
        }
        i += step;
    }
    next
}

fn border_side(a: Pt, b: Pt, r: &Rect) -> Option<RSide> {
    let x_within = jmin(a.x, b.x) >= r.left - EPS && jmax(a.x, b.x) <= r.right + EPS;
    let y_within = jmin(a.y, b.y) >= r.top - EPS && jmax(a.y, b.y) <= r.bottom + EPS;
    if (a.y - r.top).abs() < EPS && (b.y - r.top).abs() < EPS && x_within {
        return Some(RSide::Top);
    }
    if (a.y - r.bottom).abs() < EPS && (b.y - r.bottom).abs() < EPS && x_within {
        return Some(RSide::Bottom);
    }
    if (a.x - r.left).abs() < EPS && (b.x - r.left).abs() < EPS && y_within {
        return Some(RSide::Left);
    }
    if (a.x - r.right).abs() < EPS && (b.x - r.right).abs() < EPS && y_within {
        return Some(RSide::Right);
    }
    None
}

fn leaves_outward(side: RSide, from: Pt, to: Pt, r: &Rect) -> bool {
    match side {
        RSide::Top => same_x(from, to, EPS) && to.y < r.top - EPS,
        RSide::Bottom => same_x(from, to, EPS) && to.y > r.bottom + EPS,
        RSide::Left => same_y(from, to, EPS) && to.x < r.left - EPS,
        RSide::Right => same_y(from, to, EPS) && to.x > r.right + EPS,
    }
}

fn collapse_own_border_stub(points: Vec<Pt>, r: &Rect, at_start: bool) -> Vec<Pt> {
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

fn snap_and_collapse(points: Vec<Pt>, sr: Option<&Rect>, dr: Option<&Rect>) -> Vec<Pt> {
    let mut next = points;
    if let Some(r) = sr {
        if let Some(adj) = first_distinct_adjacent(&next, 0, true) {
            if let Some(s) = snap_endpoint(adj, next[0], r, false) {
                next[0] = s;
            }
        }
        next = collapse_own_border_stub(next, r, true);
    }
    if let Some(r) = dr {
        let last = next.len() - 1;
        if let Some(adj) = first_distinct_adjacent(&next, last, false) {
            if let Some(s) = snap_endpoint(adj, next[last], r, true) {
                next[last] = s;
            }
        }
        next = collapse_own_border_stub(next, r, false);
    }
    if let Some(cleared) = clear_straight(&next, sr, dr) {
        return cleared;
    }
    if next.len() == 2 {
        return next;
    }
    if let Some(r) = sr {
        next = clear_endpoint_corner(next, r, true);
    }
    if let Some(r) = dr {
        next = clear_endpoint_corner(next, r, false);
    }
    next
}

/// `prepareEdgeEndpointsForRenderer` on one edge.
pub(crate) fn prepare_edge(e: &mut Edge, nodes: &[Node], map: &NodeMap) {
    let Some((sr, dr)) = end_rects(e, nodes, map, 2) else {
        return;
    };
    let input = dedupe(e.pts(), EPS);
    let p = snap_and_collapse(input, sr.as_ref(), dr.as_ref());
    if p.len() < 3 {
        e.points = Some(p);
        return;
    }
    let mut d = Vec::with_capacity(p.len() + 2);
    d.push(p[0]);
    d.push(p[0]);
    d.extend_from_slice(&p[1..p.len() - 1]);
    d.push(p[p.len() - 1]);
    d.push(p[p.len() - 1]);
    e.points = Some(d);
}

/// `prepareEdgeEndpointsForRenderer`.
pub(crate) fn prepare_edge_endpoints_for_renderer(
    edges: &mut [Edge],
    nodes: &[Node],
    map: &NodeMap,
) {
    for e in edges.iter_mut() {
        prepare_edge(e, nodes, map);
    }
}
