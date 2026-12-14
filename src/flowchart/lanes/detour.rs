//! `direction/detourSimplification.ts`: links with many bends rerouted
//! between free node faces when that removes bends without new conflicts.

use super::geometry::{
    count_bends, orthogonal_segments, orthogonal_segments_cross, overlap_length, same_x, same_y,
    Seg,
};
use super::siblings::{real_node_bounds, segment_hits_any_rect, Info};
use super::{pt, Layout, Pt};
use std::collections::HashMap;

const EPS: f64 = 1e-3;
const MIN_SHARED: f64 = 8.0;
const ANCHOR: f64 = 20.0;
const BEND_THRESHOLD: usize = 4;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Side {
    Top,
    Bottom,
    Left,
    Right,
}

const SIDES: [Side; 4] = [Side::Top, Side::Bottom, Side::Left, Side::Right];

fn horizontal(s: Side) -> bool {
    matches!(s, Side::Left | Side::Right)
}

/// `portForRectSide`.
pub(super) fn port(info: &Info, side: Side) -> Pt {
    match side {
        Side::Top => pt(info.cx, info.rect.top),
        Side::Bottom => pt(info.cx, info.rect.bottom),
        Side::Left => pt(info.rect.left, info.cy),
        Side::Right => pt(info.rect.right, info.cy),
    }
}

/// `buildOrthogonalPortPath`.
pub(super) fn port_path(
    src: Pt,
    ss: Side,
    dst: Pt,
    ds: Side,
    anchor: f64,
    e: f64,
) -> Option<Vec<Pt>> {
    let (sh, dh) = (horizontal(ss), horizontal(ds));
    if sh && dh {
        let opposing = (ss == Side::Right && ds == Side::Left && src.x < dst.x)
            || (ss == Side::Left && ds == Side::Right && src.x > dst.x);
        if opposing {
            if same_y(src, dst, e) {
                return Some(vec![src, dst]);
            }
            let mid = (src.x + dst.x) / 2.0;
            return Some(vec![src, pt(mid, src.y), pt(mid, dst.y), dst]);
        }
        if ss == ds {
            if same_y(src, dst, e) {
                return None;
            }
            let x = if ss == Side::Left {
                src.x.min(dst.x) - anchor
            } else {
                src.x.max(dst.x) + anchor
            };
            return Some(vec![src, pt(x, src.y), pt(x, dst.y), dst]);
        }
        return None;
    }
    if !sh && !dh {
        if ss == ds {
            if same_x(src, dst, e) {
                return None;
            }
            let y = if ss == Side::Top {
                src.y.min(dst.y) - anchor
            } else {
                src.y.max(dst.y) + anchor
            };
            return Some(vec![src, pt(src.x, y), pt(dst.x, y), dst]);
        }
        let same_dir = (ss == Side::Bottom && ds == Side::Top && src.y < dst.y)
            || (ss == Side::Top && ds == Side::Bottom && src.y > dst.y);
        if !same_dir {
            return None;
        }
        if same_x(src, dst, e) {
            return Some(vec![src, dst]);
        }
        let mid = (src.y + dst.y) / 2.0;
        return Some(vec![src, pt(src.x, mid), pt(dst.x, mid), dst]);
    }
    if sh && !dh {
        let a = (ss == Side::Right && dst.x > src.x) || (ss == Side::Left && dst.x < src.x);
        let b = (ds == Side::Top && src.y < dst.y) || (ds == Side::Bottom && src.y > dst.y);
        return (a && b).then(|| vec![src, pt(dst.x, src.y), dst]);
    }
    let a = (ss == Side::Bottom && dst.y > src.y) || (ss == Side::Top && dst.y < src.y);
    let b = (ds == Side::Left && src.x < dst.x) || (ds == Side::Right && src.x > dst.x);
    (a && b).then(|| vec![src, pt(src.x, dst.y), dst])
}

/// `buildSameSideTrackPath`.
pub(super) fn track_path(src: Pt, side: Side, dst: Pt, track: f64) -> Vec<Pt> {
    if horizontal(side) {
        vec![src, pt(track, src.y), pt(track, dst.y), dst]
    } else {
        vec![src, pt(src.x, track), pt(dst.x, track), dst]
    }
}

/// `sameAxisSegmentOverlapLength`.
pub(super) fn shared_length(a: &Seg, b: &Seg, e: f64) -> f64 {
    if a.horizontal && b.horizontal && same_y(a.a, b.a, e) {
        return overlap_length(a.a.x, a.b.x, b.a.x, b.b.x);
    }
    if a.vertical && b.vertical && same_x(a.a, b.a, e) {
        return overlap_length(a.a.y, a.b.y, b.a.y, b.b.y);
    }
    0.0
}

fn nearest_side(p: Pt, info: &Info) -> Side {
    let mut best = Side::Top;
    let mut d = (p.y - info.rect.top).abs();
    for (side, v) in [
        (Side::Bottom, (p.y - info.rect.bottom).abs()),
        (Side::Left, (p.x - info.rect.left).abs()),
        (Side::Right, (p.x - info.rect.right).abs()),
    ] {
        if v < d {
            best = side;
            d = v;
        }
    }
    best
}

/// `simplifyDetouredEdges`.
pub(super) fn simplify_detoured_edges(layout: &mut Layout) {
    let (info, rects) = real_node_bounds(layout);
    let fold = |f: fn(&Info) -> f64, min: bool| {
        rects.iter().map(f).fold(
            if min {
                f64::INFINITY
            } else {
                f64::NEG_INFINITY
            },
            |a, b| {
                if min {
                    super::sugiyama::js_min(a, b)
                } else {
                    super::sugiyama::js_max(a, b)
                }
            },
        )
    };
    let tracks = |s: Side| match s {
        Side::Top => fold(|r| r.rect.top, true) - ANCHOR,
        Side::Bottom => fold(|r| r.rect.bottom, false) + ANCHOR,
        Side::Left => fold(|r| r.rect.left, true) - ANCHOR,
        Side::Right => fold(|r| r.rect.right, false) + ANCHOR,
    };
    let candidates = |src: Pt, ss: Side, dst: Pt, ds: Side| {
        let mut paths = Vec::new();
        if let Some(p) = port_path(src, ss, dst, ds, ANCHOR, EPS) {
            paths.push(p);
        }
        if ss == ds {
            paths.push(track_path(src, ss, dst, tracks(ss)));
        }
        paths
    };
    let hits_node = |pts: &[Pt], exclude: &[&str]| {
        pts.windows(2)
            .any(|w| segment_hits_any_rect(w[0], w[1], &rects, exclude, 1.0))
    };
    let conflicts = |layout: &Layout, path: &[Pt], k: usize, incident: bool| -> usize {
        let mut n = 0;
        let segs = orthogonal_segments(path, EPS);
        let cur = &layout.edges[k];
        for (j, other) in layout.edges.iter().enumerate() {
            if j == k || other.is_layout_only {
                continue;
            }
            if !incident
                && !cur.start.is_empty()
                && !cur.end.is_empty()
                && (other.start == cur.start
                    || other.start == cur.end
                    || other.end == cur.start
                    || other.end == cur.end)
            {
                continue;
            }
            let Some(op) = other.points.as_ref().filter(|p| p.len() >= 2) else {
                continue;
            };
            let other_segs = orthogonal_segments(op, EPS);
            for s in &segs {
                for o in &other_segs {
                    if orthogonal_segments_cross(s.a, s.b, o.a, o.b, EPS, EPS) {
                        n += 1;
                        continue;
                    }
                    if shared_length(s, o, EPS) >= MIN_SHARED {
                        n += 1;
                    }
                }
            }
        }
        n
    };
    // Faces already used by a link end, per node: (side, edge id).
    let mut claims: HashMap<String, Vec<(Side, String)>> = HashMap::new();
    for e in &layout.edges {
        if e.is_layout_only {
            continue;
        }
        let Some(pts) = e.points.as_ref().filter(|p| !p.is_empty()) else {
            continue;
        };
        if let Some(i) = info.get(&e.start) {
            claims
                .entry(e.start.clone())
                .or_default()
                .push((nearest_side(pts[0], i), e.id.clone()));
        }
        if let Some(i) = info.get(&e.end) {
            claims
                .entry(e.end.clone())
                .or_default()
                .push((nearest_side(pts[pts.len() - 1], i), e.id.clone()));
        }
    }
    let claimed =
        |claims: &HashMap<String, Vec<(Side, String)>>, node: &str, side: Side, edge: &str| {
            claims
                .get(node)
                .is_some_and(|c| c.iter().any(|(s, id)| id != edge && *s == side))
        };
    for k in 0..layout.edges.len() {
        let edge = &layout.edges[k];
        if edge.is_layout_only {
            continue;
        }
        let Some(pts) = edge.points.clone().filter(|p| p.len() >= 2) else {
            continue;
        };
        let bends = count_bends(&pts, EPS);
        if bends < BEND_THRESHOLD || edge.start.is_empty() || edge.end.is_empty() {
            continue;
        }
        let (src_id, dst_id, edge_id) = (edge.start.clone(), edge.end.clone(), edge.id.clone());
        let (Some(src), Some(dst)) = (info.get(&src_id), info.get(&dst_id)) else {
            continue;
        };
        let current_crossing = conflicts(layout, &pts, k, true);
        let current_other = conflicts(layout, &pts, k, false);
        let mut best: Option<Vec<Pt>> = None;
        let mut best_crossing = current_crossing;
        let mut best_bends = bends;
        for ss in SIDES {
            if claimed(&claims, &src_id, ss, &edge_id) {
                continue;
            }
            let sp = port(src, ss);
            for ds in SIDES {
                if claimed(&claims, &dst_id, ds, &edge_id) {
                    continue;
                }
                let dp = port(dst, ds);
                for path in candidates(sp, ss, dp, ds) {
                    if hits_node(&path, &[src_id.as_str(), dst_id.as_str()]) {
                        continue;
                    }
                    let path_bends = count_bends(&path, EPS);
                    if current_crossing > 0 {
                        let c = conflicts(layout, &path, k, true);
                        if c > best_crossing || (c == best_crossing && path_bends >= best_bends) {
                            continue;
                        }
                        best_crossing = c;
                        best_bends = path_bends;
                        best = Some(path);
                        continue;
                    }
                    if conflicts(layout, &path, k, false) > current_other {
                        continue;
                    }
                    if path_bends < best_bends {
                        best_bends = path_bends;
                        best = Some(path);
                    }
                }
            }
        }
        if let Some(path) = best {
            for id in [&src_id, &dst_id] {
                if let Some(c) = claims.get_mut(id) {
                    c.retain(|(_, e)| *e != edge_id);
                }
            }
            let (first, last) = (path[0], path[path.len() - 1]);
            claims
                .entry(src_id.clone())
                .or_default()
                .push((nearest_side(first, src), edge_id.clone()));
            claims
                .entry(dst_id.clone())
                .or_default()
                .push((nearest_side(last, dst), edge_id.clone()));
            layout.edges[k].points = Some(path);
        }
    }
}
