//! Ports `packages/layout-elk/src/straighten.ts` (Mermaid 13.0.0): `straightenEdges` (D174),
//! v12 develop's post-pass that drops the small port-to-channel step at an edge's ends, and the
//! small boxes moved onto their lone ends (D722). Pure point maths over ELK's routes.

use std::collections::HashMap;

use super::geometry::{side_of, Rect};
use crate::fdlibm::hypot;
use crate::v13::core::layout::types::{Point as P, Side};
use crate::v13::core::svg::escape::{js_max, js_min};

/// `TERMINAL_JOG_MAX`.
const TERMINAL_JOG_MAX: f64 = 16.0;
/// `TERMINAL_RUN_MAX`.
const TERMINAL_RUN_MAX: f64 = 30.0;
/// `JOG_EPS`.
const JOG_EPS: f64 = 0.01;

/// The axis of an axis-aligned segment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Axis {
    H,
    V,
}

/// `axisOf`: `h`, `v`, or `None` when diagonal.
pub(crate) fn axis_of(a: P, b: P) -> Option<Axis> {
    let dx = (b.x - a.x).abs();
    let dy = (b.y - a.y).abs();
    if dx > JOG_EPS && dy <= JOG_EPS {
        return Some(Axis::H);
    }
    if dy > JOG_EPS && dx <= JOG_EPS {
        return Some(Axis::V);
    }
    None
}

/// JavaScript's `Math.sign` compared for equality (NaN never equal).
fn same_sign(a: f64, b: f64) -> bool {
    let s = |v: f64| {
        if v > 0.0 {
            1.0
        } else if v < 0.0 {
            -1.0
        } else {
            v
        }
    };
    s(a) == s(b)
}

/// A segment, `a` to `b`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Seg {
    pub a: P,
    pub b: P,
}

/// `StraightenedRun`: a run the pass moved, before and after.
#[derive(Clone, Copy, Debug)]
pub(crate) struct StraightenedRun {
    pub old: Seg,
    pub new: Seg,
}

/// `TerminalEdit`.
struct TerminalEdit {
    before: Vec<P>,
    after: Vec<P>,
}

/// `straightenFront`.
fn straighten_front(pts: &[P]) -> Option<(Vec<P>, StraightenedRun, TerminalEdit)> {
    if pts.len() < 5 {
        return None;
    }
    let (p0, p1, p2, p3) = (pts[0], pts[1], pts[2], pts[3]);
    let axis = axis_of(p0, p1)?;
    let cross = if axis == Axis::H { Axis::V } else { Axis::H };
    if axis_of(p2, p3) != Some(axis) || axis_of(p1, p2) != Some(cross) {
        return None;
    }
    if hypot(p1.x - p0.x, p1.y - p0.y) > TERMINAL_RUN_MAX {
        return None;
    }
    let jog = if axis == Axis::H {
        (p2.y - p1.y).abs()
    } else {
        (p2.x - p1.x).abs()
    };
    if !(JOG_EPS..=TERMINAL_JOG_MAX).contains(&jog) {
        return None;
    }
    let forward = if axis == Axis::H {
        same_sign(p1.x - p0.x, p3.x - p2.x)
    } else {
        same_sign(p1.y - p0.y, p3.y - p2.y)
    };
    if !forward {
        return None;
    }
    let mut last = 3;
    while last + 1 < pts.len() && axis_of(pts[last], pts[last + 1]) == Some(axis) {
        last += 1;
    }
    if last == pts.len() - 1 {
        return None;
    }
    let mut moved = pts.to_vec();
    for i in 2..=last {
        moved[i] = if axis == Axis::H {
            P {
                x: pts[i].x,
                y: p0.y,
            }
        } else {
            P {
                x: p0.x,
                y: pts[i].y,
            }
        };
    }
    let run = StraightenedRun {
        old: Seg {
            a: pts[2],
            b: pts[last],
        },
        new: Seg {
            a: moved[2],
            b: moved[last],
        },
    };
    moved.drain(1..3);
    let edit = TerminalEdit {
        before: pts[..last + 2].to_vec(),
        after: moved[..last].to_vec(),
    };
    Some((moved, run, edit))
}

/// `straightenTerminalJogsWithRuns`: `None` when nothing applies (the same array in TS).
fn straighten_terminal_jogs_with_runs(
    points: &[P],
) -> Option<(Vec<P>, Vec<StraightenedRun>, Vec<TerminalEdit>)> {
    let mut runs = Vec::new();
    let mut edits = Vec::new();
    let mut pts: Option<Vec<P>> = None;
    if let Some((p, run, edit)) = straighten_front(points) {
        pts = Some(p);
        runs.push(run);
        edits.push(edit);
    }
    let mut rev: Vec<P> = pts.as_deref().unwrap_or(points).to_vec();
    rev.reverse();
    if let Some((mut p, run, edit)) = straighten_front(&rev) {
        p.reverse();
        pts = Some(p);
        runs.push(run);
        edits.push(edit);
    }
    pts.map(|p| (p, runs, edits))
}

/// Do two segments cross at a point inside both?
fn segments_cross_strict(a1: P, a2: P, b1: P, b2: P) -> bool {
    let side = |o: P, p: P, q: P| (p.x - o.x) * (q.y - o.y) - (p.y - o.y) * (q.x - o.x);
    let d1 = side(b1, b2, a1);
    let d2 = side(b1, b2, a2);
    let d3 = side(a1, a2, b1);
    let d4 = side(a1, a2, b2);
    ((d1 > 0.0 && d2 < 0.0) || (d1 < 0.0 && d2 > 0.0))
        && ((d3 > 0.0 && d4 < 0.0) || (d3 < 0.0 && d4 > 0.0))
}

/// `crossingCount`.
pub(crate) fn crossing_count(a: &[P], b: &[P]) -> usize {
    let mut n = 0;
    for i in 0..a.len().saturating_sub(1) {
        for j in 0..b.len().saturating_sub(1) {
            if segments_cross_strict(a[i], a[i + 1], b[j], b[j + 1]) {
                n += 1;
            }
        }
    }
    n
}

/// `paramOnSegment`.
fn param_on_segment(p: P, a: P, b: P) -> f64 {
    let abx = b.x - a.x;
    let aby = b.y - a.y;
    let len_sq = abx * abx + aby * aby;
    if len_sq == 0.0 {
        return 0.0;
    }
    js_max(
        0.0,
        js_min(1.0, ((p.x - a.x) * abx + (p.y - a.y) * aby) / len_sq),
    )
}

fn point_at_param(a: P, b: P, t: f64) -> P {
    P {
        x: a.x + t * (b.x - a.x),
        y: a.y + t * (b.y - a.y),
    }
}

/// `projectLabelOntoStraightenedRun`.
pub(crate) fn project_label_onto_straightened_run(label: P, runs: &[StraightenedRun]) -> Option<P> {
    let mut best: Option<(f64, P)> = None;
    for run in runs {
        let t = param_on_segment(label, run.old.a, run.old.b);
        let at = point_at_param(run.old.a, run.old.b, t);
        let dist_sq = (at.x - label.x) * (at.x - label.x) + (at.y - label.y) * (at.y - label.y);
        if best.is_none_or(|(d, _)| dist_sq < d) {
            best = Some((dist_sq, point_at_param(run.new.a, run.new.b, t)));
        }
    }
    best.map(|(_, p)| p)
}

/// `Box`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Bx {
    pub x1: f64,
    pub y1: f64,
    pub x2: f64,
    pub y2: f64,
}

fn route_bounds(points: &[P]) -> Bx {
    let mut b = Bx {
        x1: f64::INFINITY,
        y1: f64::INFINITY,
        x2: f64::NEG_INFINITY,
        y2: f64::NEG_INFINITY,
    };
    for p in points {
        if p.x < b.x1 {
            b.x1 = p.x;
        }
        if p.y < b.y1 {
            b.y1 = p.y;
        }
        if p.x > b.x2 {
            b.x2 = p.x;
        }
        if p.y > b.y2 {
            b.y2 = p.y;
        }
    }
    b
}

fn bounds_intersect(a: &Bx, b: &Bx) -> bool {
    a.x1 <= b.x2 && b.x1 <= a.x2 && a.y1 <= b.y2 && b.y1 <= a.y2
}

/// `segmentHitsBox` (Liang-Barsky).
pub(crate) fn segment_hits_box(a: P, b: P, bx: &Bx) -> bool {
    let mut t0 = 0.0;
    let mut t1 = 1.0;
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    for (p, q) in [
        (-dx, a.x - bx.x1),
        (dx, bx.x2 - a.x),
        (-dy, a.y - bx.y1),
        (dy, bx.y2 - a.y),
    ] {
        if p == 0.0 {
            if q < 0.0 {
                return false;
            }
        } else if p < 0.0 {
            t0 = js_max(t0, q / p);
        } else {
            t1 = js_min(t1, q / p);
        }
    }
    t0 < t1
}

/// `labelBox`.
pub(crate) fn label_box(c: P, width: f64, height: f64) -> Bx {
    Bx {
        x1: c.x - width / 2.0,
        y1: c.y - height / 2.0,
        x2: c.x + width / 2.0,
        y2: c.y + height / 2.0,
    }
}

fn too_close(a: &Bx, b: &Bx, gap: f64) -> bool {
    a.x1 < b.x2 + gap && b.x1 < a.x2 + gap && a.y1 < b.y2 + gap && b.y1 < a.y2 + gap
}

struct EditBounds {
    before: Vec<P>,
    after: Vec<P>,
    bounds: Bx,
}

#[derive(Clone, Copy)]
struct EdgeLabel {
    width: f64,
    height: f64,
    centre: P,
    bx: Bx,
}

fn edit_bounds(e: TerminalEdit) -> EditBounds {
    let a = route_bounds(&e.before);
    let b = route_bounds(&e.after);
    EditBounds {
        bounds: Bx {
            x1: js_min(a.x1, b.x1),
            y1: js_min(a.y1, b.y1),
            x2: js_max(a.x2, b.x2),
            y2: js_max(a.y2, b.y2),
        },
        before: e.before,
        after: e.after,
    }
}

fn covers(route: &[P], bounds: &Bx, bx: Option<&Bx>) -> bool {
    let Some(bx) = bx else {
        return false;
    };
    bounds_intersect(bounds, bx) && route.windows(2).any(|w| segment_hits_box(w[0], w[1], bx))
}

fn crossing_delta(changes: &[EditBounds], route: &[P], route_box: &Bx) -> i64 {
    let mut delta = 0i64;
    for edit in changes {
        if !bounds_intersect(&edit.bounds, route_box) {
            continue;
        }
        delta +=
            crossing_count(&edit.after, route) as i64 - crossing_count(&edit.before, route) as i64;
    }
    delta
}

fn adds_crowding(before: Option<&Bx>, after: Option<&Bx>, other: Option<&Bx>, gap: f64) -> bool {
    match (after, other) {
        (Some(after), Some(other)) => {
            too_close(after, other, gap) && !before.is_some_and(|b| too_close(b, other, gap))
        }
        _ => false,
    }
}

struct CandidateCheck<'a> {
    index: usize,
    original: &'a [P],
    original_bounds: Bx,
    candidate: &'a [P],
    candidate_bounds: Bx,
    changes: Vec<EditBounds>,
    label_box: Option<Bx>,
    candidate_label_box: Option<Bx>,
    /// Whether the label box is another object than before (`!==` in TS).
    label_moved: bool,
}

fn can_straighten(
    c: &CandidateCheck<'_>,
    routes: &[Vec<P>],
    bounds: &[Bx],
    labels: &[Option<EdgeLabel>],
    label_gap: f64,
) -> bool {
    let mut net_crossings = 0i64;
    let mut net_covers = 0i64;
    for (other, route) in routes.iter().enumerate() {
        if other == c.index || route.len() < 2 {
            continue;
        }
        let other_bounds = &bounds[other];
        let other_box = labels[other].as_ref().map(|l| l.bx);
        net_crossings += crossing_delta(&c.changes, route, other_bounds);
        if c.label_moved {
            if adds_crowding(
                c.label_box.as_ref(),
                c.candidate_label_box.as_ref(),
                other_box.as_ref(),
                label_gap,
            ) {
                return false;
            }
            net_covers += i64::from(covers(route, other_bounds, c.candidate_label_box.as_ref()))
                - i64::from(covers(route, other_bounds, c.label_box.as_ref()));
        }
        if other_box.is_some() {
            net_covers += i64::from(covers(c.candidate, &c.candidate_bounds, other_box.as_ref()))
                - i64::from(covers(c.original, &c.original_bounds, other_box.as_ref()));
        }
    }
    net_crossings <= 0 && net_covers <= 0
}

/// `RouteEdge`: an edge for [`straighten_routes`].
pub(crate) struct RouteEdge<'a> {
    pub source: &'a str,
    pub target: &'a str,
    pub points: Vec<P>,
    /// The main label's centre and size, when ELK placed it (`x`, `y`, `label`, `width`,
    /// `height` of the TS edge, all set).
    pub label: Option<(P, f64, f64)>,
    /// The boxes at its ends stay where they are.
    pub fixed: bool,
    pub start_label: bool,
    pub end_label: bool,
}

/// `straightenEdgeTerminals`: returns, per changed edge (index), the runs that moved.
fn straighten_edge_terminals(
    edges: &mut [RouteEdge<'_>],
    label_gap: f64,
) -> Vec<(usize, Vec<StraightenedRun>)> {
    let mut routes: Vec<Vec<P>> = edges.iter().map(|e| e.points.clone()).collect();
    let mut bounds: Vec<Bx> = routes.iter().map(|r| route_bounds(r)).collect();
    let mut labels: Vec<Option<EdgeLabel>> = edges
        .iter()
        .map(|e| {
            let (c, w, h) = e.label?;
            // `!edge.width || !edge.height`.
            if w == 0.0 || w.is_nan() || h == 0.0 || h.is_nan() {
                return None;
            }
            Some(EdgeLabel {
                width: w,
                height: h,
                centre: c,
                bx: label_box(c, w, h),
            })
        })
        .collect();
    let mut changed = Vec::new();
    for index in 0..edges.len() {
        if routes[index].len() < 5 {
            continue;
        }
        let Some((candidate, runs, edits)) = straighten_terminal_jogs_with_runs(&routes[index])
        else {
            continue;
        };
        let label = labels[index];
        let moved = label.and_then(|l| project_label_onto_straightened_run(l.centre, &runs));
        let candidate_label = match (label, moved) {
            (Some(l), Some(m)) => Some(EdgeLabel {
                centre: m,
                bx: label_box(m, l.width, l.height),
                ..l
            }),
            _ => label,
        };
        let candidate_bounds = route_bounds(&candidate);
        let ok = {
            let check = CandidateCheck {
                index,
                original: &routes[index],
                original_bounds: bounds[index],
                candidate: &candidate,
                candidate_bounds,
                changes: edits.into_iter().map(edit_bounds).collect(),
                label_box: label.map(|l| l.bx),
                candidate_label_box: candidate_label.map(|l| l.bx),
                label_moved: label.is_some() && moved.is_some(),
            };
            can_straighten(&check, &routes, &bounds, &labels, label_gap)
        };
        if !ok {
            continue;
        }
        edges[index].points = candidate.clone();
        routes[index] = candidate;
        bounds[index] = candidate_bounds;
        labels[index] = candidate_label;
        changed.push((index, runs));
    }
    changed
}

/// `movable`: whether ELK node `n` may move onto its ends: a node, not a group, none of whose
/// ports is pinned (`FIXED_POS`).
pub(crate) fn movable(is_group: bool, fixed_pos: bool) -> bool {
    !is_group && !fixed_pos
}

/// `onto`: how far `r` moves to sit centred on its ends `at`, or `None` when it stays.
fn onto(r: &Rect, at: &[P], corner: f64) -> Option<P> {
    let sides: Vec<Side> = at.iter().map(|&p| side_of(r, p)).collect();
    let across = sides.iter().all(|s| matches!(s, Side::Top | Side::Bottom));
    let mut distinct: Vec<Side> = Vec::with_capacity(4);
    for s in &sides {
        if !distinct.contains(s) {
            distinct.push(*s);
        }
    }
    if distinct.len() < sides.len() {
        return None;
    }
    if !across && !sides.iter().all(|s| matches!(s, Side::Left | Side::Right)) {
        return None;
    }
    if (if across { r.width } else { r.height }) >= 2.0 * corner {
        return None;
    }
    let off: Vec<f64> = at
        .iter()
        .map(|p| {
            if across {
                p.x - r.x - r.width / 2.0
            } else {
                p.y - r.y - r.height / 2.0
            }
        })
        .collect();
    let d = off[0];
    if d.abs() < JOG_EPS || off.iter().any(|o| (o - d).abs() > JOG_EPS) {
        return None;
    }
    Some(if across {
        P { x: d, y: 0.0 }
    } else {
        P { x: 0.0, y: d }
    })
}

/// `centreOnLoneEnds`.
fn centre_on_lone_ends<'a>(
    edges: &[RouteEdge<'a>],
    boxes: &mut HashMap<&'a str, Rect>,
    free: &dyn Fn(&str) -> bool,
    corner: f64,
) {
    let mut ends: Vec<(&'a str, Vec<P>)> = Vec::new();
    let mut at: HashMap<&'a str, usize> = HashMap::new();
    let mut stays: std::collections::HashSet<&'a str> = std::collections::HashSet::new();
    for e in edges {
        let first = e.points[0];
        let last = e.points[e.points.len() - 1];
        for (id, p, label) in [
            (e.source, first, e.start_label),
            (e.target, last, e.end_label),
        ] {
            match at.get(id) {
                Some(&k) => ends[k].1.push(p),
                None => {
                    at.insert(id, ends.len());
                    ends.push((id, vec![p]));
                }
            }
            if e.fixed || label {
                stays.insert(id);
            }
        }
    }
    for (id, pts) in &ends {
        let Some(r) = boxes.get(id).copied() else {
            continue;
        };
        let d = if !stays.contains(id) && free(id) {
            onto(&r, pts, corner)
        } else {
            None
        };
        if let Some(d) = d {
            boxes.insert(
                id,
                Rect {
                    x: r.x + d.x,
                    y: r.y + d.y,
                    ..r
                },
            );
        }
    }
}

/// `straightenRoutes`: the step at each end goes (`jogs`), and a small box moves onto its ends.
/// Rewrites each edge's `points` and `boxes`; returns, by edge index, where each main label on a
/// run that moved went with it.
pub(crate) fn straighten_routes<'a>(
    edges: &mut [RouteEdge<'a>],
    jogs: bool,
    label_gap: f64,
    boxes: &mut HashMap<&'a str, Rect>,
    free: &dyn Fn(&str) -> bool,
    corner: f64,
) -> HashMap<usize, P> {
    let mut label_moved = HashMap::new();
    if jogs {
        for (index, runs) in straighten_edge_terminals(edges, label_gap) {
            // `edge.x`/`edge.y`: the label centre ELK placed.
            let Some((c, _, _)) = edges[index].label else {
                continue;
            };
            if let Some(at) = project_label_onto_straightened_run(c, &runs) {
                label_moved.insert(index, at);
            }
        }
    }
    centre_on_lone_ends(edges, boxes, free, corner);
    label_moved
}
