//! `shortcutRedundantOrthogonalJogs` (`direction/materializedGeometry.ts`):
//! a link that steps sideways and back (a jog whose outer stretches run in
//! opposite directions) takes the corner shortcut instead, when that is
//! safe.

use super::crossings::{js_hypot, strictly_cross, to_fixed3};
use super::detour::shared_length;
use super::endpoints::node_rect;
use super::geometry::{
    count_bends, dedupe, is_horizontal, is_vertical, orthogonal_segments, overlap_length,
    same_point, same_x, same_y, simplify, Seg,
};
use super::siblings::{segment_hits_any_rect, Info};
use super::{map_order, pt, sign, Bounds, Layout, Pt};
use std::collections::HashSet;

const EPS: f64 = 1e-3;
const MIN_SHARED: f64 = 8.0;
const BUFFER: f64 = 2.0;
const MAX_ITERATIONS: usize = 8;

fn path_length(points: &[Pt]) -> f64 {
    orthogonal_segments(points, EPS)
        .iter()
        .fold(0.0, |sum, s| sum + js_hypot(s.a.x - s.b.x, s.a.y - s.b.y))
}

fn runs_along_border(s: &Seg, r: &Bounds) -> bool {
    if s.horizontal {
        let y = s.a.y;
        let on = (y - r.top).abs() < 1.0 || (y - r.bottom).abs() < 1.0;
        return on && overlap_length(s.a.x, s.b.x, r.left, r.right) >= MIN_SHARED;
    }
    if s.vertical {
        let x = s.a.x;
        let on = (x - r.left).abs() < 1.0 || (x - r.right).abs() < 1.0;
        return on && overlap_length(s.a.y, s.b.y, r.top, r.bottom) >= MIN_SHARED;
    }
    false
}

/// The strict crossings between the links' segments.
fn crossing_count(segments: &[Vec<Seg>], replaced: Option<(usize, &[Seg])>) -> usize {
    let of = |i: usize| match replaced {
        Some((k, s)) if k == i => s,
        _ => &segments[i][..],
    };
    let mut count = 0;
    for i in 0..segments.len() {
        let first = of(i);
        for j in i + 1..segments.len() {
            let second = of(j);
            for a in first {
                for b in second {
                    if strictly_cross(a.a, a.b, b.a, b.b, EPS) {
                        count += 1;
                    }
                }
            }
        }
    }
    count
}

fn candidates_at(points: &[Pt], index: usize) -> Vec<Vec<Pt>> {
    if index + 3 >= points.len() {
        return Vec::new();
    }
    let [p0, p1, p2, p3] = [
        points[index],
        points[index + 1],
        points[index + 2],
        points[index + 3],
    ];
    let hvh = is_horizontal(p0, p1, EPS) && is_vertical(p1, p2, EPS) && is_horizontal(p2, p3, EPS);
    let vhv = is_vertical(p0, p1, EPS) && is_horizontal(p1, p2, EPS) && is_vertical(p2, p3, EPS);
    if !hvh && !vhv {
        return Vec::new();
    }
    let oppose = if hvh {
        sign(p1.x - p0.x) != sign(p3.x - p2.x)
    } else {
        sign(p1.y - p0.y) != sign(p3.y - p2.y)
    };
    if !oppose {
        return Vec::new();
    }
    let spliced = |corner: Option<Pt>| {
        let mut c = points[..=index].to_vec();
        c.extend(corner);
        c.extend_from_slice(&points[index + 3..]);
        c
    };
    let raw = if same_x(p0, p3, EPS) || same_y(p0, p3, EPS) {
        vec![spliced(None)]
    } else {
        vec![spliced(Some(pt(p0.x, p3.y))), spliced(Some(pt(p3.x, p0.y)))]
    };
    let mut seen = HashSet::new();
    raw.into_iter()
        .map(|c| simplify(&dedupe(&c, EPS)))
        .filter(|c| {
            if orthogonal_segments(c, EPS).len() + 1 != c.len() {
                return false;
            }
            if !c.iter().any(|&p| same_point(p, p3, EPS)) {
                return false;
            }
            let key: Vec<String> = c
                .iter()
                .map(|p| format!("{},{}", to_fixed3(p.x), to_fixed3(p.y)))
                .collect();
            seen.insert(key.join("|"))
        })
        .collect()
}

pub(super) fn shortcut_redundant_orthogonal_jogs(layout: &mut Layout) {
    let mut real: Vec<Info> = Vec::new();
    let mut labels: Vec<Info> = Vec::new();
    for i in map_order(layout) {
        let n = &layout.nodes[i];
        if n.is_group {
            continue;
        }
        let Some(rect) = node_rect(n) else { continue };
        let info = Info {
            id: n.id.clone(),
            cx: n.x.unwrap_or(0.0),
            cy: n.y.unwrap_or(0.0),
            rect,
        };
        if n.is_edge_label {
            labels.push(info);
        } else {
            real.push(info);
        }
    }
    let index = layout.index();
    let visible: Vec<usize> = (0..layout.edges.len())
        .filter(|&k| !layout.edges[k].is_layout_only)
        .collect();
    let endpoint_rects: Vec<Vec<Bounds>> = visible
        .iter()
        .map(|&k| {
            let e = &layout.edges[k];
            [&e.start, &e.end]
                .into_iter()
                .filter(|id| !id.is_empty())
                .filter_map(|id| {
                    index
                        .get(id.as_str())
                        .and_then(|&i| node_rect(&layout.nodes[i]))
                })
                .collect()
        })
        .collect();

    for _ in 0..MAX_ITERATIONS {
        let points: Vec<Vec<Pt>> = visible
            .iter()
            .map(|&k| dedupe(layout.edges[k].points.as_deref().unwrap_or(&[]), EPS))
            .collect();
        let segments: Vec<Vec<Seg>> = points.iter().map(|p| orthogonal_segments(p, EPS)).collect();
        let current_crossings = crossing_count(&segments, None);
        let mut best: Option<(usize, Vec<Pt>)> = None;
        let mut best_crossings = current_crossings;
        let mut best_bends = usize::MAX;
        let mut best_length = f64::INFINITY;

        for (v, current) in points.iter().enumerate() {
            let edge = &layout.edges[visible[v]];
            let ids: Vec<&str> = [edge.start.as_str(), edge.end.as_str()]
                .into_iter()
                .filter(|id| !id.is_empty())
                .collect();
            let current_bends = count_bends(current, EPS);
            let current_length = path_length(current);
            for at in 0..current.len().saturating_sub(3) {
                for candidate in candidates_at(current, at) {
                    let bends = count_bends(&candidate, EPS);
                    let length = path_length(&candidate);
                    let improves = bends < current_bends
                        || (bends == current_bends && length < current_length - EPS);
                    if !improves {
                        continue;
                    }
                    // `candidateIsSafe`.
                    let segs = orthogonal_segments(&candidate, EPS);
                    let unsafe_segment = segs.iter().any(|s| {
                        segment_hits_any_rect(s.a, s.b, &real, &ids, -BUFFER)
                            || segment_hits_any_rect(s.a, s.b, &labels, &[], -BUFFER)
                            || endpoint_rects[v].iter().any(|r| runs_along_border(s, r))
                    });
                    if unsafe_segment {
                        continue;
                    }
                    let shares_track = segments.iter().enumerate().any(|(o, other)| {
                        o != v
                            && segs.iter().any(|c| {
                                other.iter().any(|s| shared_length(c, s, 0.5) >= MIN_SHARED)
                            })
                    });
                    if shares_track {
                        continue;
                    }
                    let crossings = crossing_count(&segments, Some((v, &segs)));
                    if crossings > current_crossings {
                        continue;
                    }
                    if crossings > best_crossings
                        || (crossings == best_crossings
                            && (bends > best_bends
                                || (bends == best_bends && length >= best_length)))
                    {
                        continue;
                    }
                    best = Some((visible[v], candidate));
                    best_crossings = crossings;
                    best_bends = bends;
                    best_length = length;
                }
            }
        }
        let Some((k, path)) = best else { return };
        layout.edges[k].points = Some(path);
    }
}
