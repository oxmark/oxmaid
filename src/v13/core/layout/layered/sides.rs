//! Ports `packages/core/src/layout/layered/sides.ts` of Mermaid 13.0.0:
//! `honourSides` (D327, D503, D718). Once `layered` has placed everything,
//! an edge that names a side is drawn again from its ends: a stub straight
//! out, then right angles from stub to stub, round the nodes and off the
//! runs of the routes drawn before it; the label moves beside the route.
//! Architecture (with a flow engine) and json pass `layered`'s model through
//! it.

use super::super::types::{
    LayoutEdge, LayoutGraph, LayoutModel, LayoutModelEdge, Point, RoutePoint, Side, Size,
};
use super::super::units::LayoutMetrics;
use super::end_markers::{hits, outward, rect_of, Rect};
use super::layered::{jmax, jmin};
use super::ports::grow_by;
use crate::jsmath::{atan2, hypot};
use std::collections::HashMap;

/// A box by its centre and size (a model node or group).
#[derive(Clone, Copy, Debug)]
struct Bx {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

impl Bx {
    fn rect(&self) -> Rect {
        rect_of(
            Point {
                x: self.x,
                y: self.y,
            },
            Size {
                width: self.width,
                height: self.height,
            },
        )
    }
}

/// An end: where, on which side, of which box, and how much longer than
/// `corner` its stub is.
#[derive(Clone, Copy, Debug)]
struct End {
    p: Point,
    side: Side,
    b: Bx,
    extra: Option<f64>,
}

/// A node, or a run of a route drawn before (`h`: which way it runs), which
/// blocks only a leg that runs the same way.
#[derive(Clone, Copy, Debug)]
struct Wall {
    r: Rect,
    a: Option<bool>,
}

fn wall(r: Rect) -> Wall {
    Wall { r, a: None }
}

fn segment(p: Point, q: Point) -> Rect {
    Rect {
        x0: jmin(p.x, q.x),
        y0: jmin(p.y, q.y),
        x1: jmax(p.x, q.x),
        y1: jmax(p.y, q.y),
    }
}

fn grown(r: &Rect, d: f64) -> Rect {
    Rect {
        x0: r.x0 - d,
        y0: r.y0 - d,
        x1: r.x1 + d,
        y1: r.y1 + d,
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

/// JavaScript truthiness of a number.
fn truthy(v: f64) -> bool {
    v != 0.0 && !v.is_nan()
}

fn get(p: Point, x: bool) -> f64 {
    if x {
        p.x
    } else {
        p.y
    }
}

fn with(p: Point, x: bool, v: f64) -> Point {
    if x {
        Point { x: v, y: p.y }
    } else {
        Point { x: p.x, y: v }
    }
}

/// How bad a path is (see `cost` in `sides.ts`).
fn cost(path: &[Point], walls: &[Wall], pad: f64) -> f64 {
    let mut n = 0.0;
    let mut d: Option<[f64; 2]> = None;
    for i in 1..path.len() {
        let (p, q) = (path[i - 1], path[i]);
        let e = [sign(q.x - p.x), sign(q.y - p.y)];
        if !truthy(e[0]) && !truthy(e[1]) {
            continue;
        }
        if let Some(d) = d {
            n += if e[0] == -d[0] && e[1] == -d[1] {
                9.0
            } else if e[0] != d[0] || e[1] != d[1] {
                1.0
            } else {
                0.0
            };
        }
        d = Some(e);
        n += (q.x - p.x + q.y - p.y).abs() * 1e-6;
        let a = truthy(e[0]);
        let r = segment(p, q);
        for w in walls {
            if w.a.unwrap_or(a) == a && hits(&r, &w.r) {
                n += 9.0;
            } else if w.a.is_none() && hits(&r, &grown(&w.r, pad)) {
                n += 0.5;
            }
        }
    }
    n
}

/// The corners from the last point of `seq` to `to` (then on to `after`).
fn link(
    seq: &[Point],
    to: Point,
    after: &[Point],
    walls: &[Wall],
    boxes: &[Wall],
    gap: f64,
) -> Vec<Point> {
    let a = seq[seq.len() - 1];
    let tail = &seq[seq.len().saturating_sub(2)..];
    let mut best: Vec<Point> = Vec::new();
    let mut low = f64::INFINITY;
    let mut lanes: Vec<Wall> = boxes.to_vec();
    let ends: Vec<Point> = tail
        .iter()
        .copied()
        .chain(std::iter::once(to))
        .chain(after.iter().copied())
        .collect();
    let mut pass = 0;
    while pass < 2 && low >= 9.0 {
        let mut rects = ends
            .iter()
            .map(|&p| segment(p, p))
            .chain(lanes.iter().map(|w| w.r));
        let first = rects.next().expect("an end at least");
        let u = rects.fold(first, |u, r| Rect {
            x0: jmin(u.x0, r.x0),
            y0: jmin(u.y0, r.y0),
            x1: jmax(u.x1, r.x1),
            y1: jmax(u.y1, r.y1),
        });
        let fence = grown(&u, 2.0 * gap);
        let near: Vec<Wall> = walls
            .iter()
            .copied()
            .filter(|w| hits(&fence, &w.r))
            .collect();
        let mut path: Vec<Point> = Vec::with_capacity(tail.len() + 3 + after.len());
        for kx in [true, false] {
            let mut lines = vec![get(to, kx), get(a, kx), (get(a, kx) + get(to, kx)) / 2.0];
            for b in &lanes {
                let (lo, hi) = if kx {
                    (b.r.x0, b.r.x1)
                } else {
                    (b.r.y0, b.r.y1)
                };
                lines.push(lo - gap);
                lines.push(hi + gap);
            }
            for v in lines {
                let c = [with(a, kx, v), with(to, kx, v)];
                path.clear();
                path.extend_from_slice(tail);
                path.extend_from_slice(&c);
                path.push(to);
                path.extend_from_slice(after);
                let n = cost(&path, &near, gap / 2.0);
                if n < low {
                    low = n;
                    best = c.to_vec();
                }
            }
        }
        let mut path = vec![a];
        path.extend_from_slice(&best);
        path.push(to);
        lanes = near
            .into_iter()
            .filter(|w| (1..path.len()).any(|i| hits(&segment(path[i - 1], path[i]), &w.r)))
            .collect();
        pass += 1;
    }
    best.into_iter()
        .filter(|c| c.x != to.x || c.y != to.y)
        .collect()
}

/// Where an end of `e` goes, on which side of which box.
fn place(e: &LayoutEdge, source: bool, model: &LayoutModel, anchor: Option<f64>) -> End {
    let placed = model.edges.get(&e.id).expect("layered placed every edge");
    let r = if source {
        placed.points[0]
    } else {
        placed.points[placed.points.len() - 1]
    };
    let port = e
        .ports
        .and_then(|p| if source { p.source } else { p.target });
    let named = if port.is_some() {
        None
    } else {
        e.sides
            .and_then(|s| if source { s.source } else { s.target })
    };
    let side = named.unwrap_or(if source {
        placed.ports.0
    } else {
        placed.ports.1
    });
    let id = if source { &e.source } else { &e.target };
    let b = match model.nodes.get(id) {
        Some(n) => Bx {
            x: n.x,
            y: n.y,
            width: n.width,
            height: n.height,
        },
        None => {
            let g = model.groups.get(id).expect("ends are nodes or groups");
            Bx {
                x: g.x,
                y: g.y,
                width: g.width,
                height: g.height,
            }
        }
    };
    let o = outward(side);
    let mut p = Point { x: r.x, y: r.y };
    if named.is_some() {
        p.x = b.x;
        p.y = b.y;
        let d = (o.sign * if o.x { b.width } else { b.height }) / 2.0;
        if o.x {
            p.x += d;
        } else {
            p.y += d;
        }
        if o.x {
            if let Some(a) = anchor {
                p.y = b.y - b.height / 2.0 + a;
            }
        }
    }
    End {
        p,
        side,
        b,
        extra: None,
    }
}

/// Where the label, which layered put at `w`, goes beside the route `seq`.
fn label_on(seq: &[Point], w: Point, size: Size, walls: &[Wall], gap: f64) -> Point {
    let mut label = w;
    let mut near = f64::INFINITY;
    for i in 2..seq.len().saturating_sub(1) {
        let (p, q) = (seq[i - 1], seq[i]);
        let r = segment(p, q);
        let ky = p.y == q.y;
        if p.x == q.x && ky {
            continue;
        }
        let clamp = Point {
            x: jmin(jmax(w.x, r.x0), r.x1),
            y: jmin(jmax(w.y, r.y0), r.y1),
        };
        let mid = Point {
            x: (p.x + q.x) / 2.0,
            y: (p.y + q.y) / 2.0,
        };
        for c in [clamp, mid] {
            for s in [-0.5, 0.5] {
                let along = if ky { size.height } else { size.width };
                let at = with(c, !ky, get(c, !ky) + s * (along + 2.0 * gap));
                let covered = walls
                    .iter()
                    .filter(|n| hits(&rect_of(at, size), &n.r))
                    .count();
                let d = hypot(at.x - w.x, at.y - w.y) + 1e6 * covered as f64;
                if d < near {
                    near = d;
                    label = at;
                }
            }
        }
    }
    label
}

/// `e` drawn again between its ends, clear of the walls; and the points it
/// was drawn through.
fn route(
    e: &LayoutEdge,
    s: &End,
    t: &End,
    model: &LayoutModel,
    walls: &[Wall],
    m: &LayoutMetrics,
    head: f64,
) -> (LayoutModelEdge, Vec<Point>) {
    let stub = |p: Point, side: Side, length: f64| {
        let o = outward(side);
        with(p, o.x, get(p, o.x) + o.sign * (m.corner + length))
    };
    let qs = stub(
        s.p,
        s.side,
        s.extra.unwrap_or(0.0) + e.start_marker.map_or(0.0, |k| k.length),
    );
    let qt = stub(
        t.p,
        t.side,
        t.extra.unwrap_or(0.0) + head + e.end_marker.map_or(0.0, |k| k.length),
    );
    let placed = model.edges.get(&e.id).expect("layered placed every edge");
    let mut seq = vec![s.p, qs];
    let ends = [wall(s.b.rect()), wall(t.b.rect())];
    let mut all: Vec<Wall> = Vec::with_capacity(walls.len() + 2);
    all.extend_from_slice(walls);
    all.extend_from_slice(&ends);
    let corners = link(&seq, qt, &[t.p], &all, &ends, m.corner);
    seq.extend(corners);
    seq.push(qt);
    seq.push(t.p);
    let mut points: Vec<RoutePoint> = Vec::with_capacity(seq.len());
    for &p in &seq {
        let n = points.len();
        if n > 0 && points[n - 1].x == p.x && points[n - 1].y == p.y {
            continue;
        }
        if n > 1 {
            let (r, q) = (points[n - 2], points[n - 1]);
            if (r.x == q.x && q.x == p.x) || (r.y == q.y && q.y == p.y) {
                points.pop();
            }
        }
        let flat = match points.last() {
            Some(l) => l.y == p.y,
            None => outward(s.side).x,
        };
        points.push(RoutePoint {
            x: p.x,
            y: p.y,
            h: flat,
        });
    }
    (
        LayoutModelEdge {
            points,
            ports: (s.side, t.side),
            ..placed.clone()
        },
        seq,
    )
}

fn side_name(s: Side) -> &'static str {
    s.as_str()
}

/// Spreads the named ends on one side of a node along it (D718).
fn spread(ends: &mut [End], sides: &mut [Vec<(usize, usize)>], m: &LayoutMetrics) {
    let mut way: Vec<Vec<f64>> = Vec::with_capacity(sides.len());
    for list in sides.iter() {
        way.push(
            list.iter()
                .map(|&(u, far)| {
                    let End { side, b, .. } = ends[u];
                    let o = ends[far].p;
                    let out = outward(side);
                    let k = !out.x;
                    let bp = Point { x: b.x, y: b.y };
                    atan2(
                        get(o, k) - get(bp, k),
                        out.sign * (get(o, out.x) - get(bp, out.x)),
                    )
                })
                .collect(),
        );
    }
    for (list, ways) in sides.iter_mut().zip(way) {
        let first = ends[list[0].0];
        let kx = !outward(first.side).x;
        let n = list.len() - 1;
        if n == 0 {
            continue;
        }
        let nf = n as f64;
        let b = first.b;
        let len = if kx { b.width } else { b.height };
        let room = jmax(len - 2.0 * m.corner, (len * nf) / (nf + 2.0));
        let pitch = jmin(m.port_pitch, room / nf);
        let centre = if kx { b.x } else { b.y };
        let lo = centre - room / 2.0 + (nf * pitch) / 2.0;
        let mid = jmin(jmax(get(first.p, kx), lo), lo + room - nf * pitch);
        let mut order: Vec<usize> = (0..list.len()).collect();
        order.sort_by(|&u, &v| super::super::compass::route::js_cmp(ways[u] - ways[v]));
        let sorted: Vec<((usize, usize), f64)> =
            order.iter().map(|&i| (list[i], ways[i])).collect();
        for (i, &((u, _), w)) in sorted.iter().enumerate() {
            let fi = i as f64;
            let v = mid + (fi - nf / 2.0) * pitch;
            ends[u].p = with(ends[u].p, kx, v);
            ends[u].extra = Some(pitch * if w > 0.0 { nf - fi } else { fi });
        }
        *list = sorted.into_iter().map(|(u, _)| u).collect();
    }
}

/// The edges to draw again, with their ends (indexes into the returned
/// ends), and the named ends on each side of a node.
type ToDraw = (
    Vec<(usize, usize, usize)>,
    Vec<End>,
    Vec<Vec<(usize, usize)>>,
);

fn to_draw(graph: &LayoutGraph, model: &LayoutModel) -> ToDraw {
    let nn = graph.nodes.len();
    let mut index: HashMap<&str, usize> = HashMap::with_capacity(nn + graph.groups.len());
    for (i, id) in graph
        .nodes
        .iter()
        .map(|n| n.id.as_str())
        .chain(graph.groups.iter().map(|g| g.id.as_str()))
        .enumerate()
    {
        index.insert(id, i);
    }
    let parent = |id: &str| -> Option<&str> {
        let i = *index.get(id)?;
        if i < nn {
            graph.nodes[i].parent.as_deref()
        } else {
            graph.groups.get(i - nn)?.parent.as_deref()
        }
    };
    let within = |inner: &str, outer: &str| -> bool {
        let mut p = parent(inner);
        let mut n = 0;
        while let Some(q) = p {
            if q == outer || n >= graph.groups.len() {
                break;
            }
            p = parent(q);
            n += 1;
        }
        p == Some(outer)
    };
    let anchor_of = |id: &str| -> Option<f64> {
        let &i = index.get(id)?;
        if i < nn {
            graph.nodes[i].anchor_y
        } else {
            None
        }
    };
    let mut todo = Vec::new();
    let mut ends: Vec<End> = Vec::new();
    let mut keys: HashMap<String, usize> = HashMap::new();
    let mut sides: Vec<Vec<(usize, usize)>> = Vec::new();
    for (k, e) in graph.edges.iter().enumerate() {
        let port_s = e.ports.and_then(|p| p.source).is_some();
        let port_t = e.ports.and_then(|p| p.target).is_some();
        let named_s = if port_s {
            None
        } else {
            e.sides.and_then(|s| s.source)
        };
        let named_t = if port_t {
            None
        } else {
            e.sides.and_then(|s| s.target)
        };
        if named_s.or(named_t).is_none()
            || within(&e.source, &e.target)
            || within(&e.target, &e.source)
        {
            continue;
        }
        let s = place(e, true, model, anchor_of(&e.source));
        let t = place(e, false, model, anchor_of(&e.target));
        let ports = model
            .edges
            .get(&e.id)
            .expect("layered placed every edge")
            .ports;
        if e.source == e.target && (s.side == t.side || (s.side == ports.0 && t.side == ports.1)) {
            continue;
        }
        let si = ends.len();
        ends.push(s);
        ends.push(t);
        todo.push((k, si, si + 1));
        let mut add = |id: &str, end: usize, far: usize, side: Side| {
            let key = format!("{id}{}", side_name(side));
            let slot = *keys.entry(key).or_insert_with(|| {
                sides.push(Vec::new());
                sides.len() - 1
            });
            sides[slot].push((end, far));
        };
        if named_s.is_some() {
            add(&e.source, si, si + 1, s.side);
        }
        if named_t.is_some() {
            add(&e.target, si + 1, si, t.side);
        }
    }
    (todo, ends, sides)
}

fn through(pts: &[RoutePoint], n: &Rect) -> bool {
    (1..pts.len()).any(|i| {
        hits(
            &segment(
                Point {
                    x: pts[i - 1].x,
                    y: pts[i - 1].y,
                },
                Point {
                    x: pts[i].x,
                    y: pts[i].y,
                },
            ),
            n,
        )
    })
}

fn group_walls(graph: &LayoutGraph, model: &LayoutModel) -> Vec<Wall> {
    let mut out = Vec::new();
    for g in &graph.groups {
        let Some(b) = model.groups.get(&g.id) else {
            continue;
        };
        let Rect { x0, y0, x1, y1 } = rect_of(
            Point { x: b.x, y: b.y },
            Size {
                width: b.width,
                height: b.height,
            },
        );
        if let Some(t) = g.title {
            out.push(wall(rect_of(b.title, t)));
        }
        out.push(wall(Rect { x0, y0, x1, y1: y0 }));
        out.push(wall(Rect { x0, y0: y1, x1, y1 }));
        out.push(wall(Rect { x0, y0, x1: x0, y1 }));
        out.push(wall(Rect { x0: x1, y0, x1, y1 }));
    }
    out
}

/// `honourSides`: draws the edges of `model` (`layered`'s layout of
/// `graph`) that name a side again, in place, and returns it.
pub(crate) fn honour_sides(graph: &LayoutGraph, mut model: LayoutModel) -> LayoutModel {
    let m = graph.metrics.unwrap_or_default();
    let (todo, mut ends, mut sides) = to_draw(graph, &model);
    if graph.grid.is_some_and(truthy) || todo.is_empty() {
        return model;
    }
    spread(&mut ends, &mut sides, &m);
    let nodes: Vec<Rect> = model
        .nodes
        .values()
        .map(|b| {
            rect_of(
                Point { x: b.x, y: b.y },
                Size {
                    width: b.width,
                    height: b.height,
                },
            )
        })
        .collect();
    let mut walls: Vec<Wall> = nodes.iter().copied().map(wall).collect();
    let mut drawn: Vec<Point> = Vec::new();
    let mut labels: Vec<(Size, usize, Option<Vec<Point>>)> = Vec::new();
    for &(k, si, ti) in &todo {
        let e = &graph.edges[k];
        let (s, t) = (ends[si], ends[ti]);
        let was = model
            .edges
            .get(&e.id)
            .expect("layered placed every edge")
            .clone();
        let redrawn = route(
            e,
            &s,
            &t,
            &model,
            &walls,
            &m,
            graph.head_room.unwrap_or(0.0),
        );
        let kept = s.side == was.ports.0
            && t.side == was.ports.1
            && nodes
                .iter()
                .any(|n| through(&redrawn.0.points, n) && !through(&was.points, n));
        let (placed, seq) = if kept {
            (was, None)
        } else {
            (redrawn.0, Some(redrawn.1))
        };
        let pts = placed.points.clone();
        model.edges.set(&e.id, placed);
        drawn.extend(pts.iter().map(|p| Point { x: p.x, y: p.y }));
        if let Some(l) = e.label {
            labels.push((l, k, seq));
        }
        for i in 1..pts.len() {
            let r = segment(
                Point {
                    x: pts[i - 1].x,
                    y: pts[i - 1].y,
                },
                Point {
                    x: pts[i].x,
                    y: pts[i].y,
                },
            );
            walls.push(Wall {
                r: grown(&r, m.port_pitch / 2.0),
                a: Some(pts[i].h),
            });
        }
    }
    walls.extend(group_walls(graph, &model));
    for (size, k, seq) in labels {
        let id = &graph.edges[k].id;
        let Some(at) = model.edges.get(id).and_then(|r| r.label) else {
            continue;
        };
        let at = match &seq {
            Some(seq) => label_on(seq, at, size, &walls, m.port_pitch / 2.0),
            None => at,
        };
        if let Some(r) = model.edges.get_mut(id) {
            r.label = Some(at);
        }
        let b = rect_of(at, size);
        walls.push(wall(b));
        drawn.push(Point { x: b.x0, y: b.y0 });
        drawn.push(Point { x: b.x1, y: b.y1 });
    }
    grow_by(&mut model, &drawn, graph.diagram_padding.unwrap_or(0.0));
    super::end_labels(graph, &mut model, 0.0);
    model
}
