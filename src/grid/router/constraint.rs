//! `routerConstraint.ts`: route validity and pair-separation checks.

use super::ctx::{Cid, Ctx};
use super::geom::*;
use super::planning::{EndpointCandidate, LANE_SEPARATION_PX, TERMINAL_APPROACH_PX};
use super::topology::ROUTE_CLEARANCE_PX;
use super::types::{Point, RouterRect};

fn canonicalize_orthogonal_polyline(points: &[Point]) -> Option<Vec<Point>> {
    if points.len() < 2 || points.iter().any(|p| !p.x.is_finite() || !p.y.is_finite()) {
        return None;
    }
    let mut collapsed: Vec<Point> = vec![points[0]];
    for index in 1..points.len() {
        let point = points[index];
        let previous = *collapsed.last().unwrap();
        let near = (point.x - previous.x).abs() <= PIXEL_EPSILON
            && (point.y - previous.y).abs() <= PIXEL_EPSILON;
        if !near {
            collapsed.push(point);
            continue;
        }
        if index != points.len() - 1 {
            continue;
        }
        while collapsed.len() > 1 {
            let before = collapsed[collapsed.len() - 2];
            if (point.x - before.x).abs() > PIXEL_EPSILON
                || (point.y - before.y).abs() > PIXEL_EPSILON
            {
                break;
            }
            collapsed.pop();
        }
        if collapsed.len() == 1 {
            return None;
        }
        let last = collapsed.len() - 1;
        collapsed[last] = point;
    }
    if collapsed.len() < 2 {
        return None;
    }
    // true = H
    let mut orientations: Vec<bool> = Vec::with_capacity(collapsed.len());
    for w in collapsed.windows(2) {
        let dx = (w[1].x - w[0].x).abs();
        let dy = (w[1].y - w[0].y).abs();
        if dy <= PIXEL_EPSILON {
            orientations.push(true);
        } else if dx <= PIXEL_EPSILON {
            orientations.push(false);
        } else {
            return None;
        }
    }
    let mut canonical = collapsed.clone();
    let axis = |p: &Point, h: bool| if h { p.y } else { p.x };
    let mut start = 0;
    while start < orientations.len() {
        let h = orientations[start];
        let mut end = start + 1;
        while end < orientations.len() && orientations[end] == h {
            end += 1;
        }
        if start == 0
            && end == collapsed.len() - 1
            && axis(&collapsed[start], h) != axis(&collapsed[end], h)
        {
            return None;
        }
        let coordinate = if end == collapsed.len() - 1 {
            axis(&collapsed[end], h)
        } else {
            axis(&collapsed[start], h)
        };
        for p in start..=end {
            if (axis(&collapsed[p], h) - coordinate).abs() > PIXEL_EPSILON {
                return None;
            }
            if h {
                canonical[p].y = coordinate;
            } else {
                canonical[p].x = coordinate;
            }
        }
        start = end;
    }
    Some(canonical)
}

fn segment_enters_rect(a: Point, b: Point, rect: &RouterRect) -> bool {
    if a.y == b.y {
        return a.y > rect.top
            && a.y < rect.bottom
            && js_max(a.x, b.x) > rect.left
            && js_min(a.x, b.x) < rect.right;
    }
    if a.x == b.x {
        return a.x > rect.left
            && a.x < rect.right
            && js_max(a.y, b.y) > rect.top
            && js_min(a.y, b.y) < rect.bottom;
    }
    true
}

fn inflated(rect: RouterRect) -> RouterRect {
    RouterRect {
        left: rect.left - ROUTE_CLEARANCE_PX,
        right: rect.right + ROUTE_CLEARANCE_PX,
        top: rect.top - ROUTE_CLEARANCE_PX,
        bottom: rect.bottom + ROUTE_CLEARANCE_PX,
    }
}

fn points_of(segments: &[Segment]) -> Vec<Point> {
    let mut out = Vec::with_capacity(segments.len() + 1);
    out.push(segments[0].a);
    for s in segments {
        out.push(s.b);
    }
    out
}

fn children_clear(
    ctx: &Ctx,
    points: &[Point],
    container: Cid,
    start_owner: Option<usize>,
    end_owner: Option<usize>,
) -> bool {
    let children = match ctx.children.get(container) {
        Some(c) => c,
        None => return true,
    };
    for &obstacle in children {
        let own = ctx.rect(obstacle).router();
        let rect = inflated(own);
        for index in 0..points.len() - 1 {
            let terminal = (Some(obstacle) == start_owner && index == 0)
                || (Some(obstacle) == end_owner && index == points.len() - 2);
            if terminal {
                if segment_enters_rect(points[index], points[index + 1], &own) {
                    return false;
                }
                continue;
            }
            if segment_enters_rect(points[index], points[index + 1], &rect) {
                return false;
            }
        }
    }
    true
}

/// `validateSameContainerRoute`.
pub(crate) fn validate_same_container_route(
    ctx: &Ctx,
    points: &[Point],
    source: usize,
    target: usize,
    container: Cid,
) -> bool {
    let Some(canonical) = canonicalize_orthogonal_polyline(points) else {
        return false;
    };
    let segments = normalized_segments(&canonical);
    let normalized = if segments.is_empty() {
        canonical
    } else {
        points_of(&segments)
    };
    if normalized.len() < 2 {
        return false;
    }
    if segments.len() > 1 {
        let first = segments[0];
        let last = segments[segments.len() - 1];
        if (first.a.x - first.b.x).abs() + (first.a.y - first.b.y).abs() < TERMINAL_APPROACH_PX
            || (last.a.x - last.b.x).abs() + (last.a.y - last.b.y).abs() < TERMINAL_APPROACH_PX
        {
            return false;
        }
    }
    children_clear(ctx, &normalized, container, Some(source), Some(target))
}

/// `validateContainerSegment`. Owners are node indices (`None` for an id
/// that names no child of the container, such as the root).
pub(crate) fn validate_container_segment(
    ctx: &Ctx,
    points: &[Point],
    start_owner: Option<usize>,
    end_owner: Option<usize>,
    container: Cid,
) -> bool {
    let Some(canonical) = canonicalize_orthogonal_polyline(points) else {
        return false;
    };
    let normalized = normalize_polyline(&canonical);
    if normalized.len() < 2 {
        return false;
    }
    children_clear(ctx, &normalized, container, start_owner, end_owner)
}

/// `OrthogonalSegment`: orientation `true` is H.
#[derive(Clone, Copy, Debug)]
pub(crate) struct OSeg {
    pub a: Point,
    pub b: Point,
    pub h: bool,
}

/// `nonterminalSegments`, appended to `out`.
pub(crate) fn nonterminal_segments_into(points: &[Point], out: &mut Vec<OSeg>) {
    let segments = normalized_segments(points);
    let start = out.len();
    if segments.is_empty() {
        return;
    }
    // normalizePolyline never yields Z segments; V stands for any non-H one.
    for s in &segments {
        out.push(OSeg {
            a: s.a,
            b: s.b,
            h: s.o == Ori::H,
        });
    }
    let n = out.len() - start;
    if n == 1 {
        let s = out[start];
        if (s.a.x - s.b.x).abs() + (s.a.y - s.b.y).abs() <= TERMINAL_APPROACH_PX * 2.0 {
            out.truncate(start);
            return;
        }
    }
    let trim = |s: &mut OSeg, at_start: bool| {
        if s.h {
            let d = sign(s.b.x - s.a.x);
            if at_start {
                s.a.x += d * TERMINAL_APPROACH_PX;
            } else {
                s.b.x -= d * TERMINAL_APPROACH_PX;
            }
        } else {
            let d = sign(s.b.y - s.a.y);
            if at_start {
                s.a.y += d * TERMINAL_APPROACH_PX;
            } else {
                s.b.y -= d * TERMINAL_APPROACH_PX;
            }
        }
    };
    trim(&mut out[start], true);
    let last = out.len() - 1;
    trim(&mut out[last], false);
    let mut w = start;
    for r in start..out.len() {
        let s = out[r];
        if s.a.x != s.b.x || s.a.y != s.b.y {
            out[w] = s;
            w += 1;
        }
    }
    out.truncate(w);
}

pub(crate) fn nonterminal_segments(points: &[Point]) -> Vec<OSeg> {
    let mut out = Vec::new();
    nonterminal_segments_into(points, &mut out);
    out
}

/// JavaScript `Math.sign`.
#[inline]
pub(crate) fn sign(v: f64) -> f64 {
    if v > 0.0 {
        1.0
    } else if v < 0.0 {
        -1.0
    } else {
        v
    }
}

#[inline]
fn span(s: &OSeg) -> (f64, f64) {
    if s.h {
        (js_min(s.a.x, s.b.x), js_max(s.a.x, s.b.x))
    } else {
        (js_min(s.a.y, s.b.y), js_max(s.a.y, s.b.y))
    }
}

/// `pairSegmentsConflict`.
#[inline]
pub(crate) fn pair_segments_conflict(candidate: &OSeg, committed: &OSeg) -> bool {
    if candidate.h != committed.h {
        return false;
    }
    let first = span(candidate);
    let second = span(committed);
    let overlap = js_max(0.0, js_min(first.1, second.1) - js_max(first.0, second.0));
    if overlap <= 0.0 {
        return false;
    }
    let separation = if candidate.h {
        (candidate.a.y - committed.a.y).abs()
    } else {
        (candidate.a.x - committed.a.x).abs()
    };
    (separation == 0.0 && overlap >= LANE_SEPARATION_PX)
        || (separation > 0.0 && separation < LANE_SEPARATION_PX)
}

fn ends(points: &[Point]) -> [Point; 2] {
    [points[0], points[points.len() - 1]]
}

fn ports_shared(a: &[Point; 2], b: &[Point; 2]) -> bool {
    a.iter().any(|p| b.iter().any(|o| p.x == o.x && p.y == o.y))
}

/// `routeSatisfiesPairConstraints`.
pub(crate) fn route_satisfies_pair_constraints(
    points: &[Point],
    pair_routes: &[Vec<Point>],
) -> bool {
    if pair_routes.is_empty() {
        return true;
    }
    let normalized = normalize_polyline(points);
    let candidate_ports = ends(&normalized);
    let candidate_segments = nonterminal_segments(&normalized);
    pair_routes.iter().all(|route| {
        let committed = normalize_polyline(route);
        if ports_shared(&candidate_ports, &ends(&committed)) {
            return false;
        }
        if candidate_segments.is_empty() {
            return true;
        }
        let committed_segments = nonterminal_segments(&committed);
        candidate_segments.iter().all(|c| {
            committed_segments
                .iter()
                .all(|s| !pair_segments_conflict(c, s))
        })
    })
}

/// `routeHasDistinctPairPorts`.
pub(crate) fn route_has_distinct_pair_ports(points: &[Point], pair_routes: &[Vec<Point>]) -> bool {
    if pair_routes.is_empty() {
        return true;
    }
    let normalized = normalize_polyline(points);
    let candidate_ports = ends(&normalized);
    pair_routes.iter().all(|route| {
        let committed = normalize_polyline(route);
        !ports_shared(&candidate_ports, &ends(&committed))
    })
}

/// The nonterminal segments of every committed pair route, for
/// [`pair_arc_allowed`].
pub(crate) fn pair_route_segments(pair_routes: &[Vec<Point>]) -> Vec<OSeg> {
    let mut out = Vec::new();
    for route in pair_routes {
        nonterminal_segments_into(route, &mut out);
    }
    out
}

/// `pairArcAllowed`, over [`pair_route_segments`].
#[inline]
pub(crate) fn pair_arc_allowed(from: Point, to: Point, segments: &[OSeg]) -> bool {
    let candidate = OSeg {
        a: from,
        b: to,
        h: from.y == to.y,
    };
    segments
        .iter()
        .all(|s| !pair_segments_conflict(&candidate, s))
}

/// `endpointPairLowerBound`.
pub(crate) fn endpoint_pair_lower_bound(
    source: &EndpointCandidate,
    target: &EndpointCandidate,
) -> (f64, f64) {
    let so_h = source.side.is_vertical();
    let to_h = target.side.is_vertical();
    let dx = (source.connect.x - target.connect.x).abs();
    let dy = (source.connect.y - target.connect.y).abs();
    let b = |v: bool| if v { 1.0 } else { 0.0 };
    let bends = if dx == 0.0 && dy == 0.0 {
        b(so_h != to_h)
    } else if dx == 0.0 || dy == 0.0 {
        let path_h = dx != 0.0;
        b(so_h != path_h) + b(to_h != path_h)
    } else {
        js_min(b(!so_h) + 1.0 + b(to_h), b(so_h) + 1.0 + b(!to_h))
    };
    (TERMINAL_APPROACH_PX * 2.0 + dx + dy, bends)
}
