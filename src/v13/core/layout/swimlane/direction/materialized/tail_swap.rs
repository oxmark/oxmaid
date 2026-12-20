//! `swapDestinationTerminalTailsToReduceCrossings` (`direction/materializedGeometry.ts`).

use super::super::super::{pt, Edge, Node, Pt};
use super::super::crossing_index::count_segment_crossings;
use super::super::geometry::{
    collect_node_rect_entries, count_bends, dedupe, is_horizontal, is_vertical, same_axis_overlap,
    segment_hits_any_rect, simplify, Seg, EPS,
};
use super::super::label_anchoring::NodeMap;
use super::{endpoint_ids, segs, visible, Routes, EPS_LOCAL, MIN_SHARED};

const BUFFER: f64 = 2.0;
const MAX_ITERATIONS: usize = 4;

fn shares_track(a: &Seg, b: &Seg) -> bool {
    same_axis_overlap(a, b, 0.5) >= MIN_SHARED
}

/// `swapDestinationTerminalTailsToReduceCrossings`.
pub(crate) fn swap_destination_terminal_tails_to_reduce_crossings(
    edges: &mut [Edge],
    nodes: &[Node],
    map: &NodeMap,
) {
    let (real, _) = collect_node_rect_entries(&map.values(nodes));
    let vis = visible(edges);
    let tail_for = |points: &[Pt]| -> Option<(Pt, Pt)> {
        let n = points.len();
        if n < 4 {
            return None;
        }
        let (s, t) = (points[n - 2], points[n - 1]);
        (is_horizontal(s, t, EPS_LOCAL) || is_vertical(s, t, EPS_LOCAL)).then_some((s, t))
    };
    let with_tail = |points: &[Pt], tail: (Pt, Pt)| -> Option<Vec<Pt>> {
        if points.len() < 3 {
            return None;
        }
        let (start, turn) = (points[0], points[1]);
        let connector = if is_horizontal(start, turn, EPS_LOCAL) {
            pt(turn.x, tail.0.y)
        } else if is_vertical(start, turn, EPS_LOCAL) {
            pt(tail.0.x, turn.y)
        } else {
            return None;
        };
        let c = simplify(dedupe(&[start, turn, connector, tail.0, tail.1], EPS));
        (segs(&c).len() + 1 == c.len()).then_some(c)
    };
    for iteration in 0..MAX_ITERATIONS {
        let _ = iteration;
        let round = Routes::new(edges, &vis);
        let current = round.total;
        if current == 0.0 {
            return;
        }
        let has_node_hit = |edge: usize, path: &[Pt]| -> bool {
            let e = &edges[edge];
            let ids = endpoint_ids(e);
            let s = segs(path);
            let destination: Vec<_> = real.iter().filter(|r| r.id == e.end).cloned().collect();
            s.iter().enumerate().any(|(i, seg)| {
                segment_hits_any_rect(seg.a, seg.b, &real, &ids, -BUFFER)
                    || (i + 1 < s.len()
                        && segment_hits_any_rect(seg.a, seg.b, &destination, &[], -BUFFER))
            })
        };
        let has_shared_track =
            |edge: usize, path: &[Pt], partner: usize, partner_path: &[Pt]| -> bool {
                let ps = segs(&dedupe(partner_path, EPS));
                segs(path).iter().any(|s| {
                    ps.iter().any(|o| shares_track(s, o))
                        || round.lines.same_axis_near(s, 1.0).any(|(owner, o)| {
                            *owner != edge && *owner != partner && shares_track(s, o)
                        })
                })
            };
        let among_others = |segments: &[Seg], pair: [usize; 2]| -> f64 {
            round.crossings.count(segments) as f64
                - pair
                    .iter()
                    .map(|&e| {
                        count_segment_crossings(segments, &round.segments[e], EPS_LOCAL) as f64
                    })
                    .sum::<f64>()
        };
        // `edgesByDestination`, in first-seen order.
        let mut groups: Vec<(&str, Vec<usize>)> = Vec::new();
        for &k in &vis {
            let dst = edges[k].end.as_str();
            if dst.is_empty() || !map.by_id.contains_key(dst) || round.points[k].len() < 4 {
                continue;
            }
            match groups.iter_mut().find(|g| g.0 == dst) {
                Some(g) => g.1.push(k),
                None => groups.push((dst, vec![k])),
            }
        }
        let mut best: Option<[(usize, Vec<Pt>); 2]> = None;
        let mut best_crossings = current;
        let mut best_bends = round.total_bends as f64;
        for (_, group) in &groups {
            for i in 0..group.len() {
                for j in i + 1..group.len() {
                    let (first, second) = (group[i], group[j]);
                    let (Some(ft), Some(st)) = (
                        tail_for(&round.points[first]),
                        tail_for(&round.points[second]),
                    ) else {
                        continue;
                    };
                    let (Some(fc), Some(sc)) = (
                        with_tail(&round.points[first], st),
                        with_tail(&round.points[second], ft),
                    ) else {
                        continue;
                    };
                    if has_node_hit(first, &fc)
                        || has_shared_track(first, &fc, second, &sc)
                        || has_node_hit(second, &sc)
                        || has_shared_track(second, &sc, first, &fc)
                    {
                        continue;
                    }
                    let fs = segs(&dedupe(&fc, EPS));
                    let ss = segs(&dedupe(&sc, EPS));
                    let pair = [first, second];
                    let kept = round.total
                        - (round.by_route[first] + round.by_route[second]) as f64
                        + count_segment_crossings(
                            &round.segments[first],
                            &round.segments[second],
                            EPS_LOCAL,
                        ) as f64;
                    let crossings = kept
                        + among_others(&fs, pair)
                        + among_others(&ss, pair)
                        + count_segment_crossings(&fs, &ss, EPS_LOCAL) as f64;
                    let bends = (round.total_bends as f64
                        - round.bends[first] as f64
                        - round.bends[second] as f64)
                        + count_bends(&dedupe(&fc, EPS), EPS) as f64
                        + count_bends(&dedupe(&sc, EPS), EPS) as f64;
                    if crossings >= current {
                        continue;
                    }
                    if crossings > best_crossings
                        || (crossings == best_crossings && bends >= best_bends)
                    {
                        continue;
                    }
                    best = Some([(first, fc), (second, sc)]);
                    best_crossings = crossings;
                    best_bends = bends;
                }
            }
        }
        let Some(best) = best else { return };
        for (k, p) in best {
            edges[k].points = Some(p);
        }
    }
}
