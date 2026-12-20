//! Ports `packages/core/src/layout/layered/ports.ts` (Mermaid 13.0.0): edge
//! ports in `layered` (D794). Before placement each end gets a side and the
//! offset across the flow `layered` holds it at; once placed, a facing end
//! whose side disagrees with where the other end landed makes the graph be
//! laid out again, up to 4 times (D841).

use super::super::types::{
    Dir, LayoutGraph, LayoutModel, LayoutModelEdge, LayoutModelNode, Point, PortSide, RoutePoint,
    Side,
};
use super::super::units::LayoutMetrics;
use super::end_markers::outward;
use super::layered::{jmax, jmin, js_order};
use crate::grid::hash::HashMap;

/// Where one end of an edge goes: its side, how far `layered` holds it off
/// the middle across the flow, and its way out: 0 along the flow, 1 out of
/// a side beside it, 2 back round.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PortPlan {
    pub side: Side,
    pub dx: f64,
    pub way: u8,
    pub offset: f64,
}

/// Each edge's two ends, source first.
pub(crate) type Plans = Vec<[Option<PortPlan>; 2]>;

/// The facing ends' sides, by `edge * 2 + end`.
pub(crate) type Sides = HashMap<usize, Side>;

fn flow_out(dir: Dir) -> Side {
    match dir {
        Dir::TB => Side::Bottom,
        Dir::BT => Side::Top,
        Dir::LR => Side::Right,
        Dir::RL => Side::Left,
    }
}

fn opposite(s: Side) -> Side {
    match s {
        Side::Top => Side::Bottom,
        Side::Bottom => Side::Top,
        Side::Left => Side::Right,
        Side::Right => Side::Left,
    }
}

fn vertical(dir: Dir) -> bool {
    matches!(dir, Dir::TB | Dir::BT)
}

/// An end in a list of ends: its plan (`k`, `end`), its node, its other
/// end's node, and where its row sorts.
#[derive(Clone, Copy, Debug)]
struct End {
    k: usize,
    end: usize,
    i: usize,
    o: usize,
    far: f64,
}

/// A JS `Map` keyed by `K`: insertion order.
struct Lists<K: PartialEq> {
    entries: Vec<(K, Vec<End>)>,
}

impl<K: PartialEq> Lists<K> {
    fn new() -> Self {
        Lists {
            entries: Vec::new(),
        }
    }

    fn add(&mut self, key: K, u: End) {
        match self.entries.iter_mut().find(|(k, _)| *k == key) {
            Some((_, list)) => list.push(u),
            None => self.entries.push((key, vec![u])),
        }
    }
}

/// The distinct rows of `list`, furthest from the other rank first.
fn rows(list: &[End]) -> Vec<f64> {
    let mut out: Vec<f64> = Vec::new();
    for u in list {
        if !out.iter().any(|&f| same_value_zero(f, u.far)) {
            out.push(u.far);
        }
    }
    out.sort_by(|a, b| js_order(a - b));
    out
}

fn same_value_zero(a: f64, b: f64) -> bool {
    a == b || (a.is_nan() && b.is_nan())
}

fn index_of(order: &[f64], v: f64) -> i64 {
    order.iter().position(|&f| f == v).map_or(-1, |p| p as i64)
}

/// Whether every end of `list` reaches one node.
fn one(list: &[End]) -> bool {
    list.iter().all(|u| u.o == list[0].o)
}

/// The plan of every end of `graph`'s edges with a port, or `None` where
/// none has one. `widen(i, room)` grows node `i`'s laid-out room.
pub(crate) fn plan_ports(
    graph: &LayoutGraph,
    ends: &[(usize, usize)],
    dir_of: &dyn Fn(usize) -> Dir,
    m: &LayoutMetrics,
    widen: &mut dyn FnMut(usize, f64),
    sides: Option<&Sides>,
) -> Option<Plans> {
    if !graph.edges.iter().any(|e| e.ports.is_some()) {
        return None;
    }
    let mut plans: Plans = vec![[None, None]; graph.edges.len()];
    let half = |i: usize| -> f64 {
        let b = &graph.nodes[i];
        (if vertical(dir_of(i)) {
            b.width
        } else {
            b.height
        }) / 2.0
    };
    let mut beside: Lists<(usize, usize, i8)> = Lists::new();
    let mut facing: Lists<usize> = Lists::new();
    let file = |plans: &mut Plans, beside: &mut Lists<(usize, usize, i8)>, u: End, end: usize| {
        let plan = plans[u.k][u.end].as_mut().expect("plan");
        let out = flow_out(dir_of(u.i));
        let flow = if end == 1 { opposite(out) } else { out };
        if plan.side == flow {
            return;
        }
        let back = plan.side == opposite(flow);
        plan.way = if back { 2 } else { 1 };
        let sign: i8 = if back {
            1
        } else if outward(plan.side).sign < 0.0 {
            -1
        } else {
            1
        };
        let v = if back {
            End {
                far: f64::NEG_INFINITY,
                ..u
            }
        } else {
            u
        };
        beside.add((u.i, end, sign), v);
    };
    let n = graph.nodes.len();
    for (k, e) in graph.edges.iter().enumerate() {
        let (s, t) = ends[k];
        if s == t || s >= n || t >= n {
            continue;
        }
        let Some(ports) = e.ports.as_ref() else {
            continue;
        };
        for (end, port) in [ports.source, ports.target].into_iter().enumerate() {
            let Some(port) = port else { continue };
            let (i, o) = if end == 1 { (t, s) } else { (s, t) };
            let dir = dir_of(i);
            let far = if (end == 1) == matches!(dir, Dir::BT | Dir::RL) {
                port.offset
            } else {
                -port.offset
            };
            plans[k][end] = Some(PortPlan {
                side: Side::Top,
                dx: 0.0,
                way: 0,
                offset: port.offset,
            });
            let u = End { k, end, i, o, far };
            let side = sides
                .and_then(|m| m.get(&(2 * k + end)).copied())
                .or(match port.side {
                    PortSide::Facing => None,
                    PortSide::Side(s) => Some(s),
                });
            if side.is_none() && vertical(dir) {
                facing.add(2 * i + end, u);
                continue;
            }
            plans[k][end].as_mut().expect("plan").side = side.unwrap_or(if end == 1 {
                opposite(flow_out(dir))
            } else {
                flow_out(dir)
            });
            file(&mut plans, &mut beside, u, end);
        }
    }
    for (key, list) in &facing.entries {
        let order = rows(list);
        let left = if one(list) {
            0
        } else {
            (order.len() >> 1) as i64
        };
        for &u in list {
            plans[u.k][u.end].as_mut().expect("plan").side = if index_of(&order, u.far) < left {
                Side::Left
            } else {
                Side::Right
            };
            file(&mut plans, &mut beside, u, key & 1);
        }
    }
    for ((_, _, sign), list) in &beside.entries {
        let order = rows(list);
        let sign = *sign as f64;
        for u in list {
            let step = order.len() as i64 - 1 - index_of(&order, u.far);
            plans[u.k][u.end].as_mut().expect("plan").dx =
                sign * (half(u.i) + m.corner + step as f64 * m.port_pitch);
        }
        widen(
            list[0].i,
            2.0 * m.corner + (order.len() as f64 - 1.0) * m.port_pitch,
        );
    }
    for (k, pair) in plans.iter_mut().enumerate() {
        for (end, plan) in pair.iter_mut().enumerate() {
            if let Some(plan) = plan {
                if plan.way == 0 {
                    let i = if end == 1 { ends[k].1 } else { ends[k].0 };
                    plan.dx = plan.offset - half(i);
                }
            }
        }
    }
    Some(plans)
}

/// The point on `side` of box `b`, `offset` from its top or left.
fn on(b: &LayoutModelNode, side: Side, offset: f64) -> Point {
    let o = outward(side);
    let mut p = Point {
        x: b.x - b.width / 2.0 + offset,
        y: b.y - b.height / 2.0 + offset,
    };
    if o.x {
        p.x = b.x + (o.sign * b.width) / 2.0;
    } else {
        p.y = b.y + (o.sign * b.height) / 2.0;
    }
    p
}

/// The points from the port of `plan` on box `b` to `q`, first to last.
fn lead(plan: &PortPlan, b: &LayoutModelNode, q: Point, m: &LayoutMetrics) -> Vec<Point> {
    let p = on(b, plan.side, plan.offset);
    let o = outward(plan.side);
    if plan.way == 1 {
        let mid = if o.x {
            Point { x: q.x, y: p.y }
        } else {
            Point { x: p.x, y: q.y }
        };
        return vec![p, mid, q];
    }
    let stub = if o.x {
        Point {
            x: p.x + o.sign * m.corner,
            y: p.y,
        }
    } else {
        Point {
            x: p.x,
            y: p.y + o.sign * m.corner,
        }
    };
    let turn = if o.x {
        Point { x: stub.x, y: q.y }
    } else {
        Point { x: q.x, y: stub.y }
    };
    vec![p, stub, turn, q]
}

/// Puts the ends of `edge` with a plan on their ports.
pub(crate) fn port_ends(
    edge: &mut LayoutModelEdge,
    pair: &[Option<PortPlan>; 2],
    boxes: [&LayoutModelNode; 2],
    m: &LayoutMetrics,
) {
    let [s, t] = pair;
    let s_way = s.is_some_and(|p| p.way != 0);
    let t_way = t.is_some_and(|p| p.way != 0);
    if s_way || t_way {
        let mut pts: Vec<Point> = edge
            .points
            .iter()
            .map(|p| Point { x: p.x, y: p.y })
            .collect();
        if let (Some(s), true) = (s, s_way) {
            let mut l = lead(s, boxes[0], pts[0], m);
            l.pop();
            l.extend_from_slice(&pts);
            pts = l;
        }
        if let (Some(t), true) = (t, t_way) {
            let last = *pts.last().expect("route");
            let mut l = lead(t, boxes[1], last, m);
            l.reverse();
            pts.extend_from_slice(&l[1..]);
        }
        edge.points = pts
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let q = pts[if i > 0 { i - 1 } else { 1 }];
                RoutePoint {
                    x: p.x,
                    y: p.y,
                    h: (q.y - p.y).abs() < 1e-9,
                }
            })
            .collect();
    }
    if let Some(s) = s {
        edge.ports.0 = s.side;
    }
    if let Some(t) = t {
        edge.ports.1 = t.side;
    }
}

/// The sides of every facing end, from where `box_of` placed the nodes,
/// when one of them is not the side its plan took; else `None`.
pub(crate) fn misfits(
    graph: &LayoutGraph,
    plans: &Plans,
    ends: &[(usize, usize)],
    dir_of: &dyn Fn(usize) -> Dir,
    box_of: &dyn Fn(usize) -> LayoutModelNode,
) -> Option<Sides> {
    let mut facing: Lists<usize> = Lists::new();
    let mut keyed: Vec<(usize, End)> = Vec::new();
    for (k, pair) in plans.iter().enumerate() {
        for (end, plan) in pair.iter().enumerate() {
            let (s, t) = ends[k];
            let i = if end == 1 { t } else { s };
            let Some(_) = plan else { continue };
            let port =
                graph.edges[k].ports.as_ref().and_then(
                    |p| {
                        if end == 1 {
                            p.target
                        } else {
                            p.source
                        }
                    },
                );
            if !matches!(port, Some(p) if p.side == PortSide::Facing) {
                continue;
            }
            let u = End {
                k,
                end,
                i,
                o: if end == 1 { s } else { t },
                far: 0.0,
            };
            facing.add(2 * i + end, u);
            keyed.push((2 * k + end, u));
        }
    }
    let mut want: Sides = HashMap::default();
    let mut wrong = 0;
    for (key, u) in keyed {
        let list = &facing
            .entries
            .iter()
            .find(|(k, _)| *k == 2 * u.i + (key & 1))
            .expect("listed")
            .1;
        let offset = plans[u.k][u.end].expect("plan").offset;
        let row: Vec<&End> = list
            .iter()
            .filter(|v| plans[v.k][v.end].expect("plan").offset == offset)
            .collect();
        let mut sum = 0.0;
        for v in &row {
            sum += box_of(v.o).x;
        }
        let mid = sum / row.len() as f64;
        let side = if (vertical(dir_of(u.i)) && one(list)) || mid >= box_of(u.i).x {
            Side::Right
        } else {
            Side::Left
        };
        want.insert(key, side);
        if side != plans[u.k][u.end].expect("plan").side {
            wrong += 1;
        }
    }
    (wrong > 0).then_some(want)
}

/// Grows the drawing where the route points reach into its `margin`,
/// moving everything over.
pub(crate) fn grow(model: &mut LayoutModel, margin: f64) {
    let drawn: Vec<Point> = model
        .edges
        .values()
        .flat_map(|e| e.points.iter().map(|p| Point { x: p.x, y: p.y }))
        .collect();
    grow_by(model, &drawn, margin);
}

/// `grow` of `ports.ts`: grows the drawing where the `drawn` points reach
/// into its `margin`, moving everything over.
pub(crate) fn grow_by(model: &mut LayoutModel, drawn: &[Point], margin: f64) {
    let mut min = [f64::INFINITY; 2];
    let mut max = [f64::NEG_INFINITY; 2];
    for p in drawn {
        min[0] = jmin(min[0], p.x);
        min[1] = jmin(min[1], p.y);
        max[0] = jmax(max[0], p.x);
        max[1] = jmax(max[1], p.y);
    }
    let dx = jmax(0.0, margin - min[0]);
    let dy = jmax(0.0, margin - min[1]);
    model.width = jmax(model.width, max[0] + margin) + dx;
    model.height = jmax(model.height, max[1] + margin) + dy;
    // `!dx && !dy`: NaN counts as no move too.
    let none = |v: f64| v == 0.0 || v.is_nan();
    if none(dx) && none(dy) {
        return;
    }
    for n in model.nodes.values_mut() {
        n.x += dx;
        n.y += dy;
    }
    for g in model.groups.values_mut() {
        g.x += dx;
        g.y += dy;
        g.title.x += dx;
        g.title.y += dy;
    }
    for e in model.edges.values_mut() {
        for p in e.points.iter_mut() {
            p.x += dx;
            p.y += dy;
        }
        if let Some(l) = e.label.as_mut() {
            l.x += dx;
            l.y += dy;
        }
    }
}
