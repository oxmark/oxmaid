//! `direction/laneContainment.ts`: keeping a same-lane edge inside its lane.

use super::super::lanes::LaneModel;
use super::super::{jmax, jmin, pt, Edge, Node, Pt, Rect};
use super::geometry::rect_of_node;
use super::label_anchoring::NodeMap;

const BAND_TOLERANCE: f64 = 0.5;

/// `sharedLaneBand`.
pub(crate) fn shared_lane_band(
    edge: &Edge,
    lanes: &LaneModel,
    nodes: &[Node],
    map: &NodeMap,
) -> Option<Rect> {
    let start = (!edge.start.is_empty())
        .then(|| lanes.lane_id_of(&edge.start))
        .flatten();
    let end = (!edge.end.is_empty())
        .then(|| lanes.lane_id_of(&edge.end))
        .flatten();
    let start = start.filter(|s| !s.is_empty())?;
    if Some(start) != end {
        return None;
    }
    map.get(nodes, start).and_then(rect_of_node)
}

/// `staysInsideBand`.
pub(crate) fn stays_inside_band(points: &[Pt], band: &Rect) -> bool {
    points.iter().all(|p| {
        p.x >= band.left - BAND_TOLERANCE
            && p.x <= band.right + BAND_TOLERANCE
            && p.y >= band.top - BAND_TOLERANCE
            && p.y <= band.bottom + BAND_TOLERANCE
    })
}

fn is_flat(a: Pt, b: Pt) -> bool {
    (a.y - b.y).abs() < BAND_TOLERANCE
}

fn is_upright(a: Pt, b: Pt) -> bool {
    (a.x - b.x).abs() < BAND_TOLERANCE
}

fn strictly_between(v: f64, a: f64, b: f64) -> bool {
    v > jmin(a, b) + BAND_TOLERANCE && v < jmax(a, b) - BAND_TOLERANCE
}

fn crossing_of(flat: (Pt, Pt), upright: (Pt, Pt)) -> Option<Pt> {
    let x = upright.0.x;
    let y = flat.0.y;
    (strictly_between(x, flat.0.x, flat.1.x) && strictly_between(y, upright.0.y, upright.1.y))
        .then(|| pt(x, y))
}

/// `hopsStayInsideBand`.
pub(crate) fn hops_stay_inside_band(
    route: &[Pt],
    others: &[Vec<Pt>],
    band: &Rect,
    hop_radius: f64,
) -> bool {
    for i in 0..route.len().saturating_sub(1) {
        let flat = (route[i], route[i + 1]);
        let hop_top = flat.0.y - hop_radius;
        if is_flat(flat.0, flat.1) && hop_top < band.top - BAND_TOLERANCE {
            let crosses = others.iter().any(|o| {
                (1..o.len()).any(|j| {
                    is_upright(o[j - 1], o[j]) && crossing_of(flat, (o[j - 1], o[j])).is_some()
                })
            });
            if crosses {
                return false;
            }
        }
    }
    true
}

/// `crossingPointsBetween`.
pub(crate) fn crossing_points_between(a: &[Pt], b: &[Pt]) -> Vec<Pt> {
    let mut out = Vec::new();
    for i in 0..a.len().saturating_sub(1) {
        for j in 0..b.len().saturating_sub(1) {
            let first = (a[i], a[i + 1]);
            let second = (b[j], b[j + 1]);
            let hit = if is_flat(first.0, first.1) && is_upright(second.0, second.1) {
                crossing_of(first, second)
            } else if is_upright(first.0, first.1) && is_flat(second.0, second.1) {
                crossing_of(second, first)
            } else {
                None
            };
            out.extend(hit);
        }
    }
    out
}
