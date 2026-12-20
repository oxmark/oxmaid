//! `direction/sharedTrackNudging.ts`: moves an interior segment off a track it
//! shares with another edge.

use crate::grid::hash::HashMap;

use super::super::{pt, Edge, Node, Pt, Rect};
use super::crossing_index::{
    count_segment_crossings, CrossingIndex, RectHitIndex, SegmentLineIndex,
};
use super::geometry::{
    collect_node_rect_entries, dedupe, overlap_length, rect_of_node, segments_of, Seg, EPS,
};
use super::label_anchoring::NodeMap;

const MIN_SHARED: f64 = 8.0;
const TRACK_SHIFT: f64 = 7.0;
const MIN_TRACK_GAP: f64 = TRACK_SHIFT;
const SOURCE_DETOUR_STUB: f64 = 20.0;
const BUFFER: f64 = 2.0;
const MAX_ITERATIONS: usize = 12;
const SHIFTS: [f64; 6] = [
    -TRACK_SHIFT,
    TRACK_SHIFT,
    -2.0 * TRACK_SHIFT,
    2.0 * TRACK_SHIFT,
    -3.0 * TRACK_SHIFT,
    3.0 * TRACK_SHIFT,
];

#[derive(Clone, Copy)]
struct ESeg {
    s: Seg,
    edge: usize,
    interior: bool,
}

fn segments_for(edge: usize, points: &[Pt]) -> Vec<ESeg> {
    let n = points.len();
    segments_of(points, EPS)
        .into_iter()
        .map(|s| ESeg {
            s,
            edge,
            interior: s.index >= 1 && s.index + 3 <= n,
        })
        .collect()
}

fn crowded(a: &Seg, b: &Seg) -> bool {
    if a.horizontal && b.horizontal {
        return overlap_length(a.a.x, a.b.x, b.a.x, b.b.x) >= MIN_SHARED
            && (a.a.y - b.a.y).abs() < MIN_TRACK_GAP;
    }
    if a.vertical && b.vertical {
        return overlap_length(a.a.y, a.b.y, b.a.y, b.b.y) >= MIN_SHARED
            && (a.a.x - b.a.x).abs() < MIN_TRACK_GAP;
    }
    false
}

struct Round {
    segments: Vec<ESeg>,
    by_edge: HashMap<usize, Vec<Seg>>,
    lines: SegmentLineIndex<usize>,
    crossings: CrossingIndex,
    fixes: HashMap<usize, Option<Vec<Pt>>>,
}

fn non_empty(id: &str) -> Option<&str> {
    (!id.is_empty()).then_some(id)
}

/// `nudgeSharedInteriorSubpaths`.
pub(crate) fn nudge_shared_interior_subpaths(edges: &mut [Edge], nodes: &[Node], map: &NodeMap) {
    let (real, labels) = collect_node_rect_entries(&map.values(nodes));
    let node_hits = RectHitIndex::new(&real, BUFFER);
    let label_hits = RectHitIndex::new(&labels, BUFFER);

    let candidate_is_safe =
        |round: &Round, edges: &[Edge], edge: usize, candidate: &[Pt]| -> bool {
            let e = &edges[edge];
            let segs = segments_for(edge, candidate);
            if segs.len() + 1 != candidate.len() {
                return false;
            }
            let endpoint_ids: Vec<&str> = [non_empty(&e.start), non_empty(&e.end)]
                .into_iter()
                .flatten()
                .collect();
            let own_labels: Vec<&str> = e.label_node_id.as_deref().into_iter().collect();
            for s in &segs {
                if node_hits.hits(s.s.a, s.s.b, &endpoint_ids)
                    || label_hits.hits(s.s.a, s.s.b, &own_labels)
                {
                    return false;
                }
            }
            for s in &segs {
                for (owner, _) in round.lines.same_axis_near(&s.s, MIN_TRACK_GAP + 1.0) {
                    let other = &round.segments[*owner];
                    if other.edge != edge && crowded(&s.s, &other.s) {
                        return false;
                    }
                }
            }
            let plain: Vec<Seg> = segs.iter().map(|s| s.s).collect();
            let own = round.by_edge.get(&edge).map(Vec::as_slice).unwrap_or(&[]);
            round.crossings.count(&plain) == count_segment_crossings(&plain, own, EPS)
        };

    let shifted_candidate = |edges: &[Edge], seg: &ESeg, shift: f64| -> Option<Vec<Pt>> {
        let mut c = dedupe(edges[seg.edge].pts(), EPS);
        let i = seg.s.index;
        if c.len() < 4 || i + 1 >= c.len() {
            return None;
        }
        if seg.s.horizontal {
            c[i].y += shift;
            c[i + 1].y += shift;
        } else if seg.s.vertical {
            c[i].x += shift;
            c[i + 1].x += shift;
        } else {
            return None;
        }
        (segments_for(seg.edge, &c).len() + 1 == c.len()).then_some(c)
    };

    let center = |n: &Node, r: &Rect| {
        pt(
            n.x.unwrap_or((r.left + r.right) / 2.0),
            n.y.unwrap_or((r.top + r.bottom) / 2.0),
        )
    };

    let source_detour_candidate = |edges: &[Edge], seg: &ESeg, shift: f64| -> Option<Vec<Pt>> {
        let e = &edges[seg.edge];
        let points = dedupe(e.pts(), EPS);
        if points.len() != 4 || seg.s.index != 1 {
            return None;
        }
        let sn = non_empty(&e.start).and_then(|id| map.get(nodes, id))?;
        let tn = non_empty(&e.end).and_then(|id| map.get(nodes, id))?;
        let sr = rect_of_node(sn)?;
        let tr = rect_of_node(tn)?;
        let tail = &points[seg.s.index + 2..];
        if tail.is_empty() {
            return None;
        }
        let sc = center(sn, &sr);
        let tc = center(tn, &tr);
        let s = &seg.s;
        let mut out;
        if s.vertical {
            let below = tc.y >= sc.y;
            let port = if below { sr.bottom } else { sr.top };
            let stub = port
                + if below {
                    SOURCE_DETOUR_STUB
                } else {
                    -SOURCE_DETOUR_STUB
                };
            if (below && s.b.y <= stub + EPS) || (!below && s.b.y >= stub - EPS) {
                return None;
            }
            let rail = s.a.x + shift;
            out = vec![
                pt(sc.x, port),
                pt(sc.x, stub),
                pt(rail, stub),
                pt(rail, s.b.y),
            ];
        } else if s.horizontal {
            let right = tc.x >= sc.x;
            let port = if right { sr.right } else { sr.left };
            let stub = port
                + if right {
                    SOURCE_DETOUR_STUB
                } else {
                    -SOURCE_DETOUR_STUB
                };
            if (right && s.b.x <= stub + EPS) || (!right && s.b.x >= stub - EPS) {
                return None;
            }
            let rail = s.a.y + shift;
            out = vec![
                pt(port, sc.y),
                pt(stub, sc.y),
                pt(stub, rail),
                pt(s.b.x, rail),
            ];
        } else {
            return None;
        }
        out.extend_from_slice(tail);
        Some(dedupe(&out, EPS))
    };

    for _ in 0..MAX_ITERATIONS {
        let mut segments = Vec::new();
        for (k, e) in edges.iter().enumerate() {
            if e.is_layout_only {
                continue;
            }
            let p = e.pts();
            if p.len() < 2 {
                continue;
            }
            segments.extend(segments_for(k, &dedupe(p, EPS)));
        }
        let mut by_edge: HashMap<usize, Vec<Seg>> = HashMap::default();
        for s in &segments {
            by_edge.entry(s.edge).or_default().push(s.s);
        }
        let mut round = Round {
            lines: SegmentLineIndex::new(segments.iter().enumerate().map(|(i, s)| (i, s.s))),
            crossings: CrossingIndex::new(segments.iter().map(|s| &s.s), EPS),
            by_edge,
            segments,
            fixes: HashMap::default(),
        };
        let mut applied: Option<(usize, Vec<Pt>)> = None;
        'outer: for i in 0..round.segments.len() {
            let first = round.segments[i];
            let mut after: Vec<usize> = round
                .lines
                .same_axis_near(&first.s, MIN_TRACK_GAP + 1.0)
                .map(|(o, _)| *o)
                .filter(|&o| {
                    o > i
                        && round.segments[o].edge != first.edge
                        && crowded(&first.s, &round.segments[o].s)
                })
                .collect();
            after.sort_unstable();
            for second in after {
                for pos in [i, second] {
                    let seg = round.segments[pos];
                    if !seg.interior {
                        continue;
                    }
                    let fix = match round.fixes.get(&pos) {
                        Some(f) => f.clone(),
                        None => {
                            let mut fix = None;
                            for &shift in &SHIFTS {
                                if let Some(direct) = shifted_candidate(edges, &seg, shift) {
                                    if candidate_is_safe(&round, edges, seg.edge, &direct) {
                                        fix = Some(direct);
                                        break;
                                    }
                                }
                                if let Some(detoured) = source_detour_candidate(edges, &seg, shift)
                                {
                                    if candidate_is_safe(&round, edges, seg.edge, &detoured) {
                                        fix = Some(detoured);
                                        break;
                                    }
                                }
                            }
                            round.fixes.insert(pos, fix.clone());
                            fix
                        }
                    };
                    if let Some(fix) = fix {
                        applied = Some((seg.edge, fix));
                        break 'outer;
                    }
                }
            }
        }
        match applied {
            Some((edge, fix)) => edges[edge].points = Some(fix),
            None => return,
        }
    }
}
