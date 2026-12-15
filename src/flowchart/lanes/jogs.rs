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
fn crossing_count(segments: &[Vec<Seg>]) -> usize {
    (0..segments.len())
        .map(|i| crossings_of(segments, i, &segments[i], i + 1))
        .sum()
}

/// [`crossing_count`] with link `k` drawn as `segs`, from the current
/// `total`: only the pairs with link `k` change.
fn replaced_crossings(segments: &[Vec<Seg>], total: usize, k: usize, segs: &[Seg]) -> usize {
    total - crossings_of(segments, k, &segments[k], 0) + crossings_of(segments, k, segs, 0)
}

/// The crossings between `segs`, standing for link `k`, and the links from
/// `from` on, each pair taken in link order like the full count.
fn crossings_of(segments: &[Vec<Seg>], k: usize, segs: &[Seg], from: usize) -> usize {
    let mut count = 0;
    for (j, other) in segments.iter().enumerate().skip(from) {
        if j == k {
            continue;
        }
        let (first, second) = if k < j {
            (segs, &other[..])
        } else {
            (&other[..], segs)
        };
        for a in first {
            for b in second {
                if strictly_cross(a.a, a.b, b.a, b.b, EPS) {
                    count += 1;
                }
            }
        }
    }
    count
}

/// The crossings involving link `a` or `b`, counted once each.
fn pair_crossings(segments: &[Vec<Seg>], a: usize, b: usize) -> usize {
    let (a, b) = (a.min(b), a.max(b));
    let between = crossings_of(&segments[..=b], a, &segments[a], b);
    crossings_of(segments, a, &segments[a], 0) + crossings_of(segments, b, &segments[b], 0)
        - between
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

/// `collectNodeRectEntries`: the real nodes' and the link labels' boxes.
fn node_rect_entries(layout: &Layout) -> (Vec<Info>, Vec<Info>) {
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
    (real, labels)
}

fn visible_edges(layout: &Layout) -> Vec<usize> {
    (0..layout.edges.len())
        .filter(|&k| !layout.edges[k].is_layout_only)
        .collect()
}

fn endpoint_ids(layout: &Layout, k: usize) -> Vec<&str> {
    let e = &layout.edges[k];
    [e.start.as_str(), e.end.as_str()]
        .into_iter()
        .filter(|id| !id.is_empty())
        .collect()
}

/// The safety checks both passes share: clear of the other nodes and the
/// labels, on no other link's track, and with no more crossings.
fn clear_of_obstacles(segs: &[Seg], ids: &[&str], rects: &(Vec<Info>, Vec<Info>)) -> bool {
    !segs.iter().any(|s| {
        segment_hits_any_rect(s.a, s.b, &rects.0, ids, -BUFFER)
            || segment_hits_any_rect(s.a, s.b, &rects.1, &[], -BUFFER)
    })
}

fn shares_any_track(segments: &[Vec<Seg>], v: usize, segs: &[Seg]) -> bool {
    segments.iter().enumerate().any(|(o, other)| {
        o != v
            && segs
                .iter()
                .any(|c| other.iter().any(|s| shared_length(c, s, 0.5) >= MIN_SHARED))
    })
}

pub(super) fn shortcut_redundant_orthogonal_jogs(layout: &mut Layout) {
    let rects = node_rect_entries(layout);
    let index = layout.index();
    let visible = visible_edges(layout);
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
        let current_crossings = crossing_count(&segments);
        let mut best: Option<(usize, Vec<Pt>)> = None;
        let mut best_crossings = current_crossings;
        let mut best_bends = usize::MAX;
        let mut best_length = f64::INFINITY;

        for (v, current) in points.iter().enumerate() {
            let ids = endpoint_ids(layout, visible[v]);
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
                    // (Each segment is checked against the nodes, the labels
                    // and its end nodes' borders before the next.)
                    let unsafe_segment = segs.iter().any(|s| {
                        !clear_of_obstacles(std::slice::from_ref(s), &ids, &rects)
                            || endpoint_rects[v].iter().any(|r| runs_along_border(s, r))
                    });
                    if unsafe_segment || shares_any_track(&segments, v, &segs) {
                        continue;
                    }
                    let crossings = replaced_crossings(&segments, current_crossings, v, &segs);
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

/// The orthogonal segments of a polyline with the index of their first
/// point (`OrthogonalSegment.index`).
fn indexed_segments(points: &[Pt]) -> Vec<(usize, Seg)> {
    (0..points.len().saturating_sub(1))
        .filter_map(|i| {
            let (a, b) = (points[i], points[i + 1]);
            let horizontal = is_horizontal(a, b, EPS);
            let vertical = is_vertical(a, b, EPS);
            (horizontal || vertical).then_some((
                i,
                Seg {
                    a,
                    b,
                    horizontal,
                    vertical,
                },
            ))
        })
        .collect()
}

/// `liftObstacleHuggingSameSideRails`: the middle rail of a three-segment
/// link that runs along (or through) another node moves clear of it.
pub(super) fn lift_obstacle_hugging_same_side_rails(layout: &mut Layout) {
    const CLEARANCE: f64 = 20.0;
    let rects = node_rect_entries(layout);
    let visible = visible_edges(layout);
    for _ in 0..MAX_ITERATIONS {
        let points: Vec<Vec<Pt>> = visible
            .iter()
            .map(|&k| dedupe(layout.edges[k].points.as_deref().unwrap_or(&[]), EPS))
            .collect();
        let segments: Vec<Vec<Seg>> = points.iter().map(|p| orthogonal_segments(p, EPS)).collect();
        let current_crossings = crossing_count(&segments);
        let mut fix: Option<(usize, Vec<Pt>)> = None;
        'edges: for (v, current) in points.iter().enumerate() {
            let segs = indexed_segments(current);
            if segs.len() != 3
                || segs[0].1.horizontal == segs[1].1.horizontal
                || segs[2].1.horizontal == segs[1].1.horizontal
            {
                continue;
            }
            let (index, rail) = segs[1];
            let ids = endpoint_ids(layout, visible[v]);
            let blockers: Vec<&Bounds> = rects
                .0
                .iter()
                .filter(|entry| !ids.contains(&entry.id.as_str()))
                .map(|entry| &entry.rect)
                .filter(|r| {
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
                .collect();
            if blockers.is_empty() {
                continue;
            }
            let coords = if rail.horizontal {
                [
                    blockers.iter().map(|r| r.top).fold(f64::INFINITY, f64::min) - CLEARANCE,
                    blockers
                        .iter()
                        .map(|r| r.bottom)
                        .fold(f64::NEG_INFINITY, f64::max)
                        + CLEARANCE,
                ]
            } else {
                [
                    blockers
                        .iter()
                        .map(|r| r.left)
                        .fold(f64::INFINITY, f64::min)
                        - CLEARANCE,
                    blockers
                        .iter()
                        .map(|r| r.right)
                        .fold(f64::NEG_INFINITY, f64::max)
                        + CLEARANCE,
                ]
            };
            for coord in coords {
                let mut moved = current.clone();
                if rail.horizontal {
                    moved[index].y = coord;
                    moved[index + 1].y = coord;
                } else {
                    moved[index].x = coord;
                    moved[index + 1].x = coord;
                }
                let candidate = simplify(&dedupe(&moved, EPS));
                let segs = orthogonal_segments(&candidate, EPS);
                if segs.len() + 1 != candidate.len()
                    || !clear_of_obstacles(&segs, &ids, &rects)
                    || shares_any_track(&segments, v, &segs)
                    || replaced_crossings(&segments, current_crossings, v, &segs)
                        > current_crossings
                {
                    continue;
                }
                fix = Some((visible[v], candidate));
                break 'edges;
            }
        }
        let Some((k, path)) = fix else { return };
        layout.edges[k].points = Some(path);
    }
}

/// `swapDestinationTerminalTailsToReduceCrossings`: two links into the same
/// node trade their final legs when that removes crossings.
pub(super) fn swap_destination_terminal_tails(layout: &mut Layout) {
    let rects = node_rect_entries(layout);
    let index = layout.index();
    let visible = visible_edges(layout);
    for _ in 0..4 {
        let points: Vec<Vec<Pt>> = visible
            .iter()
            .map(|&k| dedupe(layout.edges[k].points.as_deref().unwrap_or(&[]), EPS))
            .collect();
        let segments: Vec<Vec<Seg>> = points.iter().map(|p| orthogonal_segments(p, EPS)).collect();
        let current_crossings = crossing_count(&segments);
        if current_crossings == 0 {
            return;
        }
        let bends: Vec<usize> = points.iter().map(|p| count_bends(p, EPS)).collect();
        let current_bends: usize = bends.iter().sum();

        // `edgesByDestination`, in the order destinations first appear.
        let mut groups: Vec<(&str, Vec<usize>)> = Vec::new();
        for (v, &k) in visible.iter().enumerate() {
            let end = layout.edges[k].end.as_str();
            if end.is_empty() || !index.contains_key(end) || points[v].len() < 4 {
                continue;
            }
            match groups.iter_mut().find(|(id, _)| *id == end) {
                Some((_, g)) => g.push(v),
                None => groups.push((end, vec![v])),
            }
        }

        let tail = |v: usize| {
            let p = &points[v];
            if p.len() < 4 {
                return None;
            }
            let (a, b) = (p[p.len() - 2], p[p.len() - 1]);
            (is_horizontal(a, b, EPS) || is_vertical(a, b, EPS)).then_some((a, b))
        };
        let with_tail = |v: usize, (tail_start, terminal): (Pt, Pt)| {
            let p = &points[v];
            if p.len() < 3 {
                return None;
            }
            let (start, turn) = (p[0], p[1]);
            let connector = if is_horizontal(start, turn, EPS) {
                pt(turn.x, tail_start.y)
            } else if is_vertical(start, turn, EPS) {
                pt(tail_start.x, turn.y)
            } else {
                return None;
            };
            let c = simplify(&dedupe(
                &[start, turn, connector, tail_start, terminal],
                EPS,
            ));
            (orthogonal_segments(&c, EPS).len() + 1 == c.len()).then_some(c)
        };

        let mut best: Option<[(usize, Vec<Pt>); 2]> = None;
        let mut best_crossings = current_crossings;
        let mut best_bends = current_bends;
        for (_, group) in &groups {
            for i in 0..group.len() {
                for j in i + 1..group.len() {
                    let (first, second) = (group[i], group[j]);
                    let (Some(ft), Some(st)) = (tail(first), tail(second)) else {
                        continue;
                    };
                    let (Some(fc), Some(sc)) = (with_tail(first, st), with_tail(second, ft)) else {
                        continue;
                    };
                    let mut replaced = segments.clone();
                    replaced[first] = orthogonal_segments(&fc, EPS);
                    replaced[second] = orthogonal_segments(&sc, EPS);
                    let safe = |v: usize| {
                        let ids = endpoint_ids(layout, visible[v]);
                        let segs = &replaced[v];
                        !segs
                            .iter()
                            .any(|s| segment_hits_any_rect(s.a, s.b, &rects.0, &ids, -BUFFER))
                            && !shares_any_track(&replaced, v, segs)
                    };
                    if !safe(first) || !safe(second) {
                        continue;
                    }
                    let crossings = current_crossings - pair_crossings(&segments, first, second)
                        + pair_crossings(&replaced, first, second);
                    let candidate_bends = current_bends - bends[first] - bends[second]
                        + count_bends(&fc, EPS)
                        + count_bends(&sc, EPS);
                    if crossings >= current_crossings {
                        continue;
                    }
                    if crossings > best_crossings
                        || (crossings == best_crossings && candidate_bends >= best_bends)
                    {
                        continue;
                    }
                    best = Some([(visible[first], fc), (visible[second], sc)]);
                    best_crossings = crossings;
                    best_bends = candidate_bends;
                }
            }
        }
        let Some(best) = best else { return };
        for (k, p) in best {
            layout.edges[k].points = Some(p);
        }
    }
}

/// `withoutDogleg`: the polyline with the rectangular dogleg starting at
/// `i` cut out, when there is one.
fn without_dogleg(points: &[Pt], i: usize) -> Option<Vec<Pt>> {
    if i + 4 >= points.len() {
        return None;
    }
    let [p0, p1, p2, p3, p4] = [
        points[i],
        points[i + 1],
        points[i + 2],
        points[i + 3],
        points[i + 4],
    ];
    let (h, v) = (
        |a: Pt, b: Pt| is_horizontal(a, b, EPS),
        |a: Pt, b: Pt| is_vertical(a, b, EPS),
    );
    let terminal_vertical = h(p0, p1)
        && v(p1, p2)
        && h(p2, p3)
        && v(p3, p4)
        && same_x(p0, p3, EPS)
        && same_x(p0, p4, EPS)
        && same_x(p1, p2, EPS)
        && (p1.x - p0.x) * (p3.x - p2.x) < 0.0;
    let terminal_horizontal = v(p0, p1)
        && h(p1, p2)
        && v(p2, p3)
        && h(p3, p4)
        && same_y(p0, p3, EPS)
        && same_y(p0, p4, EPS)
        && same_y(p1, p2, EPS)
        && (p1.y - p0.y) * (p3.y - p2.y) < 0.0;
    let spliced = |keep: usize| {
        let mut c = points[..=i].to_vec();
        c.push(points[i + keep]);
        c.extend_from_slice(&points[i + keep + 1..]);
        dedupe(&c, EPS)
    };
    if terminal_vertical || terminal_horizontal {
        return Some(spliced(4));
    }
    if i + 5 >= points.len() {
        return None;
    }
    let p5 = points[i + 5];
    let vertical = v(p0, p1)
        && h(p1, p2)
        && v(p2, p3)
        && h(p3, p4)
        && v(p4, p5)
        && same_x(p0, p4, EPS)
        && same_x(p0, p5, EPS)
        && same_x(p2, p3, EPS)
        && (p2.x - p1.x) * (p4.x - p3.x) < 0.0;
    let horizontal = h(p0, p1)
        && v(p1, p2)
        && h(p2, p3)
        && v(p3, p4)
        && h(p4, p5)
        && same_y(p0, p4, EPS)
        && same_y(p0, p5, EPS)
        && same_y(p2, p3, EPS)
        && (p2.y - p1.y) * (p4.y - p3.y) < 0.0;
    (vertical || horizontal).then(|| spliced(5))
}

/// `collapseRedundantRectangularDoglegs` (`direction/materializedGeometry.ts`):
/// a link that leaves its line, runs alongside it and comes back takes the
/// straight line instead, when that is safe.
pub(super) fn collapse_redundant_rectangular_doglegs(layout: &mut Layout) {
    let rects = node_rect_entries(layout);
    let visible = visible_edges(layout);
    for _ in 0..MAX_ITERATIONS {
        let mut fixed = None;
        'edges: for &k in &visible {
            let points = dedupe(layout.edges[k].points.as_deref().unwrap_or(&[]), EPS);
            let ids = endpoint_ids(layout, k);
            for i in 0..(points.len() + 1).saturating_sub(5) {
                let Some(candidate) = without_dogleg(&points, i) else {
                    continue;
                };
                // `candidateIsSafe`.
                let segs = orthogonal_segments(&candidate, EPS);
                if segs.len() + 1 != candidate.len() || !clear_of_obstacles(&segs, &ids, &rects) {
                    continue;
                }
                let blocked = layout.edges.iter().enumerate().any(|(o, other)| {
                    if o == k || other.is_layout_only {
                        return false;
                    }
                    let Some(op) = other.points.as_deref().filter(|p| p.len() >= 2) else {
                        return false;
                    };
                    let others = orthogonal_segments(&dedupe(op, EPS), EPS);
                    segs.iter().any(|c| {
                        others.iter().any(|s| {
                            shared_length(c, s, 0.5) >= MIN_SHARED
                                || strictly_cross(c.a, c.b, s.a, s.b, EPS)
                        })
                    })
                });
                if blocked {
                    continue;
                }
                fixed = Some((k, candidate));
                break 'edges;
            }
        }
        let Some((k, path)) = fixed else { return };
        layout.edges[k].points = Some(path);
    }
}
