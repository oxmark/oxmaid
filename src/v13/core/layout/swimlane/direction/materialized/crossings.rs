//! `resolveRenderedOrthogonalCrossings` (`direction/materializedGeometry.ts`): reroutes
//! one edge (or a pair) around the outside of the drawing when that removes crossings.

use std::cell::RefCell;
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use super::super::super::config::{LINE_HOP_RADIUS, ROUTE_TOUCH_TOLERANCE, TERMINAL_HOP_CLEARANCE};
use super::super::super::lanes::LaneModel;
use super::super::super::{
    hypot, jmax, jmin, js_sort, num_key, pt, to_fixed, Edge, Node, Pt, RSide, Rect, RSIDES,
};
use super::super::crossing_index::{
    count_crossings_with_others_up_to, count_flagged_segment_crossings, shapes_touch_at_bend,
    CrossingIndex, RectHitIndex, RouteShape, TrackConflictIndex, TrackPath,
};
use super::super::geometry::{
    bend_points, count_bends, dedupe, is_horizontal, is_vertical, orthogonal_port_path,
    port_for_rect_side, rect_of_node, same_axis_overlap, same_side_track_path,
    segment_hits_any_rect, segment_overlaps_rect, simplify, NodeInfo, RectEntry, Seg, EPS,
};
use super::super::label_anchoring::NodeMap;
use super::super::lane_containment::{
    crossing_points_between, hops_stay_inside_band, shared_lane_band, stays_inside_band,
};
use super::{endpoint_ids, segs, visible, EPS_LOCAL, MIN_SHARED};

const ANCHOR: f64 = 20.0;
const EXTRA_CHANNEL_COUNT: usize = 2;
const MAX_ITERATIONS: usize = 4;
const MAX_PAIR_CANDIDATES_PER_EDGE: usize = 48;

#[derive(Clone, Copy, PartialEq)]
struct Tracks {
    top: f64,
    bottom: f64,
    left: f64,
    right: f64,
}

impl Tracks {
    fn of(&self, side: RSide) -> f64 {
        match side {
            RSide::Top => self.top,
            RSide::Bottom => self.bottom,
            RSide::Left => self.left,
            RSide::Right => self.right,
        }
    }

    fn outward(&self, side: RSide) -> [f64; EXTRA_CHANNEL_COUNT + 1] {
        let o = if matches!(side, RSide::Left | RSide::Top) {
            -1.0
        } else {
            1.0
        };
        let base = self.of(side);
        std::array::from_fn(|c| base + o * ANCHOR * c as f64)
    }

    fn key(&self) -> [u64; 4] {
        [self.top, self.bottom, self.left, self.right].map(num_key)
    }
}

/// A rerouting the pass may take (`toCandidate`).
struct Cand {
    path: Vec<Pt>,
    rerouted: Vec<Seg>,
    bends: usize,
}

fn to_candidate(path: Vec<Pt>) -> Cand {
    Cand {
        rerouted: segs(&dedupe(&path, EPS)),
        bends: count_bends(&path, EPS_LOCAL),
        path,
    }
}

fn route_shape(points: &[Pt], segments: Option<Vec<Seg>>) -> (Vec<Seg>, RouteShape) {
    let segments = segments.unwrap_or_else(|| segs(points));
    let shape = RouteShape {
        touch_segments: segs(&dedupe(points, EPS)),
        bends: bend_points(points),
    };
    (segments, shape)
}

fn push_orthogonal(candidates: &mut Vec<Vec<Pt>>, points: Vec<Pt>) {
    let c = simplify(dedupe(&points, EPS));
    if segs(&c).len() + 1 == c.len() {
        candidates.push(c);
    }
}

/// `PointKeys(3)`'s strings, as small numbers: each distinct coordinate is spelled with
/// `toFixed(3)` once, and equal spellings share a number.
#[derive(Default)]
struct FixedKeys {
    by_value: HashMap<u64, u32>,
    by_text: HashMap<String, u32>,
}

impl FixedKeys {
    fn key(&mut self, v: f64) -> u32 {
        if let Some(&k) = self.by_value.get(&num_key(v)) {
            return k;
        }
        let next = self.by_text.len() as u32;
        let k = *self.by_text.entry(to_fixed(v, 3)).or_insert(next);
        self.by_value.insert(num_key(v), k);
        k
    }

    /// `pathKey`: equal exactly when the `toFixed(3)` spellings are.
    fn path(&mut self, path: &[Pt]) -> Vec<u32> {
        let mut out = Vec::with_capacity(2 * path.len());
        for p in path {
            out.push(self.key(p.x));
            out.push(self.key(p.y));
        }
        out
    }
}

fn dedupe_candidate_paths(candidates: Vec<Vec<Pt>>, keys: &RefCell<FixedKeys>) -> Vec<Vec<Pt>> {
    let mut seen = HashSet::new();
    let mut keys = keys.borrow_mut();
    candidates
        .into_iter()
        .map(|c| dedupe(&c, EPS))
        .filter(|c| c.len() >= 2 && seen.insert(keys.path(c)))
        .collect()
}

fn local_track_for_same_side(src: Pt, side: RSide, dst: Pt) -> f64 {
    match side {
        RSide::Left => jmin(src.x, dst.x) - ANCHOR,
        RSide::Right => jmax(src.x, dst.x) + ANCHOR,
        RSide::Top => jmin(src.y, dst.y) - ANCHOR,
        RSide::Bottom => jmax(src.y, dst.y) + ANCHOR,
    }
}

fn build_candidates_for_sides(
    src: Pt,
    src_side: RSide,
    dst: Pt,
    dst_side: RSide,
    tracks: &Tracks,
    keys: &RefCell<FixedKeys>,
) -> Vec<Vec<Pt>> {
    let mut c = Vec::new();
    if let Some(base) = orthogonal_port_path(src, src_side, dst, dst_side, ANCHOR, EPS_LOCAL) {
        push_orthogonal(&mut c, base);
    }
    if src_side == dst_side {
        let outward = if matches!(src_side, RSide::Left | RSide::Top) {
            -1.0
        } else {
            1.0
        };
        for seed in [
            local_track_for_same_side(src, src_side, dst),
            tracks.of(src_side),
        ] {
            for channel in 0..=EXTRA_CHANNEL_COUNT {
                push_orthogonal(
                    &mut c,
                    same_side_track_path(
                        src,
                        src_side,
                        dst,
                        seed + outward * ANCHOR * channel as f64,
                    ),
                );
            }
        }
    }
    let (sh, dh) = (src_side.horizontal(), dst_side.horizontal());
    if sh && !dh {
        for x in tracks.outward(src_side) {
            for y in tracks.outward(dst_side) {
                push_orthogonal(&mut c, vec![src, pt(x, src.y), pt(x, y), pt(dst.x, y), dst]);
            }
        }
    } else if !sh && dh {
        for y in tracks.outward(src_side) {
            for x in tracks.outward(dst_side) {
                push_orthogonal(&mut c, vec![src, pt(src.x, y), pt(x, y), pt(x, dst.y), dst]);
            }
        }
    } else if sh {
        let ys: Vec<f64> = tracks
            .outward(RSide::Top)
            .into_iter()
            .chain(tracks.outward(RSide::Bottom))
            .collect();
        for st in tracks.outward(src_side) {
            for dt in tracks.outward(dst_side) {
                for &y in &ys {
                    push_orthogonal(
                        &mut c,
                        vec![src, pt(st, src.y), pt(st, y), pt(dt, y), pt(dt, dst.y), dst],
                    );
                }
            }
        }
    } else {
        let xs: Vec<f64> = tracks
            .outward(RSide::Left)
            .into_iter()
            .chain(tracks.outward(RSide::Right))
            .collect();
        for st in tracks.outward(src_side) {
            for dt in tracks.outward(dst_side) {
                for &x in &xs {
                    push_orthogonal(
                        &mut c,
                        vec![src, pt(src.x, st), pt(x, st), pt(x, dt), pt(dst.x, dt), dst],
                    );
                }
            }
        }
    }
    dedupe_candidate_paths(c, keys)
}

fn terminal_preserving_candidates(
    edge: &Edge,
    infos: &HashMap<String, NodeInfo>,
    tracks: &Tracks,
) -> Vec<Vec<Pt>> {
    let Some(dst_node) = (!edge.end.is_empty())
        .then(|| infos.get(&edge.end))
        .flatten()
    else {
        return Vec::new();
    };
    if edge.start.is_empty() {
        return Vec::new();
    }
    let points = dedupe(edge.pts(), EPS);
    if points.len() < 4 {
        return Vec::new();
    }
    let (first, departure) = (points[0], points[1]);
    let mut c = Vec::new();
    let ext_x: Vec<f64> = tracks
        .outward(RSide::Left)
        .into_iter()
        .chain(tracks.outward(RSide::Right))
        .collect();
    let ext_y: Vec<f64> = tracks
        .outward(RSide::Top)
        .into_iter()
        .chain(tracks.outward(RSide::Bottom))
        .collect();
    if is_vertical(first, departure, EPS_LOCAL) {
        for side in RSIDES {
            let dst = port_for_rect_side(dst_node, side);
            let target_y: Vec<f64> = if matches!(side, RSide::Top | RSide::Bottom) {
                tracks.outward(side).to_vec()
            } else {
                ext_y.clone()
            };
            for &track in &ext_x {
                if side.horizontal() {
                    push_orthogonal(
                        &mut c,
                        vec![
                            first,
                            departure,
                            pt(track, departure.y),
                            pt(track, dst.y),
                            dst,
                        ],
                    );
                }
                for &t in &target_y {
                    push_orthogonal(
                        &mut c,
                        vec![
                            first,
                            departure,
                            pt(track, departure.y),
                            pt(track, t),
                            pt(dst.x, t),
                            dst,
                        ],
                    );
                }
            }
        }
    } else if is_horizontal(first, departure, EPS_LOCAL) {
        for side in RSIDES {
            let dst = port_for_rect_side(dst_node, side);
            let target_x: Vec<f64> = if matches!(side, RSide::Left | RSide::Right) {
                tracks.outward(side).to_vec()
            } else {
                ext_x.clone()
            };
            for &track in &ext_y {
                if !side.horizontal() {
                    push_orthogonal(
                        &mut c,
                        vec![
                            first,
                            departure,
                            pt(departure.x, track),
                            pt(dst.x, track),
                            dst,
                        ],
                    );
                }
                for &t in &target_x {
                    push_orthogonal(
                        &mut c,
                        vec![
                            first,
                            departure,
                            pt(departure.x, track),
                            pt(t, track),
                            pt(t, dst.y),
                            dst,
                        ],
                    );
                }
            }
        }
    }
    c
}

/// `pathLength`: the Manhattan length.
fn path_length(points: &[Pt]) -> f64 {
    let mut sum = 0.0;
    for i in 1..points.len() {
        sum += (points[i].x - points[i - 1].x).abs() + (points[i].y - points[i - 1].y).abs();
    }
    sum
}

fn extent_of(points: &[Pt]) -> Rect {
    let mut r = Rect {
        left: f64::INFINITY,
        right: f64::NEG_INFINITY,
        top: f64::INFINITY,
        bottom: f64::NEG_INFINITY,
    };
    for p in points {
        r.left = jmin(r.left, p.x);
        r.right = jmax(r.right, p.x);
        r.top = jmin(r.top, p.y);
        r.bottom = jmax(r.bottom, p.y);
    }
    r
}

fn apart(a: &Rect, b: &Rect) -> bool {
    a.right < b.left || b.right < a.left || a.bottom < b.top || b.bottom < a.top
}

struct Round {
    points: Vec<Vec<Pt>>,
    segments: Vec<Vec<Seg>>,
    crossings: CrossingIndex,
    candidates: HashMap<usize, Rc<Vec<Cand>>>,
    conflicts: Option<TrackConflictIndex>,
}

struct Snapshot {
    count: i64,
    pairs: Vec<(usize, usize, i64)>,
    edge_set: HashSet<usize>,
    edges: Vec<usize>,
}

struct PairCand {
    path: Vec<Pt>,
    segments: Vec<Seg>,
    conflicts: Vec<usize>,
    crossings_with_others: i64,
    total_bends: usize,
    length: f64,
    shape: Option<RouteShape>,
}

struct Score {
    replacements: Vec<(usize, Vec<Pt>)>,
    crossings: i64,
    bends: f64,
    length: f64,
}

/// `resolveRenderedOrthogonalCrossings`.
pub(crate) fn resolve_rendered_orthogonal_crossings(
    edges: &mut [Edge],
    nodes: &[Node],
    map: &NodeMap,
) {
    let mut real_nodes: Vec<NodeInfo> = Vec::new();
    for &i in &map.order {
        let n = &nodes[i];
        if n.is_group || n.is_edge_label {
            continue;
        }
        let Some(rect) = rect_of_node(n) else {
            continue;
        };
        real_nodes.push(NodeInfo {
            id: n.id.clone(),
            cx: n.x.unwrap_or(0.0),
            cy: n.y.unwrap_or(0.0),
            rect,
        });
    }
    if real_nodes.is_empty() {
        return;
    }
    let infos: HashMap<String, NodeInfo> = real_nodes
        .iter()
        .map(|n| (n.id.clone(), n.clone()))
        .collect();
    let real_rects: Vec<RectEntry> = real_nodes
        .iter()
        .map(|n| RectEntry {
            id: n.id.clone(),
            rect: n.rect,
        })
        .collect();
    let fold = |f: &dyn Fn(&NodeInfo) -> f64, init: f64, op: fn(f64, f64) -> f64| {
        real_nodes.iter().fold(init, |m, n| op(m, f(n)))
    };
    let outside = Tracks {
        top: fold(&|n| n.rect.top, f64::INFINITY, jmin) - ANCHOR,
        bottom: fold(&|n| n.rect.bottom, f64::NEG_INFINITY, jmax) + ANCHOR,
        left: fold(&|n| n.rect.left, f64::INFINITY, jmin) - ANCHOR,
        right: fold(&|n| n.rect.right, f64::NEG_INFINITY, jmax) + ANCHOR,
    };
    let vis = visible(edges);
    let routed_before: HashMap<usize, Vec<Pt>> = vis
        .iter()
        .map(|&k| (k, dedupe(edges[k].pts(), EPS)))
        .collect();
    let node_hits = RectHitIndex::new(&real_rects, 2.0);
    let keys = RefCell::new(FixedKeys::default());

    // Side candidates, by the two boxes and the tracks (`sideCandidatesFor`).
    let mut side_cache: HashMap<Vec<u64>, Rc<Vec<Cand>>> = HashMap::new();
    let mut side_candidates = |src: &NodeInfo, dst: &NodeInfo, tracks: &Tracks| -> Rc<Vec<Cand>> {
        let mut key: Vec<u64> = Vec::with_capacity(16);
        for n in [src, dst] {
            key.extend(
                [
                    n.cx,
                    n.cy,
                    n.rect.left,
                    n.rect.top,
                    n.rect.right,
                    n.rect.bottom,
                ]
                .map(f64::to_bits),
            );
        }
        key.extend(tracks.key());
        side_cache
            .entry(key)
            .or_insert_with(|| {
                let mut out = Vec::new();
                for ss in RSIDES {
                    let sp = port_for_rect_side(src, ss);
                    for ds in RSIDES {
                        let dp = port_for_rect_side(dst, ds);
                        out.extend(
                            build_candidates_for_sides(sp, ss, dp, ds, tracks, &keys)
                                .into_iter()
                                .map(to_candidate),
                        );
                    }
                }
                Rc::new(out)
            })
            .clone()
    };

    let start_round = |edges: &[Edge]| -> Round {
        let n = edges.len();
        let mut points = vec![Vec::new(); n];
        let mut segments = vec![Vec::new(); n];
        for &k in &vis {
            points[k] = dedupe(edges[k].pts(), EPS);
            segments[k] = segs(&points[k]);
        }
        let crossings = CrossingIndex::new(vis.iter().flat_map(|&k| segments[k].iter()), EPS_LOCAL);
        Round {
            points,
            segments,
            crossings,
            candidates: HashMap::new(),
            conflicts: None,
        }
    };

    let mut candidates_for = |round: &mut Round, edges: &[Edge], edge: usize| -> Rc<Vec<Cand>> {
        if let Some(c) = round.candidates.get(&edge) {
            return c.clone();
        }
        let e = &edges[edge];
        let get = |id: &str| (!id.is_empty()).then(|| infos.get(id)).flatten();
        let c = match (get(&e.start), get(&e.end)) {
            (Some(s), Some(d)) => {
                let side = side_candidates(s, d, &outside);
                let mut all: Vec<Cand> = side
                    .iter()
                    .map(|c| Cand {
                        path: c.path.clone(),
                        rerouted: c.rerouted.clone(),
                        bends: c.bends,
                    })
                    .collect();
                all.extend(
                    terminal_preserving_candidates(e, &infos, &outside)
                        .into_iter()
                        .map(to_candidate),
                );
                Rc::new(all)
            }
            _ => Rc::new(Vec::new()),
        };
        round.candidates.insert(edge, c.clone());
        c
    };

    let conflicts_for = |round: &mut Round,
                         edge: usize,
                         path: &[Pt],
                         path_segments: &[Seg],
                         limit: usize|
     -> Vec<usize> {
        if round.conflicts.is_none() {
            let shapes: Vec<(usize, RouteShape)> = vis
                .iter()
                .map(|&k| (k, route_shape(&round.points[k], None).1))
                .collect();
            round.conflicts = Some(TrackConflictIndex::new(
                shapes.iter().map(|(k, s)| (*k, s)),
                0.5,
                MIN_SHARED,
                ROUTE_TOUCH_TOLERANCE,
            ));
        }
        let (_, shape) = route_shape(path, Some(Vec::new()));
        round.conflicts.as_ref().expect("built above").conflicts(
            &TrackPath {
                segments: path_segments,
                bends: &shape.bends,
                touch_segments: &shape.touch_segments,
            },
            Some(edge),
            limit,
        )
    };

    let path_hits_node = |edge: &Edge, path_segments: &[Seg]| -> bool {
        let ids = endpoint_ids(edge);
        let own: Vec<Rect> = ids
            .iter()
            .filter_map(|id| infos.get(*id).map(|n| n.rect))
            .collect();
        path_segments.iter().any(|s| {
            node_hits.hits(s.a, s.b, &ids)
                || own.iter().any(|r| segment_overlaps_rect(s.a, s.b, r, -1.0))
        })
    };

    let crossings_up_to = |round: &Round, edge: usize, segments: &[Seg], limit: i64| -> i64 {
        count_crossings_with_others_up_to(
            &round.crossings,
            segments,
            &round.segments[edge],
            EPS_LOCAL,
            limit,
        )
    };

    let snapshot = |round: &Round| -> Snapshot {
        let mut count = 0;
        let mut pairs = Vec::new();
        let mut edge_set = HashSet::new();
        let mut order = Vec::new();
        let extents: Vec<Rect> = vis.iter().map(|&k| extent_of(&round.points[k])).collect();
        for i in 0..vis.len() {
            let first = vis[i];
            for j in i + 1..vis.len() {
                if apart(&extents[i], &extents[j]) {
                    continue;
                }
                let second = vis[j];
                let c = count_flagged_segment_crossings(
                    &round.segments[first],
                    &round.segments[second],
                    EPS_LOCAL,
                );
                if c > 0 {
                    count += c;
                    pairs.push((first, second, c));
                    for e in [first, second] {
                        if edge_set.insert(e) {
                            order.push(e);
                        }
                    }
                }
            }
        }
        order.sort_unstable();
        Snapshot {
            count,
            pairs,
            edge_set,
            edges: order,
        }
    };

    let crossings_by_edge = |s: &Snapshot| -> HashMap<usize, i64> {
        let mut out = HashMap::new();
        for &(a, b, c) in &s.pairs {
            *out.entry(a).or_insert(0) += c;
            *out.entry(b).or_insert(0) += c;
        }
        out
    };

    for _ in 0..MAX_ITERATIONS {
        let mut round = start_round(edges);
        let current = snapshot(&round);
        let current_crossings = current.count;
        if current_crossings == 0 {
            break;
        }
        let by_edge = crossings_by_edge(&current);
        let mut best: Option<(usize, Vec<Pt>)> = None;
        let mut best_crossings = current_crossings as f64;
        let mut best_bends = f64::INFINITY;
        for &edge in &current.edges {
            let base = &round.points[edge];
            let (route_bends, route_length) = (count_bends(base, EPS_LOCAL), path_length(base));
            let settled = current_crossings - by_edge.get(&edge).copied().unwrap_or(0);
            let cands = candidates_for(&mut round, edges, edge);
            for c in cands.iter() {
                let cb = c.bends as f64;
                let allowed = (if cb < best_bends {
                    best_crossings
                } else {
                    best_crossings - 1.0
                }) - settled as f64;
                // The count, stopped past `allowed` (`crossingsIfBest`).
                let limit = if allowed >= i64::MAX as f64 {
                    i64::MAX
                } else {
                    allowed.floor() as i64
                };
                let with_others = crossings_up_to(&round, edge, &c.rerouted, limit);
                let crossings = if with_others as f64 > allowed {
                    f64::INFINITY
                } else {
                    (settled + with_others) as f64
                };
                let improves = crossings < current_crossings as f64
                    || (crossings == current_crossings as f64
                        && c.bends < route_bends
                        && path_length(&c.path) <= route_length + EPS_LOCAL);
                if !improves {
                    continue;
                }
                if crossings > best_crossings || (crossings == best_crossings && cb >= best_bends) {
                    continue;
                }
                let cs = segs(&c.path);
                if path_hits_node(&edges[edge], &cs)
                    || !conflicts_for(&mut round, edge, &c.path, &cs, 1).is_empty()
                {
                    continue;
                }
                best = Some((edge, c.path.clone()));
                best_crossings = crossings;
                best_bends = cb;
            }
        }
        if let Some((edge, path)) = best {
            edges[edge].points = Some(path);
            continue;
        }

        // `bestPairedReplacement`.
        let current_bends: f64 = vis
            .iter()
            .map(|&k| count_bends(&round.points[k], EPS) as f64)
            .sum();
        let current_length: f64 = vis
            .iter()
            .fold(0.0, |s, &k| s + path_length(&round.points[k]));
        let mut pair_counts: HashMap<(usize, usize), i64> = HashMap::new();
        for &(a, b, c) in &current.pairs {
            pair_counts.insert((a, b), c);
            pair_counts.insert((b, a), c);
        }
        let groups = pair_search_groups(&current, &vis, edges);
        let mut options: HashMap<usize, Vec<PairCand>> = HashMap::new();
        for group in &groups {
            for &edge in group {
                if options.contains_key(&edge) {
                    continue;
                }
                // `pairCandidatesFor`.
                let cands = candidates_for(&mut round, edges, edge);
                let mut seen = HashSet::new();
                let mut scored: Vec<(Vec<Pt>, Vec<Seg>, i64, i64, usize, usize, f64)> = Vec::new();
                for c in cands.iter() {
                    let p = simplify(dedupe(&c.path, EPS));
                    if path_hits_node(&edges[edge], &segs(&p)) {
                        continue;
                    }
                    if p.len() < 2 || !seen.insert(keys.borrow_mut().path(&p)) {
                        continue;
                    }
                    let cs = segs(&p);
                    let with_others = crossings_up_to(&round, edge, &cs, i64::MAX);
                    let crossings =
                        current.count - by_edge.get(&edge).copied().unwrap_or(0) + with_others;
                    if crossings > current.count {
                        continue;
                    }
                    let bends = count_bends(&p, EPS_LOCAL);
                    let total_bends = count_bends(&p, EPS);
                    let length = path_length(&p);
                    scored.push((p, cs, with_others, crossings, bends, total_bends, length));
                }
                js_sort(&mut scored, |a, b| {
                    let d = (a.3 - b.3) as f64;
                    let d = if d != 0.0 { d } else { a.4 as f64 - b.4 as f64 };
                    let d = if d != 0.0 && !d.is_nan() {
                        d
                    } else {
                        a.6 - b.6
                    };
                    d.partial_cmp(&0.0).unwrap_or(Ordering::Equal)
                });
                scored.truncate(MAX_PAIR_CANDIDATES_PER_EDGE);
                let mut list = Vec::with_capacity(scored.len());
                for (p, cs, with_others, _, _, total_bends, length) in scored {
                    let conflicts = conflicts_for(&mut round, edge, &p, &cs, 2);
                    list.push(PairCand {
                        path: p,
                        segments: cs,
                        conflicts,
                        crossings_with_others: with_others,
                        total_bends,
                        length,
                        shape: None,
                    });
                }
                if !list.is_empty() {
                    options.insert(edge, list);
                }
            }
        }
        let base_bends = |k: usize| count_bends(&round.points[k], EPS) as f64;
        let base_length = |k: usize| path_length(&round.points[k]);
        let mut best_pair = Score {
            replacements: Vec::new(),
            crossings: current.count,
            bends: current_bends,
            length: current_length,
        };
        let shape_of = |c: &mut PairCand| {
            if c.shape.is_none() {
                c.shape = Some(route_shape(&c.path, Some(c.segments.clone())).1);
            }
        };
        for group in &groups {
            let crossing_set: HashSet<usize> = group
                .iter()
                .copied()
                .filter(|e| current.edge_set.contains(e))
                .collect();
            let opts: Vec<usize> = group
                .iter()
                .copied()
                .filter(|e| options.contains_key(e))
                .collect();
            for i in 0..opts.len() {
                for j in i + 1..opts.len() {
                    let (fe, se) = (opts[i], opts[j]);
                    if !crossing_set.contains(&fe) && !crossing_set.contains(&se) {
                        continue;
                    }
                    // `bestScoreForOptionPair`.
                    let settled = current.count
                        - by_edge.get(&fe).copied().unwrap_or(0)
                        - by_edge.get(&se).copied().unwrap_or(0)
                        + pair_counts.get(&(fe, se)).copied().unwrap_or(0);
                    let remaining = |opts: &[PairCand], partner: usize| -> Vec<Option<i64>> {
                        let ps = &round.segments[partner];
                        opts.iter()
                            .map(|c| {
                                c.conflicts.iter().all(|&o| o == partner).then(|| {
                                    c.crossings_with_others
                                        - count_flagged_segment_crossings(
                                            &c.segments,
                                            ps,
                                            EPS_LOCAL,
                                        )
                                })
                            })
                            .collect()
                    };
                    let fr = remaining(&options[&fe], se);
                    let sr = remaining(&options[&se], fe);
                    let mut first = options.remove(&fe).expect("option exists");
                    let mut second = options.remove(&se).expect("option exists");
                    for (a, fc) in first.iter_mut().enumerate() {
                        let Some(fx) = fr[a] else { continue };
                        for (b, sc) in second.iter_mut().enumerate() {
                            let Some(sx) = sr[b] else { continue };
                            let floor = settled + fx + sx;
                            if floor >= current.count || floor > best_pair.crossings {
                                continue;
                            }
                            let crossings = floor
                                + count_flagged_segment_crossings(
                                    &fc.segments,
                                    &sc.segments,
                                    EPS_LOCAL,
                                );
                            if crossings >= current.count {
                                continue;
                            }
                            let bends = current_bends - base_bends(fe) - base_bends(se)
                                + fc.total_bends as f64
                                + sc.total_bends as f64;
                            let length = current_length - base_length(fe) - base_length(se)
                                + fc.length
                                + sc.length;
                            let better = crossings < best_pair.crossings
                                || (crossings == best_pair.crossings
                                    && (bends < best_pair.bends
                                        || (bends == best_pair.bends
                                            && length < best_pair.length)));
                            if !better {
                                continue;
                            }
                            let share = fc.segments.iter().any(|x| {
                                sc.segments
                                    .iter()
                                    .any(|y| same_axis_overlap(x, y, 0.5) >= MIN_SHARED)
                            }) || {
                                shape_of(fc);
                                shape_of(sc);
                                shapes_touch_at_bend(
                                    fc.shape.as_ref().expect("set above"),
                                    sc.shape.as_ref().expect("set above"),
                                    ROUTE_TOUCH_TOLERANCE,
                                )
                            };
                            if share {
                                continue;
                            }
                            best_pair = Score {
                                replacements: vec![(fe, fc.path.clone()), (se, sc.path.clone())],
                                crossings,
                                bends,
                                length,
                            };
                        }
                    }
                    options.insert(fe, first);
                    options.insert(se, second);
                }
            }
        }
        if best_pair.replacements.is_empty() {
            break;
        }
        for (edge, p) in best_pair.replacements {
            edges[edge].points = Some(p);
        }
    }

    // `keepSameLaneEdgesInside`.
    let lanes = LaneModel::new(&map.values(nodes));
    let mut round = start_round(edges);
    let mut round_is_current = true;
    for &edge in &vis {
        let Some(band) = shared_lane_band(&edges[edge], &lanes, nodes, map) else {
            continue;
        };
        if stays_inside_band(edges[edge].pts(), &band) {
            continue;
        }
        if !round_is_current {
            round = start_round(edges);
            round_is_current = true;
        }
        // `inLaneCandidatesFor`.
        let inside: Vec<&NodeInfo> = real_nodes
            .iter()
            .filter(|n| stays_inside_band(&[pt(n.cx, n.cy)], &band))
            .collect();
        let tracks = (!inside.is_empty()).then(|| Tracks {
            top: inside
                .iter()
                .fold(f64::INFINITY, |m, n| jmin(m, n.rect.top))
                - ANCHOR,
            bottom: inside
                .iter()
                .fold(f64::NEG_INFINITY, |m, n| jmax(m, n.rect.bottom))
                + ANCHOR,
            left: inside
                .iter()
                .fold(f64::INFINITY, |m, n| jmin(m, n.rect.left))
                - ANCHOR,
            right: inside
                .iter()
                .fold(f64::NEG_INFINITY, |m, n| jmax(m, n.rect.right))
                + ANCHOR,
        });
        let mut paths: Vec<Vec<Pt>> = candidates_for(&mut round, edges, edge)
            .iter()
            .map(|c| c.path.clone())
            .collect();
        if let Some(t) = &tracks {
            let e = &edges[edge];
            let get = |id: &str| (!id.is_empty()).then(|| infos.get(id)).flatten();
            if let (Some(s), Some(d)) = (get(&e.start), get(&e.end)) {
                for ss in RSIDES {
                    for ds in RSIDES {
                        paths.extend(build_candidates_for_sides(
                            port_for_rect_side(s, ss),
                            ss,
                            port_for_rect_side(d, ds),
                            ds,
                            t,
                            &keys,
                        ));
                    }
                }
                paths.extend(terminal_preserving_candidates(e, &infos, t));
            }
        }
        paths.push(routed_before.get(&edge).cloned().unwrap_or_default());
        let others: Vec<Vec<Pt>> = vis
            .iter()
            .filter(|&&o| o != edge)
            .map(|&o| round.points[o].clone())
            .collect();
        let ends = endpoint_ids(&edges[edge]);
        let end_rects: Vec<RectEntry> = real_rects
            .iter()
            .filter(|r| ends.contains(&r.id.as_str()))
            .cloned()
            .collect();
        let mut best: Option<(Vec<Pt>, (i64, usize, f64))> = None;
        for raw in paths {
            let path = simplify(dedupe(&raw, EPS));
            if path.len() < 2
                || !stays_inside_band(&path, &band)
                || !hops_stay_inside_band(&path, &others, &band, LINE_HOP_RADIUS)
            {
                continue;
            }
            let ps = segs(&path);
            if path_hits_node(&edges[edge], &ps)
                || ps
                    .iter()
                    .any(|s| segment_hits_any_rect(s.a, s.b, &end_rects, &[], 2.0))
                || !conflicts_for(&mut round, edge, &path, &ps, 1).is_empty()
            {
                continue;
            }
            // `bestInLaneCandidate`.
            let near_tips = vis.iter().any(|&o| {
                if o == edge {
                    return false;
                }
                let op = &round.points[o];
                let tips = [path.first(), path.last(), op.first(), op.last()];
                crossing_points_between(&path, op).iter().any(|c| {
                    tips.iter()
                        .flatten()
                        .any(|t| hypot(t.x - c.x, t.y - c.y) < TERMINAL_HOP_CLEARANCE)
                })
            });
            if near_tips {
                continue;
            }
            let score = (
                crossings_up_to(&round, edge, &segs(&path), i64::MAX),
                count_bends(&path, EPS_LOCAL),
                path_length(&path),
            );
            let take = match &best {
                None => true,
                Some((_, b)) => {
                    if score.0 != b.0 {
                        score.0 < b.0
                    } else if score.1 != b.1 {
                        score.1 < b.1
                    } else if score.2 != b.2 {
                        score.2 < b.2
                    } else {
                        false
                    }
                }
            };
            if take {
                best = Some((path, score));
            }
        }
        if let Some((p, _)) = best {
            edges[edge].points = Some(p);
            round_is_current = false;
        }
    }
}

/// `pairSearchGroups`: each crossing component plus the edges sharing its ends.
fn pair_search_groups(s: &Snapshot, vis: &[usize], edges: &[Edge]) -> Vec<Vec<usize>> {
    let mut neighbors: HashMap<usize, Vec<usize>> = HashMap::new();
    for &(a, b, _) in &s.pairs {
        // Each pair is listed once, so no neighbour repeats.
        neighbors.entry(a).or_default().push(b);
        neighbors.entry(b).or_default().push(a);
    }
    let mut groups = Vec::new();
    let mut seen = HashSet::new();
    for &edge in &s.edges {
        if !seen.insert(edge) {
            continue;
        }
        let mut queue = vec![edge];
        let mut component = Vec::new();
        while let Some(cur) = queue.pop() {
            component.push(cur);
            for &next in neighbors.get(&cur).map(Vec::as_slice).unwrap_or(&[]) {
                if seen.insert(next) {
                    queue.push(next);
                }
            }
        }
        component.sort_unstable();
        if component.len() < 2 {
            continue;
        }
        let set: HashSet<usize> = component.iter().copied().collect();
        let ids: HashSet<&str> = component
            .iter()
            .flat_map(|&e| endpoint_ids(&edges[e]))
            .collect();
        let mut group = component;
        for &e in vis {
            if !set.contains(&e) && endpoint_ids(&edges[e]).iter().any(|id| ids.contains(id)) {
                group.push(e);
            }
        }
        group.sort_unstable();
        groups.push(group);
    }
    groups
}
