//! Ports `packages/layout-grid/src/labels.ts` (Mermaid 13.0.0): where the engine puts edge
//! labels once the routes are there. A middle label sits on a run long enough to carry it,
//! nearest the middle of the route where it is clear; a self-loop's label on the loop's far run;
//! an end label beside the run that leaves its end. Where no such place is clear, a label tries
//! the middle, quarters and eighths of each run, on it and to either side, and else moves
//! across past what is in the way.

use std::collections::HashMap;

use super::edges::Rect;
use super::scene::rect_at;
use crate::v13::core::layout::types::{
    LayoutGraph, LayoutModelEdge, Point, RoutePoint, Side, Size,
};

/// Between a label and the line or box beside it.
const CLEAR: f64 = 4.0;
/// v12's px defaults for end labels.
const ALONG: f64 = 4.0;
const ACROSS: f64 = 6.0;
/// What a run needs beyond a label's length to carry it.
const ROOM: f64 = 12.0;
/// How far a middle label keeps from an end of its route.
const MARKER: f64 = 12.0;

/// `overlaps`: strict, so a label of no width inside a box still overlaps it.
fn overlaps(a: &Rect, b: &Rect) -> bool {
    !(a.x1 <= b.x0 || b.x1 <= a.x0 || a.y1 <= b.y0 || b.y1 <= a.y0)
}

/// `hit`: the first wall a label of `size` at `p` would cover.
fn hit<'w>(walls: &'w [Rect], p: Point, size: Size) -> Option<&'w Rect> {
    let r = rect_at(p, size);
    walls.iter().find(|w| overlaps(w, &r))
}

fn pt(p: &RoutePoint) -> Point {
    Point { x: p.x, y: p.y }
}

fn upright(a: Point, b: Point) -> bool {
    (a.x - b.x).abs() < 0.01
}

/// `along`: the point a fraction `t` along the run from `a` to `b`.
fn along(a: Point, b: Point, t: f64) -> Point {
    Point {
        x: a.x + (b.x - a.x) * t,
        y: a.y + (b.y - a.y) * t,
    }
}

fn length(a: Point, b: Point) -> f64 {
    (a.x - b.x).abs() + (a.y - b.y).abs()
}

/// `spotsOn`: the places on the run from `a` to `b` and beside it, middle first, then quarters
/// and eighths.
fn spots_on(a: Point, b: Point, size: Size) -> impl Iterator<Item = Point> {
    let up = upright(a, b);
    let off = (if up { size.width } else { size.height }) / 2.0 + CLEAR;
    [0.5, 0.25, 0.75, 0.125, 0.875]
        .into_iter()
        .flat_map(move |t| {
            let c = along(a, b, t);
            [0.0, 1.0, -1.0].into_iter().map(move |side| {
                if up {
                    Point {
                        x: c.x + side * off,
                        y: c.y,
                    }
                } else {
                    Point {
                        x: c.x,
                        y: c.y + side * off,
                    }
                }
            })
        })
}

/// `onRuns`: the first clear place on a run of `points` or beside it, longest run first.
fn on_runs(points: &[Point], size: Size, walls: &[Rect]) -> Option<Point> {
    let mut runs: Vec<usize> = (0..points.len().saturating_sub(1)).collect();
    runs.sort_by(|&a, &b| {
        let la = length(points[a], points[a + 1]);
        let lb = length(points[b], points[b + 1]);
        lb.partial_cmp(&la)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(a.cmp(&b))
    });
    for k in runs {
        if let Some(spot) =
            spots_on(points[k], points[k + 1], size).find(|&p| hit(walls, p, size).is_none())
        {
            return Some(spot);
        }
    }
    None
}

/// `clearOf`: a clear place for a label of `size` that would sit at `at`.
fn clear_of(points: &[Point], at: Point, up: bool, size: Size, walls: &[Rect]) -> Point {
    let Some(first) = hit(walls, at, size) else {
        return at;
    };
    if let Some(spot) = on_runs(points, size, walls) {
        return spot;
    }
    let mut p = at;
    let forward = if up {
        p.x >= (first.x0 + first.x1) / 2.0
    } else {
        p.y >= (first.y0 + first.y1) / 2.0
    };
    let mut w = Some(*first);
    while let Some(wall) = w {
        if up {
            p.x = if forward {
                wall.x1 + size.width / 2.0 + CLEAR
            } else {
                wall.x0 - size.width / 2.0 - CLEAR
            };
        } else {
            p.y = if forward {
                wall.y1 + size.height / 2.0 + CLEAR
            } else {
                wall.y0 - size.height / 2.0 - CLEAR
            };
        }
        w = hit(walls, p, size).copied();
    }
    p
}

/// `halfway`: the point half way along `points`, and whether its run is upright.
fn halfway(points: &[Point]) -> (Point, bool) {
    let mut left = points.windows(2).fold(0.0, |s, w| s + length(w[0], w[1])) / 2.0;
    for k in 0..points.len().saturating_sub(1) {
        let (a, b) = (points[k], points[k + 1]);
        let run = length(a, b);
        if left <= run || k + 2 == points.len() {
            let t = if run > 0.0 {
                crate::v13::core::svg::escape::js_min(1.0, left / run)
            } else {
                0.0
            };
            return (along(a, b, t), upright(a, b));
        }
        left -= run;
    }
    (points[0], true)
}

/// `carriers`: the middle of each run that can carry a label of `size`, nearest the middle of
/// the route first.
fn carriers(points: &[Point], size: Size) -> Vec<Point> {
    let total = points.windows(2).fold(0.0, |s, w| s + length(w[0], w[1]));
    let mut out: Vec<(Point, f64)> = Vec::new();
    let mut before = 0.0;
    for k in 0..points.len().saturating_sub(1) {
        let (a, b) = (points[k], points[k + 1]);
        let run = length(a, b);
        let lo = if k == 0 { MARKER } else { 0.0 };
        let hi = run - if k + 2 == points.len() { MARKER } else { 0.0 };
        let need = (if upright(a, b) {
            size.height
        } else {
            size.width
        }) + ROOM;
        if run > 0.0 && hi - lo >= need {
            let mid = (lo + hi) / 2.0;
            out.push((along(a, b, mid / run), (before + mid - total / 2.0).abs()));
        }
        before += run;
    }
    out.sort_by(|x, y| x.1.partial_cmp(&y.1).unwrap_or(std::cmp::Ordering::Equal));
    out.into_iter().map(|x| x.0).collect()
}

fn out_of(side: Side) -> (f64, f64) {
    match side {
        Side::Top => (0.0, -1.0),
        Side::Bottom => (0.0, 1.0),
        Side::Left => (-1.0, 0.0),
        Side::Right => (1.0, 0.0),
    }
}

/// `Math.sign`.
fn sign(v: f64) -> f64 {
    if v > 0.0 {
        1.0
    } else if v < 0.0 {
        -1.0
    } else {
        v
    }
}

/// `besideEnd`: where an end label goes before it is cleared.
fn beside_end(points: &[Point], side: Side, size: Size, out: f64) -> Point {
    let p = points[0];
    let d = out_of(side);
    let (deep, wide) = if d.0 != 0.0 {
        (size.width, size.height)
    } else {
        (size.height, size.width)
    };
    let turn = points
        .iter()
        .find(|q| if d.0 != 0.0 { q.y != p.y } else { q.x != p.x });
    let lean = turn.map_or(1.0, |q| {
        sign(if d.0 != 0.0 { q.y - p.y } else { q.x - p.x })
    });
    let across = -lean * (ACROSS + wide / 2.0);
    let reach = out + deep / 2.0;
    if d.0 != 0.0 {
        Point {
            x: p.x + d.0 * reach,
            y: p.y + across,
        }
    } else {
        Point {
            x: p.x + across,
            y: p.y + d.1 * reach,
        }
    }
}

/// `middle`: a middle label's place on the route `points`.
fn middle(points: &[Point], size: Size, all: &[Rect], nodes: usize) -> Point {
    let spots = carriers(points, size);
    let node_walls = &all[..nodes];
    if let Some(spot) = spots
        .iter()
        .find(|&&p| hit(all, p, size).is_none())
        .or_else(|| spots.iter().find(|&&p| hit(node_walls, p, size).is_none()))
    {
        return *spot;
    }
    let (at, up) = halfway(points);
    clear_of(points, at, up, size, node_walls)
}

/// `placeLabels`: places every edge's labels on `edges` (by edge index), whose routes are
/// final. `node_rects` are the nodes' boxes, `titles` the titles' boxes in group order, `loops`
/// the place each self-loop was made to carry its label at.
pub(crate) fn place_labels(
    graph: &LayoutGraph,
    edges: &mut [Option<LayoutModelEdge>],
    node_rects: &[Rect],
    titles: &[Rect],
    loops: &HashMap<usize, Point>,
) {
    let nodes = node_rects.len();
    let mut all: Vec<Rect> = Vec::with_capacity(nodes + titles.len() + graph.edges.len());
    all.extend_from_slice(node_rects);
    all.extend_from_slice(titles);
    let mut points: Vec<Point> = Vec::new();
    for (i, e) in graph.edges.iter().enumerate() {
        let Some(size) = e.label else { continue };
        let Some(placed) = edges[i].as_mut() else {
            continue;
        };
        points.clear();
        points.extend(placed.points.iter().map(pt));
        let at = match loops.get(&i) {
            Some(&lp) => clear_of(
                &points,
                lp,
                out_of(placed.ports.0).0 != 0.0,
                size,
                &all[..nodes],
            ),
            None => middle(&points, size, &all, nodes),
        };
        placed.label = Some(at);
        all.push(rect_at(at, size));
    }
    // An end label clears the nodes and every label, but not a title: it sits at its box.
    let mut taken: Vec<Rect> = Vec::with_capacity(all.len());
    taken.extend_from_slice(&all[..nodes]);
    taken.extend_from_slice(&all[nodes + titles.len()..]);
    place_end_labels(graph, edges, &mut taken);
}

/// `placeEndLabels`: places every end label clear of `taken`, which it adds each one to.
fn place_end_labels(
    graph: &LayoutGraph,
    edges: &mut [Option<LayoutModelEdge>],
    taken: &mut Vec<Rect>,
) {
    let out = graph.metrics.map_or(ALONG, |m| m.end_label_along);
    let head = graph.head_room.unwrap_or(0.0);
    for (i, e) in graph.edges.iter().enumerate() {
        let Some(placed) = edges[i].as_mut() else {
            continue;
        };
        if e.start_label.is_none() && e.end_label.is_none() {
            continue;
        }
        let forward: Vec<Point> = placed.points.iter().map(pt).collect();
        let reversed: Vec<Point> = forward.iter().rev().copied().collect();
        for (start, size, points, side, room) in [
            (true, e.start_label, &forward, placed.ports.0, out),
            (false, e.end_label, &reversed, placed.ports.1, out + head),
        ] {
            let Some(size) = size else { continue };
            let at = beside_end(points, side, size, room);
            let up = upright(
                points[0],
                points.get(1).copied().unwrap_or(Point {
                    x: f64::NAN,
                    y: f64::NAN,
                }),
            );
            let spot = clear_of(points, at, up, size, taken);
            if start {
                placed.start_label = Some(spot);
            } else {
                placed.end_label = Some(spot);
            }
            taken.push(rect_at(spot, size));
        }
    }
}
