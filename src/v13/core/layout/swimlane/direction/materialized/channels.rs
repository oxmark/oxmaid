//! `reassignCrossingExternalRailChannels` (`direction/materializedGeometry.ts`).

use crate::grid::hash::{HashMap, HashSet};

use super::super::super::{jmax, jmin, num_key, Edge, Node, Pt, Rect};
use super::super::crossing_index::{count_segment_crossings, RectHitIndex, SegmentLineIndex};
use super::super::geometry::{
    collect_node_rect_entries, count_bends, dedupe, overlap_length, rect_of_node,
    same_axis_overlap, simplify, Seg, EPS,
};
use super::super::label_anchoring::NodeMap;
use super::{endpoint_ids, segs, visible, Routes, EPS_LOCAL, MIN_SHARED};

const BUFFER: f64 = 2.0;
const RAIL_CHANNEL_GAP: f64 = 12.0;
const MAX_ITERATIONS: usize = 4;
const MAX_EXHAUSTIVE_COMPONENT: usize = 6;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

#[derive(Clone, Copy)]
struct Rail {
    edge: usize,
    segment_index: usize,
    vertical: bool,
    side: Side,
    coord: f64,
    min: f64,
    max: f64,
}

struct Draft {
    points: Vec<Pt>,
    segments: Vec<Seg>,
    bends: usize,
    hits_rect: bool,
}

struct Context {
    rails: Vec<Rail>,
    edges: Vec<usize>,
    members: HashSet<usize>,
    rails_of: HashMap<usize, Vec<usize>>,
    /// Every draft made, `None` for a route that would not stay orthogonal.
    arena: Vec<Option<Draft>>,
    drafts: HashMap<(usize, Vec<u64>), usize>,
    kept: HashMap<usize, usize>,
    lines: SegmentLineIndex<usize>,
    sharing: HashMap<usize, HashSet<usize>>,
    sharing_pairs: f64,
    must_change: Vec<usize>,
    simplified: Vec<usize>,
    bends: f64,
}

fn shares_track(a: &Seg, b: &Seg) -> bool {
    same_axis_overlap(a, b, 0.5) >= MIN_SHARED
}

fn same_segments(a: &[Seg], b: &[Seg]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(s, o)| s.a.x == o.a.x && s.a.y == o.a.y && s.b.x == o.b.x && s.b.y == o.b.y)
}

fn interact(a: &Rail, b: &Rail) -> bool {
    a.edge != b.edge
        && a.vertical == b.vertical
        && a.side == b.side
        && overlap_length(a.min, a.max, b.min, b.max) >= MIN_SHARED
}

fn components(rails: &[Rail]) -> Vec<Vec<Rail>> {
    let mut out = Vec::new();
    let mut seen = vec![false; rails.len()];
    for r in 0..rails.len() {
        if seen[r] {
            continue;
        }
        let mut queue = vec![r];
        let mut component = Vec::new();
        seen[r] = true;
        while let Some(cur) = queue.pop() {
            component.push(rails[cur]);
            for next in 0..rails.len() {
                if !seen[next] && interact(&rails[cur], &rails[next]) {
                    seen[next] = true;
                    queue.push(next);
                }
            }
        }
        if component.len() > 1 {
            out.push(component);
        }
    }
    out
}

fn unique_coords(component: &[Rail]) -> Vec<f64> {
    let mut coords: Vec<f64> = Vec::new();
    for r in component {
        if !coords.iter().any(|c| (c - r.coord).abs() < EPS_LOCAL) {
            coords.push(r.coord);
        }
    }
    while coords.len() < component.len() {
        let min = coords.iter().fold(f64::INFINITY, |m, &c| jmin(m, c));
        let max = coords.iter().fold(f64::NEG_INFINITY, |m, &c| jmax(m, c));
        let gap = RAIL_CHANNEL_GAP * (component.len() - coords.len()) as f64;
        coords.push(match component[0].side {
            Side::Left | Side::Top => min - gap,
            _ => max + gap,
        });
    }
    coords
}

fn assignments(component: &[Rail]) -> Vec<Vec<f64>> {
    let current: Vec<f64> = component.iter().map(|r| r.coord).collect();
    let coords = unique_coords(component);
    let mut out = Vec::new();
    fn visit(
        coords: &[f64],
        current: &[f64],
        used: &mut [bool],
        next: &mut Vec<f64>,
        out: &mut Vec<Vec<f64>>,
    ) {
        if next.len() == current.len() {
            if next
                .iter()
                .zip(current)
                .any(|(c, k)| (c - k).abs() >= EPS_LOCAL)
            {
                out.push(next.clone());
            }
            return;
        }
        for i in 0..coords.len() {
            if used[i] {
                continue;
            }
            used[i] = true;
            next.push(coords[i]);
            visit(coords, current, used, next, out);
            next.pop();
            used[i] = false;
        }
    }
    let mut used = vec![false; coords.len()];
    visit(&coords, &current, &mut used, &mut Vec::new(), &mut out);
    out
}

/// `reassignCrossingExternalRailChannels`.
pub(crate) fn reassign_crossing_external_rail_channels(
    edges: &mut [Edge],
    nodes: &[Node],
    map: &NodeMap,
) {
    let (real, labels) = collect_node_rect_entries(&map.values(nodes));
    let vis = visible(edges);
    let node_hits = RectHitIndex::new(&real, BUFFER);
    let label_hits = RectHitIndex::new(&labels, BUFFER);
    let rect_of = |id: &str| {
        (!id.is_empty())
            .then(|| map.get(nodes, id).and_then(rect_of_node))
            .flatten()
    };

    for _ in 0..MAX_ITERATIONS {
        let round = Routes::new(edges, &vis);
        let current = round.total;
        if current == 0.0 {
            return;
        }
        let end_rects: HashMap<usize, (Rect, Rect)> = vis
            .iter()
            .filter_map(|&k| Some((k, (rect_of(&edges[k].start)?, rect_of(&edges[k].end)?))))
            .collect();

        // `collectExternalRails`.
        let mut rails = Vec::new();
        for &k in &vis {
            let n = round.points[k].len();
            for s in &round.segments[k] {
                if s.index == 0 || s.index + 2 >= n {
                    continue;
                }
                let Some(&(src, dst)) = end_rects.get(&k) else {
                    continue;
                };
                let rail = if s.vertical {
                    let coord = s.a.x;
                    let side = if coord < jmin(src.left, dst.left) - EPS_LOCAL {
                        Side::Left
                    } else if coord > jmax(src.right, dst.right) + EPS_LOCAL {
                        Side::Right
                    } else {
                        continue;
                    };
                    Rail {
                        edge: k,
                        segment_index: s.index,
                        vertical: true,
                        side,
                        coord,
                        min: jmin(s.a.y, s.b.y),
                        max: jmax(s.a.y, s.b.y),
                    }
                } else if s.horizontal {
                    let coord = s.a.y;
                    let side = if coord < jmin(src.top, dst.top) - EPS_LOCAL {
                        Side::Top
                    } else if coord > jmax(src.bottom, dst.bottom) + EPS_LOCAL {
                        Side::Bottom
                    } else {
                        continue;
                    };
                    Rail {
                        edge: k,
                        segment_index: s.index,
                        vertical: false,
                        side,
                        coord,
                        min: jmin(s.a.x, s.b.x),
                        max: jmax(s.a.x, s.b.x),
                    }
                } else {
                    continue;
                };
                rails.push(rail);
            }
        }

        let draft_for =
            |ctx: &mut Context, edge: usize, coord_at: &dyn Fn(usize) -> f64| -> usize {
                let places = ctx.rails_of.get(&edge).cloned().unwrap_or_default();
                let key: Vec<u64> = places.iter().map(|&p| num_key(coord_at(p))).collect();
                if let Some(&d) = ctx.drafts.get(&(edge, key.clone())) {
                    return d;
                }
                let mut points = round.points[edge].clone();
                for &place in &places {
                    let rail = ctx.rails[place];
                    let c = coord_at(place);
                    if rail.vertical {
                        points[rail.segment_index].x = c;
                        points[rail.segment_index + 1].x = c;
                    } else {
                        points[rail.segment_index].y = c;
                        points[rail.segment_index + 1].y = c;
                    }
                }
                let simplified = simplify(dedupe(&points, EPS));
                let raw = segs(&simplified);
                let draft = (raw.len() + 1 == simplified.len()).then(|| {
                    let ids = endpoint_ids(&edges[edge]);
                    let deduped = dedupe(&simplified, EPS);
                    Draft {
                        segments: segs(&deduped),
                        bends: count_bends(&deduped, EPS),
                        hits_rect: raw.iter().any(|s| {
                            node_hits.hits(s.a, s.b, &ids) || label_hits.hits(s.a, s.b, &[])
                        }),
                        points: simplified,
                    }
                });
                ctx.arena.push(draft);
                let d = ctx.arena.len() - 1;
                ctx.drafts.insert((edge, key), d);
                d
            };

        let context_for = |rails: Vec<Rail>| -> Context {
            let mut rails_of: HashMap<usize, Vec<usize>> = HashMap::default();
            let mut members_list = Vec::new();
            for (place, r) in rails.iter().enumerate() {
                rails_of
                    .entry(r.edge)
                    .or_insert_with(|| {
                        members_list.push(r.edge);
                        Vec::new()
                    })
                    .push(place);
            }
            let mut ctx = Context {
                members: members_list.iter().copied().collect(),
                edges: members_list.clone(),
                rails,
                rails_of,
                arena: Vec::new(),
                drafts: HashMap::default(),
                kept: HashMap::default(),
                lines: SegmentLineIndex::new(std::iter::empty()),
                sharing: HashMap::default(),
                sharing_pairs: 0.0,
                must_change: Vec::new(),
                simplified: Vec::new(),
                bends: round.total_bends as f64,
            };
            for &edge in &members_list {
                let coords: Vec<f64> = ctx.rails.iter().map(|r| r.coord).collect();
                let kept = draft_for(&mut ctx, edge, &|p| coords[p]);
                ctx.kept.insert(edge, kept);
                let d = ctx.arena[kept].as_ref();
                ctx.bends += d.map_or(0, |d| d.bends) as f64 - round.bends[edge] as f64;
                if d.is_none_or(|d| d.hits_rect) {
                    ctx.must_change.push(edge);
                }
                if d.is_some_and(|d| !same_segments(&d.segments, &round.segments[edge])) {
                    ctx.simplified.push(edge);
                }
            }
            let kept_segments = |ctx: &Context, edge: usize| -> Vec<Seg> {
                ctx.arena[ctx.kept[&edge]]
                    .as_ref()
                    .map(|d| d.segments.clone())
                    .unwrap_or_default()
            };
            let mut entries = Vec::new();
            for &edge in &members_list {
                for s in kept_segments(&ctx, edge) {
                    entries.push((edge, s));
                }
            }
            ctx.lines = SegmentLineIndex::new(entries);
            let (mut outside, mut inside) = (0usize, 0usize);
            for &edge in &members_list {
                let mut sharing = HashSet::default();
                let ks = kept_segments(&ctx, edge);
                for s in &ks {
                    for (owner, o) in round.lines.same_axis_near(s, 1.0) {
                        if !ctx.members.contains(owner) && shares_track(s, o) {
                            sharing.insert(*owner);
                        }
                    }
                }
                outside += sharing.len();
                for s in &ks {
                    for (owner, o) in ctx.lines.same_axis_near(s, 1.0) {
                        if *owner != edge && shares_track(s, o) {
                            sharing.insert(*owner);
                        }
                    }
                }
                inside += sharing.len();
                ctx.sharing.insert(edge, sharing);
            }
            ctx.sharing_pairs = outside as f64 + (inside as f64 - outside as f64) / 2.0;
            ctx
        };

        let is_safe = |ctx: &Context, changed: &[(usize, usize)]| -> bool {
            if ctx
                .must_change
                .iter()
                .any(|e| !changed.iter().any(|c| c.0 == *e))
            {
                return false;
            }
            let draft = |d: usize| ctx.arena[d].as_ref().expect("changed drafts exist");
            if changed.iter().any(|&(_, d)| draft(d).hits_rect) {
                return false;
            }
            let mut covered = 0i64;
            for (index, &(edge, _)) in changed.iter().enumerate() {
                let sharing = ctx.sharing.get(&edge);
                covered += sharing.map_or(0, |s| s.len()) as i64;
                for earlier in &changed[..index] {
                    if sharing.is_some_and(|s| s.contains(&earlier.0)) {
                        covered -= 1;
                    }
                }
            }
            if covered as f64 != ctx.sharing_pairs {
                return false;
            }
            for (index, &(_, d)) in changed.iter().enumerate() {
                for s in &draft(d).segments {
                    if round
                        .lines
                        .same_axis_near(s, 1.0)
                        .any(|(owner, o)| !ctx.members.contains(owner) && shares_track(s, o))
                    {
                        return false;
                    }
                    if ctx.lines.same_axis_near(s, 1.0).any(|(owner, o)| {
                        !changed.iter().any(|c| c.0 == *owner) && shares_track(s, o)
                    }) {
                        return false;
                    }
                    for later in &changed[index + 1..] {
                        if draft(later.1).segments.iter().any(|o| shares_track(s, o)) {
                            return false;
                        }
                    }
                }
            }
            true
        };

        let crossing_count_with = |ctx: &Context, changed: &[(usize, usize)]| -> f64 {
            let mut state: Vec<(usize, &[Seg])> = Vec::new();
            for &edge in &ctx.simplified {
                if !changed.iter().any(|c| c.0 == edge) {
                    let d = ctx.arena[ctx.kept[&edge]]
                        .as_ref()
                        .expect("simplified drafts exist");
                    state.push((edge, &d.segments));
                }
            }
            for &(edge, d) in changed {
                state.push((
                    edge,
                    &ctx.arena[d]
                        .as_ref()
                        .expect("changed drafts exist")
                        .segments,
                ));
            }
            let count = |a: &[Seg], b: &[Seg]| count_segment_crossings(a, b, EPS_LOCAL) as f64;
            let mut total = round.total;
            for (index, &(edge, segments)) in state.iter().enumerate() {
                let cur = &round.segments[edge];
                total += round.crossings.count(segments) as f64 - round.by_route[edge] as f64;
                for (other_index, &(other, other_segments)) in state.iter().enumerate() {
                    let other_cur = &round.segments[other];
                    total -= count(segments, other_cur);
                    if other_index > index {
                        total += count(cur, other_cur) + count(segments, other_segments);
                    }
                }
            }
            total
        };

        let mut contexts: Vec<Context> = Vec::new();
        let mut best: Option<(usize, Vec<(usize, usize)>)> = None;
        let mut best_crossings = current;
        let mut best_bends = round.total_bends as f64;
        let mut best_displacement = f64::INFINITY;

        let mut consider =
            |contexts: &mut Vec<Context>,
             ci: usize,
             among: &[usize],
             coord_at: &dyn Fn(usize) -> f64,
             displacement: &dyn Fn() -> f64,
             best: &mut Option<(usize, Vec<(usize, usize)>)>| {
                let ctx = &mut contexts[ci];
                let mut changed = Vec::new();
                for &edge in among {
                    let d = draft_for(ctx, edge, coord_at);
                    if ctx.arena[d].is_none() {
                        return;
                    }
                    if Some(&d) != ctx.kept.get(&edge) {
                        changed.push((edge, d));
                    }
                }
                let ctx = &contexts[ci];
                if !is_safe(ctx, &changed) {
                    return;
                }
                let crossings = crossing_count_with(ctx, &changed);
                if crossings >= current {
                    return;
                }
                let mut bends = ctx.bends;
                for &(edge, d) in &changed {
                    let kept_bends = ctx
                        .kept
                        .get(&edge)
                        .and_then(|&k| ctx.arena[k].as_ref())
                        .map_or(0, |k| k.bends);
                    bends +=
                        ctx.arena[d].as_ref().map_or(0, |d| d.bends) as f64 - kept_bends as f64;
                }
                let disp = displacement();
                if crossings > best_crossings
                    || (crossings == best_crossings
                        && (bends > best_bends
                            || (bends == best_bends && disp >= best_displacement)))
                {
                    return;
                }
                *best = Some((ci, changed));
                best_crossings = crossings;
                best_bends = bends;
                best_displacement = disp;
            };

        for component in components(&rails) {
            contexts.push(context_for(component.clone()));
            let ci = contexts.len() - 1;
            let among = contexts[ci].edges.clone();
            if component.len() <= MAX_EXHAUSTIVE_COMPONENT {
                for assignment in assignments(&component) {
                    let disp = || {
                        component
                            .iter()
                            .enumerate()
                            .fold(0.0, |sum, (i, r)| sum + (assignment[i] - r.coord).abs())
                    };
                    consider(
                        &mut contexts,
                        ci,
                        &among,
                        &|p| assignment[p],
                        &disp,
                        &mut best,
                    );
                }
                continue;
            }
            for i in 0..component.len() {
                for j in i + 1..component.len() {
                    let (first, second) = (component[i], component[j]);
                    let coord_at = |p: usize| {
                        if p == i {
                            second.coord
                        } else if p == j {
                            first.coord
                        } else {
                            component[p].coord
                        }
                    };
                    let among: Vec<usize> = if first.edge == second.edge {
                        vec![first.edge]
                    } else {
                        vec![first.edge, second.edge]
                    };
                    let disp = || {
                        0.0 + (second.coord - first.coord).abs()
                            + (first.coord - second.coord).abs()
                    };
                    consider(&mut contexts, ci, &among, &coord_at, &disp, &mut best);
                }
            }
        }
        let Some((ci, changed)) = best else { return };
        let ctx = &contexts[ci];
        let updates: Vec<(usize, Vec<Pt>)> = ctx
            .edges
            .iter()
            .filter_map(|&edge| {
                let d = changed
                    .iter()
                    .find(|c| c.0 == edge)
                    .map(|c| c.1)
                    .or_else(|| ctx.kept.get(&edge).copied())?;
                ctx.arena[d].as_ref().map(|d| (edge, d.points.clone()))
            })
            .collect();
        drop(contexts);
        for (edge, p) in updates {
            edges[edge].points = Some(p);
        }
    }
}
