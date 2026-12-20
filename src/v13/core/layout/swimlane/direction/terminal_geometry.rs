//! `direction/terminalGeometry.ts`: whether a moved route end stays clear of other
//! routes and of the nodes.

use super::super::config::ROUTE_TOUCH_TOLERANCE;
use super::super::{Axis, Edge, Pt, RSide, Rect};
use super::geometry::{
    dedupe, routes_touch_at_bend, same_axis_segments_overlap, segment_hits_any_rect, segments_of,
    segments_strictly_cross, RectEntry,
};

pub(crate) const EPS: f64 = 1e-3;
const OBSTACLE_BUFFER: f64 = 2.0;

/// `runsAlongFace`.
pub(crate) fn runs_along_face(side: RSide) -> Axis {
    if side.horizontal() {
        Axis::Y
    } else {
        Axis::X
    }
}

fn endpoint_through_face(p: Pt, r: &Rect, side: RSide) -> bool {
    let axis = runs_along_face(side);
    let (lo, hi) = (r.lo(axis), r.hi(axis));
    let outward = match side {
        RSide::Top => r.top - p.y,
        RSide::Bottom => p.y - r.bottom,
        RSide::Left => r.left - p.x,
        RSide::Right => p.x - r.right,
    };
    outward > -EPS && p.get(axis) >= lo - EPS && p.get(axis) <= hi + EPS
}

/// A node face (`{ node, rect, side }`).
pub(crate) struct Face<'a> {
    pub node_id: &'a str,
    pub rect: Rect,
    pub side: RSide,
}

/// `faceIsOwn`: no other edge ends on the face.
pub(crate) fn face_is_own(face: &Face, edge: usize, edges: &[Edge]) -> bool {
    face_is_own_except(face, &[edge], edges)
}

/// [`face_is_own`] over the edges outside `except`.
pub(crate) fn face_is_own_except(face: &Face, except: &[usize], edges: &[Edge]) -> bool {
    edges.iter().enumerate().all(|(k, other)| {
        if except.contains(&k) || other.is_layout_only {
            return true;
        }
        let p = other.pts();
        let ends = [
            (other.start.as_str(), p.first()),
            (other.end.as_str(), p.last()),
        ];
        ends.iter().all(|(id, point)| {
            *id != face.node_id
                || point.is_none_or(|q| !endpoint_through_face(*q, &face.rect, face.side))
        })
    })
}

fn strict_crossings(route: &[Pt], other: &[Pt]) -> usize {
    let os = segments_of(other, EPS);
    segments_of(route, EPS)
        .iter()
        .map(|s| {
            os.iter()
                .filter(|o| segments_strictly_cross(s.a, s.b, o.a, o.b, EPS))
                .count()
        })
        .sum()
}

fn overlaps_any(route: &[Pt], other: &[Pt]) -> bool {
    let os = segments_of(other, EPS);
    segments_of(route, EPS).iter().any(|s| {
        os.iter()
            .any(|o| same_axis_segments_overlap(s.a, s.b, o.a, o.b, EPS))
    })
}

/// `clearOfOtherEdges`.
pub(crate) fn clear_of_other_edges(
    edge: usize,
    current: &[Pt],
    moved: &[Pt],
    edges: &[Edge],
) -> bool {
    clear_of_other_edges_except(&[edge], current, moved, edges)
}

/// [`clear_of_other_edges`] against the edges outside `except`.
pub(crate) fn clear_of_other_edges_except(
    except: &[usize],
    current: &[Pt],
    moved: &[Pt],
    edges: &[Edge],
) -> bool {
    let tol = ROUTE_TOUCH_TOLERANCE;
    edges.iter().enumerate().all(|(k, other)| {
        if except.contains(&k) {
            return true;
        }
        let p = dedupe(other.pts(), EPS);
        if other.is_layout_only || p.len() < 2 {
            return true;
        }
        !overlaps_any(moved, &p)
            && strict_crossings(moved, &p) <= strict_crossings(current, &p)
            && (!routes_touch_at_bend(moved, &p, tol) || routes_touch_at_bend(current, &p, tol))
    })
}

/// The obstacles `clearOfNodes` checks (`{ realNodeRects, labelNodeRects }`).
pub(crate) struct Obstacles {
    pub real: Vec<RectEntry>,
    pub labels: Vec<RectEntry>,
}

/// `clearOfNodes`.
pub(crate) fn clear_of_nodes(edge: &Edge, moved: &[Pt], obstacles: &Obstacles) -> bool {
    let own_label = edge.label_node_id.as_deref().filter(|l| !l.is_empty());
    let ends: Vec<&str> = [edge.start.as_str(), edge.end.as_str()]
        .into_iter()
        .filter(|id| !id.is_empty())
        .collect();
    let segs = segments_of(moved, EPS);
    let n = segs.len();
    segs.iter().all(|s| {
        let touches_end = s.index == 0 || s.index + 1 == n;
        let excluded: &[&str] = if touches_end { &ends } else { &[] };
        let label_ex: Vec<&str> = own_label.into_iter().collect();
        !segment_hits_any_rect(s.a, s.b, &obstacles.real, excluded, OBSTACLE_BUFFER)
            && !segment_hits_any_rect(s.a, s.b, &obstacles.labels, &label_ex, OBSTACLE_BUFFER)
    })
}
