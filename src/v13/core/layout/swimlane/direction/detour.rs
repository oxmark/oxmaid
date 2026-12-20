//! `direction/detourSimplification.ts`: routes with many bends traded for a simpler
//! port-to-port path where one is clear.

use crate::grid::hash::HashMap;

use super::super::{max_of, min_of, Edge, Node, Pt, RSide, RSIDES};
use super::geometry::{
    collect_real_node_bounds, count_bends, orthogonal_port_path, port_for_rect_side,
    same_axis_overlap, same_side_track_path, segment_hits_any_rect, segments_cross, segments_of,
    NodeInfo,
};

const EPS: f64 = 1e-3;
const MIN_SHARED: f64 = 8.0;
const ANCHOR: f64 = 20.0;
const BEND_THRESHOLD: usize = 4;

/// The side of `info`'s box nearest `p` (`nearestSideOfRect`).
pub(crate) fn nearest_side_of_rect(p: Pt, info: &NodeInfo) -> RSide {
    let d = [
        (p.y - info.rect.top).abs(),
        (p.y - info.rect.bottom).abs(),
        (p.x - info.rect.left).abs(),
        (p.x - info.rect.right).abs(),
    ];
    let mut best = RSide::Top;
    let mut best_d = d[0];
    if d[1] < best_d {
        best = RSide::Bottom;
        best_d = d[1];
    }
    if d[2] < best_d {
        best = RSide::Left;
        best_d = d[2];
    }
    if d[3] < best_d {
        best = RSide::Right;
    }
    best
}

fn conflict_count(edges: &[Edge], path: &[Pt], current: usize, incident: bool) -> usize {
    let mut conflicts = 0;
    let segs = segments_of(path, EPS);
    let cur = &edges[current];
    for (k, other) in edges.iter().enumerate() {
        if k == current || other.is_layout_only {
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
        let op = other.pts();
        if op.len() < 2 {
            continue;
        }
        let other_segs = segments_of(op, EPS);
        for ps in &segs {
            for os in &other_segs {
                if segments_cross(ps.a, ps.b, os.a, os.b, EPS, EPS) {
                    conflicts += 1;
                    continue;
                }
                if same_axis_overlap(ps, os, EPS) >= MIN_SHARED {
                    conflicts += 1;
                }
            }
        }
    }
    conflicts
}

/// `simplifyDetouredEdges`.
pub(crate) fn simplify_detoured_edges(edges: &mut [Edge], nodes: &[Node]) {
    let (infos, rects) = collect_real_node_bounds(nodes);
    let track = |side: RSide| match side {
        RSide::Top => min_of(rects.iter().map(|r| r.rect.top)) - ANCHOR,
        RSide::Bottom => max_of(rects.iter().map(|r| r.rect.bottom)) + ANCHOR,
        RSide::Left => min_of(rects.iter().map(|r| r.rect.left)) - ANCHOR,
        RSide::Right => max_of(rects.iter().map(|r| r.rect.right)) + ANCHOR,
    };
    let candidates = |src: Pt, ss: RSide, dst: Pt, ds: RSide| -> Vec<Vec<Pt>> {
        let mut paths = Vec::new();
        if let Some(p) = orthogonal_port_path(src, ss, dst, ds, ANCHOR, EPS) {
            paths.push(p);
        }
        if ss == ds {
            paths.push(same_side_track_path(src, ss, dst, track(ss)));
        }
        paths
    };
    let hits_node = |pts: &[Pt], exclude: &[&str]| {
        (0..pts.len().saturating_sub(1))
            .any(|i| segment_hits_any_rect(pts[i], pts[i + 1], &rects, exclude, 1.0))
    };
    let mut claims: HashMap<String, Vec<(RSide, String)>> = HashMap::default();
    for e in edges.iter() {
        if e.is_layout_only {
            continue;
        }
        let pts = e.pts();
        if pts.is_empty() {
            continue;
        }
        if !e.start.is_empty() {
            if let Some(info) = infos.get(&e.start) {
                claims
                    .entry(e.start.clone())
                    .or_default()
                    .push((nearest_side_of_rect(pts[0], info), e.id.clone()));
            }
        }
        if !e.end.is_empty() {
            if let Some(info) = infos.get(&e.end) {
                claims
                    .entry(e.end.clone())
                    .or_default()
                    .push((nearest_side_of_rect(pts[pts.len() - 1], info), e.id.clone()));
            }
        }
    }
    for k in 0..edges.len() {
        let edge = &edges[k];
        if edge.is_layout_only || edge.pts().len() < 2 {
            continue;
        }
        let current_bends = count_bends(edge.pts(), EPS);
        if current_bends < BEND_THRESHOLD {
            continue;
        }
        if edge.start.is_empty() || edge.end.is_empty() {
            continue;
        }
        let (Some(src_info), Some(dst_info)) = (infos.get(&edge.start), infos.get(&edge.end))
        else {
            continue;
        };
        let (src_id, dst_id, edge_id) = (edge.start.clone(), edge.end.clone(), edge.id.clone());
        let pts = edge.pts().to_vec();
        let current_cross = conflict_count(edges, &pts, k, true);
        let current_non_incident = conflict_count(edges, &pts, k, false);
        let claimed = |claims: &HashMap<String, Vec<(RSide, String)>>, id: &str, side: RSide| {
            claims
                .get(id)
                .is_some_and(|c| c.iter().any(|(s, e)| *e != edge_id && *s == side))
        };
        let mut best: Option<Vec<Pt>> = None;
        let mut best_cross = current_cross;
        let mut best_bends = current_bends;
        for &ss in &RSIDES {
            if claimed(&claims, &src_id, ss) {
                continue;
            }
            let sp = port_for_rect_side(src_info, ss);
            for &ds in &RSIDES {
                if claimed(&claims, &dst_id, ds) {
                    continue;
                }
                let dp = port_for_rect_side(dst_info, ds);
                for path in candidates(sp, ss, dp, ds) {
                    if hits_node(&path, &[&src_id, &dst_id]) {
                        continue;
                    }
                    let bends = count_bends(&path, EPS);
                    if current_cross > 0 {
                        let c = conflict_count(edges, &path, k, true);
                        if c > best_cross || (c == best_cross && bends >= best_bends) {
                            continue;
                        }
                        best_cross = c;
                        best_bends = bends;
                        best = Some(path);
                        continue;
                    }
                    if conflict_count(edges, &path, k, false) > current_non_incident {
                        continue;
                    }
                    if bends < best_bends {
                        best_bends = bends;
                        best = Some(path);
                    }
                }
            }
        }
        if let Some(path) = best {
            let (first, last) = (path[0], path[path.len() - 1]);
            let (s_side, d_side) = (
                nearest_side_of_rect(first, src_info),
                nearest_side_of_rect(last, dst_info),
            );
            edges[k].points = Some(path);
            if let Some(c) = claims.get_mut(&src_id) {
                c.retain(|(_, e)| *e != edge_id);
            }
            if let Some(c) = claims.get_mut(&dst_id) {
                c.retain(|(_, e)| *e != edge_id);
            }
            claims
                .entry(src_id)
                .or_default()
                .push((s_side, edge_id.clone()));
            claims.entry(dst_id).or_default().push((d_side, edge_id));
        }
    }
}
