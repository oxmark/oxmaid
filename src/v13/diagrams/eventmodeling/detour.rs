//! Relations between lanes that would meet a box other than their two, redrawn around it:
//! `src/layout/detour.ts` (D743). Vertical and horizontal pieces, a column clear of the lanes
//! between, jogs across a gap at either end where the column misses a box's edge; a fan's
//! diagonal where several relations enter one side of a target. Relations that clear every box
//! keep their segment, and so does one no detour fits.

use std::collections::HashMap;

use super::layout::{m, pt, BoxLayout, LaneLayout, Pt, Route};
use crate::v13::core::svg::escape::{js_max, js_min};
use crate::v13::shared::layout::graph::clip_segment;
use crate::v13::shared::layout::{points_box, Rect};

/// A relation as first routed: its boxes, how it runs, and its line.
pub(crate) struct FirstRoute {
    pub source: usize,
    pub target: usize,
    pub route: Route,
    pub points: Vec<Pt>,
}

type Span = (f64, f64);
type Segment = (Pt, Pt);

/// `segmentEnters`: the segment passes through `r` shrunk by `inset` for more than `min`.
fn segment_enters(p: Pt, q: Pt, r: &Rect, inset: f64, min: f64) -> bool {
    let inner = (
        r.x + inset,
        r.y + inset,
        r.x + r.width - inset,
        r.y + r.height - inset,
    );
    match clip_segment((p.x, p.y), (q.x - p.x, q.y - p.y), inner) {
        Some((a, b)) => b - a > min,
        None => false,
    }
}

/// `shareRun`: two segments on one line that overlap for more than a point.
fn share_run((a, b): Segment, (c, d): Segment, tol: f64) -> bool {
    let ux = b.x - a.x;
    let uy = b.y - a.y;
    let length = crate::fdlibm::hypot(ux, uy);
    if length <= tol {
        return false;
    }
    let off = |p: Pt| (ux * (p.y - a.y) - uy * (p.x - a.x)).abs() / length;
    if off(c) > tol || off(d) > tol {
        return false;
    }
    let along = |p: Pt| (ux * (p.x - a.x) + uy * (p.y - a.y)) / length;
    let lo = js_max(0.0, js_min(along(c), along(d)));
    let hi = js_min(length, js_max(along(c), along(d)));
    hi - lo > tol
}

/// A run across the gap below lane `gap`, `level` steps off the gap's middle.
#[derive(Clone, Copy)]
struct Run {
    gap: usize,
    level: i32,
    span: Span,
}

/// A vertical segment of a detour.
#[derive(Clone, Copy)]
struct Column {
    x: f64,
    span: Span,
}

#[derive(Default)]
struct Taken {
    runs: HashMap<(usize, i32), Vec<Run>>,
    columns: HashMap<i64, Vec<Column>>,
    ends: HashMap<usize, Vec<f64>>,
    /// By target side, each up or down relation's (by index) last segment, in first-set order.
    arrivals: HashMap<usize, Vec<(usize, Segment)>>,
}

struct Scene<'a> {
    boxes: &'a [BoxLayout],
    lanes: &'a [LaneLayout],
    rows: Vec<Vec<usize>>,
    bands: Vec<Span>,
    loops: HashMap<usize, Rect>,
    taken: Taken,
}

/// `detourRoutes`: each relation's line, its first route's or a detour.
pub(crate) fn detour_routes(
    routes: &[FirstRoute],
    boxes: &[BoxLayout],
    lanes: &[LaneLayout],
) -> Vec<Vec<Pt>> {
    let mut rows: Vec<Vec<usize>> = vec![Vec::new(); lanes.len()];
    let mut bands: Vec<Span> = vec![(f64::INFINITY, f64::NEG_INFINITY); lanes.len()];
    for (k, b) in boxes.iter().enumerate() {
        rows[b.lane].push(k);
        let band = &mut bands[b.lane];
        band.0 = js_min(band.0, b.rect.y);
        band.1 = js_max(band.1, b.rect.y + b.rect.height);
    }
    let mut loops = HashMap::new();
    for r in routes {
        if r.route == Route::SelfLoop {
            loops.insert(r.source, points_box(r.points.iter().map(|p| (p.x, p.y))));
        }
    }
    let mut scene = Scene {
        boxes,
        lanes,
        rows,
        bands,
        loops,
        taken: Taken::default(),
    };
    for r in routes {
        if let (Some(&a), Some(&b)) = (r.points.first(), r.points.last()) {
            add_end(&mut scene, r.source, a);
            add_end(&mut scene, r.target, b);
        }
    }
    let crosses = |r: &FirstRoute| matches!(r.route, Route::Up | Route::Down);
    for (i, r) in routes.iter().enumerate() {
        if crosses(r) {
            arrive(&mut scene, i, r, &r.points);
        }
    }
    routes
        .iter()
        .enumerate()
        .map(|(i, r)| {
            if crosses(r) && meets_another(&scene, r.source, r.target, r.points[0], r.points[1]) {
                reroute(&mut scene, i, r)
            } else {
                r.points.clone()
            }
        })
        .collect()
}

fn reroute(scene: &mut Scene<'_>, i: usize, r: &FirstRoute) -> Vec<Pt> {
    let fan = scene
        .taken
        .arrivals
        .get(&arrival_side(r))
        .is_some_and(|l| l.len() > 1);
    let points = if fan { fan_detour(scene, i, r) } else { None };
    let Some(points) = points.or_else(|| detour(scene, r)) else {
        return r.points.clone();
    };
    arrive(scene, i, r, &points);
    points
}

fn arrival_side(r: &FirstRoute) -> usize {
    2 * r.target + usize::from(r.route == Route::Up)
}

fn arrive(scene: &mut Scene<'_>, i: usize, r: &FirstRoute, points: &[Pt]) {
    let n = points.len();
    let seg = (points[n - 2], points[n - 1]);
    let list = scene.taken.arrivals.entry(arrival_side(r)).or_default();
    match list.iter_mut().find(|(k, _)| *k == i) {
        Some(e) => e.1 = seg,
        None => list.push((i, seg)),
    }
}

/// `fanDetour`: a step away from the source row, then straight to the shared tip.
fn fan_detour(scene: &mut Scene<'_>, i: usize, r: &FirstRoute) -> Option<Vec<Pt>> {
    let boxes = scene.boxes;
    let s = &boxes[r.source];
    let t = &boxes[r.target];
    if s.lane.abs_diff(t.lane) != 1 {
        return None;
    }
    let (from, to) = (r.points[0], r.points[1]);
    let dy = to.y - from.y;
    if dy.abs() <= m::DETOUR_CLEARANCE {
        return None;
    }
    let step = dy.signum() * m::DETOUR_CLEARANCE;
    let bend = pt(from.x, from.y + step);
    let points = vec![from, bend, to];
    if !verticals_free(scene, &points, &[from.x])
        || meets_another(scene, r.source, r.target, bend, to)
    {
        return None;
    }
    if let Some(list) = scene.taken.arrivals.get(&arrival_side(r)) {
        for &(other, seg) in list {
            if other != i && share_run((bend, to), seg, m::RELATION_GAP) {
                return None;
            }
        }
    }
    take(scene, r, &[], &points);
    Some(points)
}

/// `sideOf`: 0 on the top edge, 1 on the bottom.
fn side_of(b: &Rect, y: f64) -> Option<usize> {
    if y == b.y {
        Some(0)
    } else if y == b.y + b.height {
        Some(1)
    } else {
        None
    }
}

fn ends_at<'s>(scene: &'s Scene<'_>, k: usize, y: f64) -> Option<&'s Vec<f64>> {
    let side = side_of(&scene.boxes.get(k)?.rect, y)?;
    scene.taken.ends.get(&(2 * k + side))
}

fn ends_at_mut<'s>(scene: &'s mut Scene<'_>, k: usize, y: f64) -> Option<&'s mut Vec<f64>> {
    let side = side_of(&scene.boxes.get(k)?.rect, y)?;
    Some(scene.taken.ends.entry(2 * k + side).or_default())
}

fn add_end(scene: &mut Scene<'_>, k: usize, p: Pt) {
    if let Some(list) = ends_at_mut(scene, k, p.y) {
        list.push(p.x);
    }
}

/// `someInRow`: whether `test` holds for a box of `lane` reaching into the span widened by
/// `pad`, boxes tried in x order.
fn some_in_row(
    scene: &Scene<'_>,
    lane: usize,
    (lo, hi): Span,
    pad: f64,
    mut test: impl FnMut(usize) -> bool,
) -> bool {
    let Some(row) = scene.rows.get(lane) else {
        return false;
    };
    let right = |k: usize| {
        let b = &scene.boxes[k].rect;
        b.x + b.width + pad
    };
    let start = row.partition_point(|&k| right(k) < lo);
    for &k in &row[start..] {
        if scene.boxes[k].rect.x - pad > hi {
            return false;
        }
        if test(k) {
            return true;
        }
    }
    false
}

/// `meetsAnother`: the segment comes within `relationGap` of a box other than its two.
fn meets_another(scene: &Scene<'_>, source: usize, target: usize, p: Pt, q: Pt) -> bool {
    let (sl, tl) = (scene.boxes[source].lane, scene.boxes[target].lane);
    let gap = m::RELATION_GAP;
    for lane in sl.min(tl)..=sl.max(tl) {
        let (top, bottom) = scene.bands[lane];
        let Some(xs) = xs_within(p, q, (top - gap, bottom + gap)) else {
            continue;
        };
        let meets = |k: usize| {
            k != source && k != target && segment_enters(p, q, &scene.boxes[k].rect, -gap, 0.0)
        };
        if some_in_row(scene, lane, xs, gap, meets) {
            return true;
        }
    }
    false
}

/// `xsWithin`: the x the segment takes while its y is within `ys`.
fn xs_within(p: Pt, q: Pt, (lo, hi): Span) -> Option<Span> {
    let dy = q.y - p.y;
    if dy == 0.0 {
        return if p.y < lo || p.y > hi {
            None
        } else {
            Some((js_min(p.x, q.x), js_max(p.x, q.x)))
        };
    }
    let ta = js_max(0.0, js_min((lo - p.y) / dy, (hi - p.y) / dy));
    let tb = js_min(1.0, js_max((lo - p.y) / dy, (hi - p.y) / dy));
    if ta > tb {
        return None;
    }
    let xa = p.x + (q.x - p.x) * ta;
    let xb = p.x + (q.x - p.x) * tb;
    Some((js_min(xa, xb), js_max(xa, xb)))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Shape {
    Column,
    JogAtTarget,
    JogAtSource,
    Jogs,
}

const SHAPES: [Shape; 4] = [
    Shape::Column,
    Shape::JogAtTarget,
    Shape::JogAtSource,
    Shape::Jogs,
];

#[derive(Clone, Copy)]
struct Candidate {
    shape: Shape,
    x: f64,
    cost: f64,
}

/// `detour`: the detour with the fewest jogs and the shortest run across that fits.
fn detour(scene: &mut Scene<'_>, r: &FirstRoute) -> Option<Vec<Pt>> {
    let boxes = scene.boxes;
    let s = &boxes[r.source];
    let t = &boxes[r.target];
    let (from, to) = (r.points[0], r.points[1]);
    let ys = (js_min(from.y, to.y), js_max(from.y, to.y));
    let mut free = Vec::new();
    for reach in reach_of(&s.rect, &t.rect) {
        free.extend(free_spans(scene, s, t, reach, ys));
    }
    let list = candidates(&free, inner(&s.rect), inner(&t.rect), from.x, to.x);
    for c in list {
        if let Some(points) = place(scene, r, c) {
            return Some(points);
        }
    }
    None
}

/// `reachOf`: within `detourReach` of the source or of the target.
fn reach_of(s: &Rect, t: &Rect) -> Vec<Span> {
    let around = |b: &Rect| (b.x - m::DETOUR_REACH, b.x + b.width + m::DETOUR_REACH);
    let (u, v) = (around(s), around(t));
    let (a, b) = if v.0 < u.0 { (v, u) } else { (u, v) };
    if a.1 >= b.0 {
        vec![(a.0, js_max(a.1, b.1))]
    } else {
        vec![a, b]
    }
}

fn inner(b: &Rect) -> Span {
    (
        b.x + m::DETOUR_CLEARANCE,
        b.x + b.width - m::DETOUR_CLEARANCE,
    )
}

fn meet(a: Option<Span>, b: Span) -> Option<Span> {
    let a = a?;
    let lo = js_max(a.0, b.0);
    let hi = js_min(a.1, b.1);
    (lo <= hi).then_some((lo, hi))
}

fn clamp_to(v: f64, (lo, hi): Span) -> f64 {
    js_max(lo, js_min(hi, v))
}

/// `candidates`: for each free span, the best x of each shape there.
fn candidates(free: &[Span], source: Span, target: Span, from_x: f64, to_x: f64) -> Vec<Candidate> {
    let mid = (from_x + to_x) / 2.0;
    let mut out = Vec::new();
    for &span in free {
        for shape in SHAPES {
            let (within, aim) = match shape {
                Shape::Column => (meet(meet(Some(span), source), target), mid),
                Shape::JogAtTarget => (meet(Some(span), source), to_x),
                Shape::JogAtSource => (meet(Some(span), target), from_x),
                Shape::Jogs => (Some(span), mid),
            };
            let Some(within) = within else {
                continue;
            };
            let x = clamp_to(aim, within);
            out.push(Candidate {
                shape,
                x,
                cost: (x - from_x).abs() + (x - to_x).abs(),
            });
        }
    }
    let rank = |c: &Candidate| SHAPES.iter().position(|&s| s == c.shape).unwrap_or(0);
    out.sort_by(|a, b| {
        rank(a).cmp(&rank(b)).then(
            a.cost
                .partial_cmp(&b.cost)
                .unwrap_or(std::cmp::Ordering::Equal),
        )
    });
    out
}

/// `freeSpans`: the x of `reach` clear of the lanes between and of the columns taken.
fn free_spans(scene: &Scene<'_>, s: &BoxLayout, t: &BoxLayout, reach: Span, ys: Span) -> Vec<Span> {
    let mut blocked: Vec<Span> = Vec::new();
    let c = m::DETOUR_CLEARANCE;
    for lane in s.lane.min(t.lane) + 1..s.lane.max(t.lane) {
        some_in_row(scene, lane, reach, c, |k| {
            let r = &scene.boxes[k].rect;
            blocked.push((r.x - c, r.x + r.width + c));
            false
        });
        let l = &scene.lanes[lane].label;
        blocked.push((l.x - c, l.x + l.width + c));
    }
    let step = m::DETOUR_STEP;
    for col in columns_near(scene, (reach.0 - step, reach.1 + step)) {
        if col.span.0 < ys.1 && ys.0 < col.span.1 {
            blocked.push((col.x - step, col.x + step));
        }
    }
    complement(blocked, reach)
}

/// `complement`: the x of the span outside every blocked span.
fn complement(mut blocked: Vec<Span>, (from, to): Span) -> Vec<Span> {
    blocked.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut out = Vec::new();
    let mut x = from;
    for (a, b) in blocked {
        if a > x {
            out.push((x, js_min(a, to)));
        }
        x = js_max(x, b);
        if x > to {
            return out;
        }
    }
    out.push((x, to));
    out
}

fn cell_of(x: f64) -> i64 {
    (x / m::BOX_MIN_WIDTH).floor() as i64
}

/// `columnsNear`.
fn columns_near(scene: &Scene<'_>, (lo, hi): Span) -> Vec<Column> {
    let mut out = Vec::new();
    for c in cell_of(lo)..=cell_of(hi) {
        if let Some(list) = scene.taken.columns.get(&c) {
            out.extend_from_slice(list);
        }
    }
    out
}

/// `place`: the candidate's line, its runs placed and taken; none if a run or an end misfits.
fn place(scene: &mut Scene<'_>, r: &FirstRoute, c: Candidate) -> Option<Vec<Pt>> {
    let (boxes, lanes) = (scene.boxes, scene.lanes);
    let s = &boxes[r.source];
    let t = &boxes[r.target];
    let (from, to) = (r.points[0], r.points[1]);
    let start = if matches!(c.shape, Shape::Column | Shape::JogAtTarget) {
        c.x
    } else {
        toward(scene, r.source, from, c.x)
    };
    let end = if matches!(c.shape, Shape::Column | Shape::JogAtSource) {
        c.x
    } else {
        toward(scene, r.target, to, c.x)
    };
    if !end_fits(scene, r.source, from, start) || !end_fits(scene, r.target, to, end) {
        return None;
    }
    // `gapsOf`.
    let up = s.lane > t.lane;
    let (gap_source, gap_target) = if up {
        (s.lane - 1, t.lane)
    } else {
        (s.lane, t.lane.saturating_sub(1))
    };
    let middle = |k: usize| {
        let lane = &lanes[k].rect;
        lane.y + lane.height + m::LANE_GAP / 2.0
    };
    let away = if up { 1.0 } else { -1.0 };
    let mut runs: Vec<Run> = Vec::new();
    let mut points = vec![pt(start, from.y)];
    for (gap, a, b) in [(gap_source, start, c.x), (gap_target, c.x, end)] {
        if a == b {
            continue;
        }
        let run = free_run(scene, gap, (js_min(a, b), js_max(a, b)), &runs)?;
        runs.push(run);
        let y = middle(gap) + away * f64::from(run.level) * m::DETOUR_RUN_STEP;
        points.push(pt(a, y));
        points.push(pt(b, y));
    }
    points.push(pt(end, to.y));
    if !verticals_free(scene, &points, &[from.x, to.x]) {
        return None;
    }
    take(scene, r, &runs, &points);
    Some(points)
}

/// The line's vertical segments.
fn verticals(points: &[Pt]) -> Vec<Column> {
    points
        .windows(2)
        .filter(|w| w[0].x == w[1].x && w[0].y != w[1].y)
        .map(|w| Column {
            x: w[0].x,
            span: (js_min(w[0].y, w[1].y), js_max(w[0].y, w[1].y)),
        })
        .collect()
}

/// `verticalsFree`.
fn verticals_free(scene: &Scene<'_>, points: &[Pt], kept: &[f64]) -> bool {
    verticals(points).iter().all(|&Column { x, span }| {
        let beside = |c: &Column| {
            if kept.contains(&x) {
                c.x != x
            } else {
                (c.x - x).abs() >= m::DETOUR_STEP
            }
        };
        columns_near(scene, (x - m::DETOUR_STEP, x + m::DETOUR_STEP))
            .iter()
            .all(|c| beside(c) || c.span.1 <= span.0 || span.1 <= c.span.0)
    })
}

/// `LEVELS`: the middle, one away from the target, one toward it; those that keep
/// `detourRunMargin` from the lanes.
fn levels() -> impl Iterator<Item = i32> {
    [0, 1, -1].into_iter().filter(|&l: &i32| {
        f64::from(l.abs()) * m::DETOUR_RUN_STEP <= m::LANE_GAP / 2.0 - m::DETOUR_RUN_MARGIN
    })
}

/// `freeRun`.
fn free_run(scene: &Scene<'_>, gap: usize, span: Span, own: &[Run]) -> Option<Run> {
    let apart =
        |o: &Run| o.span.1 + m::DETOUR_STEP <= span.0 || span.1 + m::DETOUR_STEP <= o.span.0;
    for level in levels() {
        if own
            .iter()
            .any(|o| o.gap == gap && o.level == level && !apart(o))
        {
            continue;
        }
        let empty = Vec::new();
        let list = scene.taken.runs.get(&(gap, level)).unwrap_or(&empty);
        let i = first_run_after(list, span.0);
        let before = i.checked_sub(1).map(|j| &list[j]);
        let after = list.get(i);
        if before.is_none_or(apart) && after.is_none_or(apart) {
            return Some(Run { gap, level, span });
        }
    }
    None
}

fn first_run_after(list: &[Run], x: f64) -> usize {
    list.partition_point(|r| r.span.0 < x)
}

/// `toward`: where a jogging relation leaves or enters its box.
fn toward(scene: &Scene<'_>, k: usize, at: Pt, x: f64) -> f64 {
    let near = clamp_to(x, inner(&scene.boxes[k].rect));
    if end_fits(scene, k, at, near) {
        near
    } else {
        at.x
    }
}

fn in_loop(scene: &Scene<'_>, k: usize, y: f64, x: f64) -> bool {
    match scene.loops.get(&k) {
        Some(l) if y == l.y => x > l.x - m::DETOUR_STEP && x < l.x + l.width + m::DETOUR_STEP,
        _ => false,
    }
}

/// `endFits`: a moved end keeps `detourStep` from the other ends and any self loop.
fn end_fits(scene: &Scene<'_>, k: usize, was: Pt, x: f64) -> bool {
    if x == was.x {
        return true;
    }
    if in_loop(scene, k, was.y, x) {
        return false;
    }
    let mut own = false;
    for &o in ends_at(scene, k, was.y).map_or(&[][..], |v| v.as_slice()) {
        if !own && o == was.x {
            own = true;
            continue;
        }
        if (o - x).abs() < m::DETOUR_STEP {
            return false;
        }
    }
    true
}

/// `take`: records the runs, the vertical segments and the moved ends.
fn take(scene: &mut Scene<'_>, r: &FirstRoute, runs: &[Run], points: &[Pt]) {
    for &run in runs {
        let list = scene.taken.runs.entry((run.gap, run.level)).or_default();
        let at = first_run_after(list, run.span.0);
        list.insert(at, run);
    }
    for col in verticals(points) {
        scene
            .taken
            .columns
            .entry(cell_of(col.x))
            .or_default()
            .push(col);
    }
    move_end(scene, r.source, r.points[0], points[0]);
    move_end(scene, r.target, r.points[1], points[points.len() - 1]);
}

fn move_end(scene: &mut Scene<'_>, k: usize, was: Pt, now: Pt) {
    if let Some(list) = ends_at_mut(scene, k, was.y) {
        if let Some(i) = list.iter().position(|&x| x == was.x) {
            list[i] = now.x;
        }
    }
}
