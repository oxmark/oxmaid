//! `direction/materializedGeometry.ts`: the passes over rendered (clipped) routes
//! that separate shared tracks, drop redundant jogs and trade crossings away.

pub(crate) mod channels;
pub(crate) mod crossings;
pub(crate) mod rails;
pub(crate) mod tail_swap;
pub(crate) mod terminal_lanes;
pub(crate) mod title_bands;

use super::super::{Edge, Pt};
use super::crossing_index::{count_crossings_per_route, CrossingIndex, SegmentLineIndex};
use super::geometry::{count_bends, dedupe, same_x, same_y, segments_of, Seg, EPS};

pub(crate) const EPS_LOCAL: f64 = 1e-3;
pub(crate) const MIN_SHARED: f64 = 8.0;

/// `orthogonalSegmentsForPoints` with the default tolerance.
pub(crate) fn segs(points: &[Pt]) -> Vec<Seg> {
    segments_of(points, EPS)
}

/// `orthogonallyAligned`.
pub(crate) fn aligned(a: Pt, b: Pt) -> bool {
    same_x(a, b, EPS_LOCAL) || same_y(a, b, EPS_LOCAL)
}

/// `[edge.start, edge.end].filter(Boolean)`.
pub(crate) fn endpoint_ids(e: &Edge) -> Vec<&str> {
    [e.start.as_str(), e.end.as_str()]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect()
}

/// The visible (not layout-only) edges, by index.
pub(crate) fn visible(edges: &[Edge]) -> Vec<usize> {
    (0..edges.len())
        .filter(|&k| !edges[k].is_layout_only)
        .collect()
}

/// `indexRoutes`: the visible routes' points, segments, bends and crossings,
/// indexed by edge (entries of hidden edges stay empty).
pub(crate) struct Routes {
    pub points: Vec<Vec<Pt>>,
    pub segments: Vec<Vec<Seg>>,
    pub crossings: CrossingIndex,
    pub lines: SegmentLineIndex<usize>,
    pub bends: Vec<usize>,
    pub total_bends: usize,
    pub by_route: Vec<i64>,
    pub total: f64,
}

impl Routes {
    pub fn new(edges: &[Edge], visible: &[usize]) -> Routes {
        let n = edges.len();
        let mut points = vec![Vec::new(); n];
        let mut segments = vec![Vec::new(); n];
        let mut bends = vec![0; n];
        for &k in visible {
            points[k] = dedupe(edges[k].pts(), EPS);
            segments[k] = segs(&points[k]);
            bends[k] = count_bends(&points[k], EPS);
        }
        let crossings =
            CrossingIndex::new(visible.iter().flat_map(|&k| segments[k].iter()), EPS_LOCAL);
        let lines = SegmentLineIndex::new(
            visible
                .iter()
                .flat_map(|&k| segments[k].iter().map(move |s| (k, *s))),
        );
        let (per, total) = count_crossings_per_route(
            visible.iter().map(|&k| (k, segments[k].as_slice())),
            &crossings,
            EPS_LOCAL,
        );
        let mut by_route = vec![0; n];
        for (k, c) in per {
            by_route[k] = c;
        }
        Routes {
            total_bends: visible.iter().map(|&k| bends[k]).sum(),
            points,
            segments,
            crossings,
            lines,
            bends,
            by_route,
            total,
        }
    }
}

/// `segmentLiesWithin`.
pub(crate) fn segment_lies_within(inner: &Seg, outer: &Seg) -> bool {
    use super::super::{jmax, jmin};
    let within =
        |v: f64, a: f64, b: f64| v >= jmin(a, b) - EPS_LOCAL && v <= jmax(a, b) + EPS_LOCAL;
    if inner.horizontal && outer.horizontal && (inner.a.y - outer.a.y).abs() < EPS_LOCAL {
        return within(inner.a.x, outer.a.x, outer.b.x) && within(inner.b.x, outer.a.x, outer.b.x);
    }
    if inner.vertical && outer.vertical && (inner.a.x - outer.a.x).abs() < EPS_LOCAL {
        return within(inner.a.y, outer.a.y, outer.b.y) && within(inner.b.y, outer.a.y, outer.b.y);
    }
    false
}
