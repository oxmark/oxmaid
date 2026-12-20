//! `collapseRedundantRectangularDoglegs`, `liftObstacleHuggingSameSideRails`,
//! `liftRailsOffForeignEdgeLabels` and `shortcutRedundantOrthogonalJogs`
//! (`direction/materializedGeometry.ts`).

use std::collections::HashSet;

use super::super::super::config::ROUTE_TOUCH_TOLERANCE;
use super::super::super::{hypot, jmax, jmin, pt, to_fixed, Edge, Node, Pt, Rect};
use super::super::crossing_index::{
    count_segment_crossings, CrossingIndex, RectHitIndex, SegmentLineIndex,
};
use super::super::geometry::{
    collect_node_rect_entries, count_bends, dedupe, is_horizontal, is_vertical, overlap_length,
    rect_of_node, same_axis_overlap, same_point, same_x, same_y, segment_hits_any_rect,
    segment_overlaps_rect, segments_strictly_cross, simplify, Seg, EPS,
};
use super::super::label_anchoring::NodeMap;
use super::{endpoint_ids, segment_lies_within, segs, visible, Routes, EPS_LOCAL, MIN_SHARED};

const BUFFER: f64 = 2.0;

fn hv(a: Pt, b: Pt) -> (bool, bool) {
    (is_horizontal(a, b, EPS), is_vertical(a, b, EPS))
}

/// `collapseRedundantRectangularDoglegs`.
pub(crate) fn collapse_redundant_rectangular_doglegs(
    edges: &mut [Edge],
    nodes: &[Node],
    map: &NodeMap,
) {
    let (real, labels) = collect_node_rect_entries(&map.values(nodes));
    let candidate_is_safe = |edges: &[Edge], edge: usize, candidate: &[Pt]| -> bool {
        let e = &edges[edge];
        let cs = segs(candidate);
        if cs.len() + 1 != candidate.len() {
            return false;
        }
        let ids = endpoint_ids(e);
        for s in &cs {
            if segment_hits_any_rect(s.a, s.b, &real, &ids, -BUFFER)
                || segment_hits_any_rect(s.a, s.b, &labels, &[], -BUFFER)
            {
                return false;
            }
        }
        for (k, other) in edges.iter().enumerate() {
            if k == edge || other.is_layout_only {
                continue;
            }
            let op = other.pts();
            if op.len() < 2 {
                continue;
            }
            let os = segs(&dedupe(op, EPS));
            for c in &cs {
                for o in &os {
                    if same_axis_overlap(c, o, 0.5) >= MIN_SHARED
                        || segments_strictly_cross(c.a, c.b, o.a, o.b, EPS_LOCAL)
                    {
                        return false;
                    }
                }
            }
        }
        true
    };
    let without_dogleg = |p: &[Pt], i: usize| -> Option<Vec<Pt>> {
        if i + 4 >= p.len() {
            return None;
        }
        let (p0, p1, p2, p3, p4) = (p[i], p[i + 1], p[i + 2], p[i + 3], p[i + 4]);
        let tv = hv(p0, p1).0
            && hv(p1, p2).1
            && hv(p2, p3).0
            && hv(p3, p4).1
            && same_x(p0, p3, EPS_LOCAL)
            && same_x(p0, p4, EPS_LOCAL)
            && same_x(p1, p2, EPS_LOCAL)
            && (p1.x - p0.x) * (p3.x - p2.x) < 0.0;
        let th = hv(p0, p1).1
            && hv(p1, p2).0
            && hv(p2, p3).1
            && hv(p3, p4).0
            && same_y(p0, p3, EPS_LOCAL)
            && same_y(p0, p4, EPS_LOCAL)
            && same_y(p1, p2, EPS_LOCAL)
            && (p1.y - p0.y) * (p3.y - p2.y) < 0.0;
        if tv || th {
            let mut out = p[..=i].to_vec();
            out.push(p4);
            out.extend_from_slice(&p[i + 5..]);
            return Some(dedupe(&out, EPS));
        }
        if i + 5 >= p.len() {
            return None;
        }
        let p5 = p[i + 5];
        let v = hv(p0, p1).1
            && hv(p1, p2).0
            && hv(p2, p3).1
            && hv(p3, p4).0
            && hv(p4, p5).1
            && same_x(p0, p4, EPS_LOCAL)
            && same_x(p0, p5, EPS_LOCAL)
            && same_x(p2, p3, EPS_LOCAL)
            && (p2.x - p1.x) * (p4.x - p3.x) < 0.0;
        let h = hv(p0, p1).0
            && hv(p1, p2).1
            && hv(p2, p3).0
            && hv(p3, p4).1
            && hv(p4, p5).0
            && same_y(p0, p4, EPS_LOCAL)
            && same_y(p0, p5, EPS_LOCAL)
            && same_y(p2, p3, EPS_LOCAL)
            && (p2.y - p1.y) * (p4.y - p3.y) < 0.0;
        if !v && !h {
            return None;
        }
        let mut out = p[..=i].to_vec();
        out.push(p5);
        out.extend_from_slice(&p[i + 6..]);
        Some(dedupe(&out, EPS))
    };
    for _ in 0..8 {
        let mut fix = None;
        'edges: for k in 0..edges.len() {
            if edges[k].is_layout_only {
                continue;
            }
            let points = dedupe(edges[k].pts(), EPS);
            for i in 0..points.len().saturating_sub(4) {
                let Some(c) = without_dogleg(&points, i) else {
                    continue;
                };
                if !candidate_is_safe(edges, k, &c) {
                    continue;
                }
                fix = Some((k, c));
                break 'edges;
            }
        }
        match fix {
            Some((k, c)) => edges[k].points = Some(c),
            None => return,
        }
    }
}

/// The routes' strict crossings with one route swapped for `replacement`
/// (the pairwise count of `strictCrossingCount`, from the crossing index).
fn crossings_with(routes: &Routes, edge: usize, replacement: &[Seg]) -> f64 {
    routes.total - routes.by_route[edge] as f64 + routes.crossings.count(replacement) as f64
        - count_segment_crossings(replacement, &routes.segments[edge], EPS_LOCAL) as f64
}

fn shares_line(lines: &SegmentLineIndex<usize>, s: &Seg, edge: usize) -> bool {
    lines
        .same_axis_near(s, 1.0)
        .any(|(owner, o)| *owner != edge && same_axis_overlap(s, o, 0.5) >= MIN_SHARED)
}

/// `liftObstacleHuggingSameSideRails`.
pub(crate) fn lift_obstacle_hugging_same_side_rails(
    edges: &mut [Edge],
    nodes: &[Node],
    map: &NodeMap,
) {
    const CLEARANCE: f64 = 20.0;
    let (real, labels) = collect_node_rect_entries(&map.values(nodes));
    let vis = visible(edges);
    for _ in 0..8 {
        let routes = Routes::new(edges, &vis);
        let current = routes.total;
        let mut fix = None;
        'edges: for &k in &vis {
            let points = &routes.points[k];
            let s = segs(points);
            if s.len() != 3
                || s[0].horizontal == s[1].horizontal
                || s[2].horizontal == s[1].horizontal
            {
                continue;
            }
            let rail = s[1];
            let ids = endpoint_ids(&edges[k]);
            let blockers: Vec<&Rect> = real
                .iter()
                .filter(|e| {
                    if ids.contains(&e.id.as_str()) {
                        return false;
                    }
                    let r = &e.rect;
                    if rail.horizontal {
                        overlap_length(rail.a.x, rail.b.x, r.left, r.right) >= MIN_SHARED
                            && rail.a.y >= r.top - BUFFER
                            && rail.a.y <= r.bottom + BUFFER
                    } else {
                        overlap_length(rail.a.y, rail.b.y, r.top, r.bottom) >= MIN_SHARED
                            && rail.a.x >= r.left - BUFFER
                            && rail.a.x <= r.right + BUFFER
                    }
                })
                .map(|e| &e.rect)
                .collect();
            if blockers.is_empty() {
                continue;
            }
            let coords = if rail.horizontal {
                [
                    blockers.iter().fold(f64::INFINITY, |m, r| jmin(m, r.top)) - CLEARANCE,
                    blockers
                        .iter()
                        .fold(f64::NEG_INFINITY, |m, r| jmax(m, r.bottom))
                        + CLEARANCE,
                ]
            } else {
                [
                    blockers.iter().fold(f64::INFINITY, |m, r| jmin(m, r.left)) - CLEARANCE,
                    blockers
                        .iter()
                        .fold(f64::NEG_INFINITY, |m, r| jmax(m, r.right))
                        + CLEARANCE,
                ]
            };
            for coord in coords {
                let mut c = points.clone();
                if rail.horizontal {
                    c[rail.index].y = coord;
                    c[rail.index + 1].y = coord;
                } else if rail.vertical {
                    c[rail.index].x = coord;
                    c[rail.index + 1].x = coord;
                } else {
                    continue;
                }
                let c = simplify(dedupe(&c, EPS));
                let cs = segs(&c);
                if cs.len() + 1 != c.len() {
                    continue;
                }
                let hits = cs.iter().any(|s| {
                    segment_hits_any_rect(s.a, s.b, &real, &ids, -BUFFER)
                        || segment_hits_any_rect(s.a, s.b, &labels, &[], -BUFFER)
                });
                if hits || cs.iter().any(|s| shares_line(&routes.lines, s, k)) {
                    continue;
                }
                if crossings_with(&routes, k, &cs) <= current {
                    fix = Some((k, c));
                    break 'edges;
                }
            }
        }
        match fix {
            Some((k, c)) => edges[k].points = Some(c),
            None => return,
        }
    }
}

fn step(from: Pt, to: Pt) -> (i8, i8) {
    let sign = |d: f64| {
        if d.abs() < EPS_LOCAL {
            0
        } else if d > 0.0 {
            1
        } else if d < 0.0 {
            -1
        } else {
            // NaN: `Math.sign` gives NaN, which prints apart from every sign.
            2
        }
    };
    (sign(to.x - from.x), sign(to.y - from.y))
}

fn keeps_terminal_legs(points: &[Pt], c: &[Pt]) -> bool {
    let (n, m) = (points.len(), c.len());
    if n < 2 || m < 2 {
        return false;
    }
    step(points[0], points[1]) == step(c[0], c[1])
        && step(points[n - 2], points[n - 1]) == step(c[m - 2], c[m - 1])
}

/// `liftRailsOffForeignEdgeLabels`.
pub(crate) fn lift_rails_off_foreign_edge_labels(
    edges: &mut [Edge],
    nodes: &[Node],
    map: &NodeMap,
) {
    let (real, labels) = collect_node_rect_entries(&map.values(nodes));
    if labels.is_empty() {
        return;
    }
    let vis = visible(edges);
    let mut by_edge: Vec<Vec<Seg>> = vec![Vec::new(); edges.len()];
    for &k in &vis {
        by_edge[k] = segs(&dedupe(edges[k].pts(), EPS));
    }
    let hugs = |rail: &Seg, r: &Rect| {
        if rail.horizontal {
            overlap_length(rail.a.x, rail.b.x, r.left, r.right) >= MIN_SHARED
                && rail.a.y >= r.top - BUFFER
                && rail.a.y <= r.bottom + BUFFER
        } else {
            overlap_length(rail.a.y, rail.b.y, r.top, r.bottom) >= MIN_SHARED
                && rail.a.x >= r.left - BUFFER
                && rail.a.x <= r.right + BUFFER
        }
    };
    let mut rails = 1usize;
    for &k in &vis {
        rails += by_edge[k].len().saturating_sub(2);
    }
    for _ in 0..rails {
        let index = CrossingIndex::new(vis.iter().flat_map(|&k| by_edge[k].iter()), EPS_LOCAL);
        let lines = SegmentLineIndex::new(
            vis.iter()
                .flat_map(|&k| by_edge[k].iter().map(move |s| (k, *s))),
        );
        let mut fix = None;
        'edges: for &k in &vis {
            let e = &edges[k];
            let points = dedupe(e.pts(), EPS);
            let segments = &by_edge[k];
            if segments.len() + 1 != points.len() || segments.len() < 3 {
                continue;
            }
            let own_label: Vec<&str> = e.label_node_id.as_deref().into_iter().collect();
            for rail in &segments[1..segments.len() - 1] {
                let Some(label) = labels.iter().find(|l| {
                    e.label_node_id.as_deref() != Some(l.id.as_str()) && hugs(rail, &l.rect)
                }) else {
                    continue;
                };
                let coord = if rail.horizontal { rail.a.y } else { rail.a.x };
                let (low, high) = if rail.horizontal {
                    (label.rect.top, label.rect.bottom)
                } else {
                    (label.rect.left, label.rect.right)
                };
                let mut coords = [low - ROUTE_TOUCH_TOLERANCE, high + ROUTE_TOUCH_TOLERANCE];
                // A two-element `Array.sort`: swap when the second sorts first.
                if (coords[1] - coord).abs() - (coords[0] - coord).abs() < 0.0 {
                    coords.swap(0, 1);
                }
                let crossings =
                    index.count(segments) - count_segment_crossings(segments, segments, EPS_LOCAL);
                for next in coords {
                    let mut moved = points.clone();
                    for i in [rail.index, rail.index + 1] {
                        if rail.horizontal {
                            moved[i].y = next;
                        } else {
                            moved[i].x = next;
                        }
                    }
                    let c = simplify(dedupe(&moved, EPS));
                    let cs = segs(&c);
                    if cs.len() + 1 != c.len() || !keeps_terminal_legs(&points, &c) {
                        continue;
                    }
                    let last = cs.len() - 1;
                    let blocked = cs.iter().enumerate().any(|(i, s)| {
                        let mut ends: Vec<&str> = Vec::new();
                        if i == 0 && !e.start.is_empty() {
                            ends.push(&e.start);
                        }
                        if i == last && !e.end.is_empty() {
                            ends.push(&e.end);
                        }
                        segment_hits_any_rect(s.a, s.b, &real, &ends, -BUFFER)
                            || segment_hits_any_rect(s.a, s.b, &labels, &own_label, -BUFFER)
                    });
                    if blocked || cs.iter().any(|s| shares_line(&lines, s, k)) {
                        continue;
                    }
                    let after =
                        index.count(&cs) - count_segment_crossings(&cs, segments, EPS_LOCAL);
                    if after <= crossings {
                        fix = Some((k, c, cs));
                        break 'edges;
                    }
                }
            }
        }
        match fix {
            Some((k, c, cs)) => {
                edges[k].points = Some(c);
                by_edge[k] = cs;
            }
            None => return,
        }
    }
}

fn path_length(points: &[Pt]) -> f64 {
    segs(points)
        .iter()
        .fold(0.0, |sum, s| sum + hypot(s.a.x - s.b.x, s.a.y - s.b.y))
}

fn runs_along_border(s: &Seg, r: &Rect) -> bool {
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

fn js_sign(v: f64) -> f64 {
    if v > 0.0 {
        1.0
    } else if v < 0.0 {
        -1.0
    } else {
        v
    }
}

fn shortcut_candidates_at(points: &[Pt], index: usize) -> Vec<Vec<Pt>> {
    if index + 3 >= points.len() {
        return Vec::new();
    }
    let (p0, p1, p2, p3) = (
        points[index],
        points[index + 1],
        points[index + 2],
        points[index + 3],
    );
    let hvh = is_horizontal(p0, p1, EPS_LOCAL)
        && is_vertical(p1, p2, EPS_LOCAL)
        && is_horizontal(p2, p3, EPS_LOCAL);
    let vhv = is_vertical(p0, p1, EPS_LOCAL)
        && is_horizontal(p1, p2, EPS_LOCAL)
        && is_vertical(p2, p3, EPS_LOCAL);
    if !hvh && !vhv {
        return Vec::new();
    }
    let differ = |a: f64, b: f64| {
        let (a, b) = (js_sign(a), js_sign(b));
        // `!==` on numbers: NaN differs from everything.
        !(a == b)
    };
    let oppose = if hvh {
        differ(p1.x - p0.x, p3.x - p2.x)
    } else {
        differ(p1.y - p0.y, p3.y - p2.y)
    };
    if !oppose {
        return Vec::new();
    }
    let raw: Vec<Vec<Pt>> = if same_x(p0, p3, EPS_LOCAL) || same_y(p0, p3, EPS_LOCAL) {
        let mut c = points[..=index].to_vec();
        c.extend_from_slice(&points[index + 3..]);
        vec![c]
    } else {
        [pt(p0.x, p3.y), pt(p3.x, p0.y)]
            .into_iter()
            .map(|corner| {
                let mut c = points[..=index].to_vec();
                c.push(corner);
                c.extend_from_slice(&points[index + 3..]);
                c
            })
            .collect()
    };
    let mut seen = HashSet::new();
    raw.into_iter()
        .map(|c| simplify(dedupe(&c, EPS)))
        .filter(|c| {
            if segs(c).len() + 1 != c.len() || !c.iter().any(|&p| same_point(p, p3, EPS_LOCAL)) {
                return false;
            }
            let key = c
                .iter()
                .map(|p| format!("{},{}", to_fixed(p.x, 3), to_fixed(p.y, 3)))
                .collect::<Vec<_>>()
                .join("|");
            seen.insert(key)
        })
        .collect()
}

/// `shortcutRedundantOrthogonalJogs`.
pub(crate) fn shortcut_redundant_orthogonal_jogs(
    edges: &mut [Edge],
    nodes: &[Node],
    map: &NodeMap,
) {
    let (real, labels) = collect_node_rect_entries(&map.values(nodes));
    let vis = visible(edges);
    let node_hits = RectHitIndex::new(&real, BUFFER);
    let label_hits = RectHitIndex::new(&labels, BUFFER);
    let end_rects = |e: &Edge| -> Vec<Rect> {
        endpoint_ids(e)
            .into_iter()
            .filter_map(|id| map.get(nodes, id).and_then(rect_of_node))
            .collect()
    };
    let enters = |points: &[Pt], r: &Rect| {
        segs(points)
            .iter()
            .any(|s| segment_overlaps_rect(s.a, s.b, r, -BUFFER))
    };
    for _ in 0..8 {
        let routes = Routes::new(edges, &vis);
        let current = routes.total;
        let mut best: Option<(usize, Vec<Pt>)> = None;
        let mut best_crossings = current;
        let mut best_bends = f64::INFINITY;
        let mut best_length = f64::INFINITY;
        for &k in &vis {
            let e = &edges[k];
            let cur = &routes.points[k];
            let cur_bends = count_bends(cur, EPS_LOCAL);
            let cur_length = path_length(cur);
            let ids = endpoint_ids(e);
            let rects = end_rects(e);
            for index in 0..(cur.len() + 1).saturating_sub(4) {
                for c in shortcut_candidates_at(cur, index) {
                    let bends = count_bends(&c, EPS_LOCAL);
                    let length = path_length(&c);
                    let improves = bends < cur_bends
                        || (bends == cur_bends && length < cur_length - EPS_LOCAL);
                    if !improves || rects.iter().any(|r| !enters(cur, r) && enters(&c, r)) {
                        continue;
                    }
                    let cs = segs(&c);
                    let unsafe_ = cs.iter().any(|s| {
                        node_hits.hits(s.a, s.b, &ids)
                            || label_hits.hits(s.a, s.b, &[])
                            || (rects.iter().any(|r| runs_along_border(s, r))
                                && !routes.segments[k].iter().any(|o| segment_lies_within(s, o)))
                    });
                    if unsafe_ || cs.iter().any(|s| shares_line(&routes.lines, s, k)) {
                        continue;
                    }
                    let rerouted = segs(&dedupe(&c, EPS));
                    let crossings = crossings_with(&routes, k, &rerouted);
                    if crossings > current {
                        continue;
                    }
                    let b = bends as f64;
                    if crossings > best_crossings
                        || (crossings == best_crossings
                            && (b > best_bends || (b == best_bends && length >= best_length)))
                    {
                        continue;
                    }
                    best = Some((k, c));
                    best_crossings = crossings;
                    best_bends = b;
                    best_length = length;
                }
            }
        }
        match best {
            Some((k, c)) => edges[k].points = Some(c),
            None => return,
        }
    }
}
