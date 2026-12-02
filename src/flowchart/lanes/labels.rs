//! `direction/labelAnchoring.ts`: edge-label nodes moved onto their link.

use super::endpoints::{dedupe_points, node_rect};
use super::geometry::{inflate, rect_from_center, rects_overlap, segment_bounds_overlap_rect};
use super::{js_sort, sign, Bounds, LaneModel, Layout, Pt};
use std::cmp::Ordering;

const EPS: f64 = 1e-3;
const MARKER_CLEARANCE_LENGTH: f64 = 10.0;
const MARKER_CLEARANCE_HALF_WIDTH: f64 = 7.0;
const LABEL_PLACEMENT_BUFFER: f64 = 3.0;
const LABEL_LANE_MARGIN: f64 = 1.0;
const LABEL_ENDPOINT_CLEARANCE: f64 = 12.0;
const ALONG_SEGMENT_TS: [f64; 9] = [0.5, 0.25, 0.75, 0.05, 0.95, 0.15, 0.85, 0.1, 0.9];

fn marker_clearance_rect(pts: &[Pt], at_start: bool) -> Option<Bounds> {
    if pts.len() < 2 {
        return None;
    }
    let (tip, inner) = if at_start {
        (pts[0], pts[1])
    } else {
        (pts[pts.len() - 1], pts[pts.len() - 2])
    };
    let (dx, dy) = (inner.x - tip.x, inner.y - tip.y);
    if dx.abs() + dy.abs() < EPS {
        return None;
    }
    if dy.abs() <= EPS {
        let x2 = tip.x + sign(dx) * MARKER_CLEARANCE_LENGTH;
        return Some(Bounds {
            left: tip.x.min(x2),
            right: tip.x.max(x2),
            top: tip.y - MARKER_CLEARANCE_HALF_WIDTH,
            bottom: tip.y + MARKER_CLEARANCE_HALF_WIDTH,
        });
    }
    if dx.abs() <= EPS {
        let y2 = tip.y + sign(dy) * MARKER_CLEARANCE_LENGTH;
        return Some(Bounds {
            left: tip.x - MARKER_CLEARANCE_HALF_WIDTH,
            right: tip.x + MARKER_CLEARANCE_HALF_WIDTH,
            top: tip.y.min(y2),
            bottom: tip.y.max(y2),
        });
    }
    Some(Bounds {
        left: tip.x.min(inner.x),
        right: tip.x.max(inner.x),
        top: tip.y.min(inner.y),
        bottom: tip.y.max(inner.y),
    })
}

fn overlaps_own_marker(rect: &Bounds, pts: &[Pt]) -> bool {
    let visible = dedupe_points(pts, EPS);
    [
        marker_clearance_rect(&visible, true),
        marker_clearance_rect(&visible, false),
    ]
    .iter()
    .flatten()
    .any(|m| rects_overlap(rect, m))
}

fn contains(outer: &Bounds, inner: &Bounds) -> bool {
    outer.left <= inner.left
        && outer.right >= inner.right
        && outer.top <= inner.top
        && outer.bottom >= inner.bottom
}

#[derive(Clone, Copy)]
struct Seg {
    idx: usize,
    length: f64,
    horizontal: bool,
    mid: (f64, f64),
}

fn inside_inclusive(p: (f64, f64), r: &Bounds) -> bool {
    p.0 >= r.left - EPS && p.0 <= r.right + EPS && p.1 >= r.top - EPS && p.1 <= r.bottom + EPS
}

/// `anchorLabelsToPolyline`.
pub(super) fn anchor_labels(layout: &mut Layout) {
    let segments_all: Vec<(String, Pt, Pt)> = layout
        .edges
        .iter()
        .filter(|e| !e.is_layout_only)
        .filter_map(|e| e.points.as_ref().filter(|p| p.len() >= 2).map(|p| (e, p)))
        .flat_map(|(e, p)| p.windows(2).map(move |w| (e.id.clone(), w[0], w[1])))
        .collect();
    // `nodeByIdMap` iteration: first position of each id, last value.
    let idx = layout.index();
    let mut order: Vec<usize> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for n in &layout.nodes {
        if seen.insert(n.id.clone()) {
            order.push(idx[&n.id]);
        }
    }
    let model = LaneModel::new(&layout.nodes);
    let mut foreign: Vec<(String, Bounds)> = Vec::new();
    let mut lanes: Vec<(String, Bounds)> = Vec::new();
    for &i in &order {
        let n = &layout.nodes[i];
        if model.is_lane(&n.id) {
            if let Some(r) = node_rect(n) {
                lanes.push((n.id.clone(), r));
            }
            continue;
        }
        if n.is_group || n.is_edge_label {
            continue;
        }
        if let Some(r) = node_rect(n) {
            foreign.push((n.id.clone(), r));
        }
    }
    let overlaps_node = |label: &str, rect: &Bounds| {
        let b = inflate(rect, LABEL_PLACEMENT_BUFFER);
        foreign
            .iter()
            .any(|(id, r)| id != label && rects_overlap(&b, r))
    };
    let overlaps_edge = |edge: &str, rect: &Bounds| {
        let b = inflate(rect, LABEL_PLACEMENT_BUFFER);
        segments_all
            .iter()
            .any(|(id, p1, p2)| id != edge && segment_bounds_overlap_rect(*p1, *p2, &b, 0.0))
    };
    let mut placed: Vec<(String, Bounds)> = Vec::new();
    for k in 0..layout.edges.len() {
        let edge = &layout.edges[k];
        if edge.is_layout_only {
            continue;
        }
        let Some(label_id) = edge.label_node_id.clone() else {
            continue;
        };
        let Some(&li) = idx.get(&label_id) else {
            continue;
        };
        let Some(pts) = edge.points.clone().filter(|p| p.len() >= 2) else {
            continue;
        };
        let edge_id = edge.id.clone();
        let (lw, lh) = (
            layout.nodes[li].width.unwrap_or(0.0),
            layout.nodes[li].height.unwrap_or(0.0),
        );
        if lw <= 0.0 || lh <= 0.0 {
            continue;
        }
        let mut segments: Vec<Seg> = Vec::new();
        for i in 0..pts.len() - 1 {
            let (a, b) = (pts[i], pts[i + 1]);
            let (dx, dy) = ((a.x - b.x).abs(), (a.y - b.y).abs());
            if (dx < EPS && dy < EPS) || (dx >= EPS && dy >= EPS) {
                continue;
            }
            segments.push(Seg {
                idx: i,
                length: dx + dy,
                horizontal: dx >= EPS,
                mid: ((a.x + b.x) / 2.0, (a.y + b.y) / 2.0),
            });
        }
        if segments.is_empty() {
            continue;
        }
        let count = segments.len();
        let middle: Vec<Seg> = if count >= 3 {
            segments
                .iter()
                .copied()
                .filter(|s| s.idx > 0 && s.idx < count - 1)
                .collect()
        } else {
            segments.clone()
        };
        let pool_base = if middle.is_empty() {
            segments.clone()
        } else {
            middle
        };
        let long_horizontal = lw >= lh;
        let rank = |pool: &[Seg]| -> Vec<Seg> {
            let mut v = pool.to_vec();
            js_sort(&mut v, |a, b| {
                let (al, bl) = (
                    a.horizontal == long_horizontal,
                    b.horizontal == long_horizontal,
                );
                if al != bl {
                    return if al {
                        Ordering::Less
                    } else {
                        Ordering::Greater
                    };
                }
                let fits = |s: &Seg| s.length >= (if s.horizontal { lw } else { lh }) + 2.0;
                let (af, bf) = (fits(a), fits(b));
                if af != bf {
                    return if af {
                        Ordering::Less
                    } else {
                        Ordering::Greater
                    };
                }
                super::num_ord(b.length - a.length)
            });
            v
        };
        let (first_idx, last_idx) = (segments[0].idx, segments[count - 1].idx);
        let clears_ends = |s: &Seg, anchor: (f64, f64)| -> bool {
            let half = if s.horizontal { lw / 2.0 } else { lh / 2.0 };
            let required = half + LABEL_ENDPOINT_CLEARANCE;
            let along = |p: Pt| {
                if s.horizontal {
                    (anchor.0 - p.x).abs()
                } else {
                    (anchor.1 - p.y).abs()
                }
            };
            if s.idx == first_idx && along(pts[s.idx]) + EPS < required {
                return false;
            }
            if s.idx == last_idx && along(pts[s.idx + 1]) + EPS < required {
                return false;
            }
            true
        };
        let placement = |anchor: (f64, f64)| -> Option<(String, (f64, f64), Bounds)> {
            let centered = rect_from_center(anchor.0, anchor.1, lw, lh);
            if let Some((id, _)) = lanes.iter().find(|(_, r)| contains(r, &centered)) {
                return Some((id.clone(), anchor, centered));
            }
            let (id, r) = lanes.iter().find(|(_, r)| inside_inclusive(anchor, r))?;
            let (min_x, max_x) = (
                r.left + lw / 2.0 + LABEL_LANE_MARGIN,
                r.right - lw / 2.0 - LABEL_LANE_MARGIN,
            );
            let (min_y, max_y) = (
                r.top + lh / 2.0 + LABEL_LANE_MARGIN,
                r.bottom - lh / 2.0 - LABEL_LANE_MARGIN,
            );
            if min_x > max_x || min_y > max_y {
                return None;
            }
            let clamped = (
                max_x.min(min_x.max(anchor.0)),
                max_y.min(min_y.max(anchor.1)),
            );
            let rect = rect_from_center(clamped.0, clamped.1, lw, lh);
            inside_inclusive(anchor, &rect).then(|| (id.clone(), clamped, rect))
        };
        let overlaps_placed = |placed: &[(String, Bounds)], rect: &Bounds| {
            placed
                .iter()
                .any(|(id, r)| *id != label_id && rects_overlap(rect, r))
        };
        let try_pool = |pool: &[Seg], placed: &[(String, Bounds)]| {
            for s in rank(pool) {
                for t in ALONG_SEGMENT_TS {
                    let (a, b) = (pts[s.idx], pts[s.idx + 1]);
                    let anchor = (a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t);
                    if !clears_ends(&s, anchor) {
                        continue;
                    }
                    let Some((lane, anchor, rect)) = placement(anchor) else {
                        continue;
                    };
                    if overlaps_own_marker(&rect, &pts) || overlaps_placed(placed, &rect) {
                        continue;
                    }
                    if !overlaps_node(&label_id, &rect) && !overlaps_edge(&edge_id, &rect) {
                        return Some((lane, anchor));
                    }
                }
            }
            None
        };
        let fallback =
            |pool: &[Seg], placed: &[(String, Bounds)], clearance: bool, allow_edges: bool| {
                for s in rank(pool) {
                    let anchor = s.mid;
                    if clearance && !clears_ends(&s, anchor) {
                        continue;
                    }
                    if let Some((lane, anchor, rect)) = placement(anchor) {
                        if !overlaps_own_marker(&rect, &pts)
                            && !overlaps_placed(placed, &rect)
                            && !overlaps_node(&label_id, &rect)
                            && (allow_edges || !overlaps_edge(&edge_id, &rect))
                        {
                            return Some((lane, anchor));
                        }
                    }
                }
                None
            };
        let chosen = try_pool(&pool_base, &placed)
            .or_else(|| {
                if pool_base.len() < segments.len() {
                    try_pool(&segments, &placed)
                } else {
                    None
                }
            })
            .or_else(|| fallback(&segments, &placed, true, false))
            .or_else(|| fallback(&segments, &placed, false, false))
            .or_else(|| fallback(&segments, &placed, false, true));
        if let Some((lane, (x, y))) = chosen {
            let node = &mut layout.nodes[li];
            node.x = Some(x);
            node.y = Some(y);
            node.parent_id = Some(lane);
            let rect = rect_from_center(x, y, lw, lh);
            if let Some(p) = placed.iter_mut().find(|(id, _)| *id == label_id) {
                p.1 = rect;
            } else {
                placed.push((label_id, rect));
            }
        }
    }
}
