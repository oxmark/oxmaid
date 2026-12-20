//! `adapter.ts`, `placeholderRoutes.ts` and `endLabels.ts`: a [`LayoutGraph`] into the
//! engine's [`Data`], and the laid-out data back into a [`LayoutModel`].

use crate::grid::hash::{HashMap, HashSet};

use super::direction::lr_transform::left_title_band_width;
use super::helpers::{nested_title_band, top_lane_horizontal_padding, top_lane_title_band_height};
use super::lane_fit::{is_placed, shift_beyond};
use super::lanes::LaneModel;
use super::{jmax, jmin, Axis, Data, Edge, Node, Rect, Tuning};
use crate::v13::core::layout::check::{check_graph, check_group_title, check_label_sizes, Extra};
use crate::v13::core::layout::js_number;
use crate::v13::core::layout::types::{
    Dir, EndMarker, IdMap, LayoutError, LayoutGraph, LayoutModel, LayoutModelEdge,
    LayoutModelGroup, LayoutModelNode, Point, RoutePoint, Side, Size,
};

/// `toLayoutData`.
pub(crate) fn to_layout_data(graph: &LayoutGraph, tuning: Tuning) -> Result<Data, LayoutError> {
    check_graph(
        graph,
        &Extra {
            node: None,
            group: Some(&check_group_title),
            edge: Some(&check_label_sizes),
            routed: false,
        },
    )?;
    if let Some(grid) = graph.grid {
        return Err(LayoutError::new(format!(
            "layout: grid is not supported by swimlane, got {}",
            js_number(grid)
        )));
    }
    let mut nodes: Vec<Node> = Vec::with_capacity(graph.groups.len() + graph.nodes.len());
    for g in graph.groups.iter().rev() {
        nodes.push(Node {
            id: g.id.clone(),
            is_group: true,
            padding: Some(jmax(g.padding.left, g.padding.right)),
            padding_box: Some(g.padding),
            parent_id: g.parent.clone(),
            title_size: g.title,
            ..Node::default()
        });
    }
    for n in &graph.nodes {
        nodes.push(Node {
            id: n.id.clone(),
            width: Some(n.width),
            height: Some(n.height),
            parent_id: n.parent.clone(),
            shape: n.shape.clone(),
            ..Node::default()
        });
    }
    let edges = graph
        .edges
        .iter()
        .map(|e| Edge {
            id: e.id.clone(),
            start: e.source.clone(),
            end: e.target.clone(),
            label: e.label,
            ..Edge::default()
        })
        .collect();
    Ok(Data {
        nodes,
        edges,
        direction: graph.direction,
        lane_order: None,
        fixed_ranks: None,
        node_spacing: graph.spacing.node,
        rank_spacing: graph.spacing.rank,
        tuning,
    })
}

fn edge_of(n: &Node, axis: Axis, far: bool) -> f64 {
    let half = n.size(axis).unwrap_or(0.0) / 2.0;
    n.at(axis).unwrap_or(0.0) + if far { half } else { -half }
}

fn place_empty_lanes(data: &mut Data, lane_order: &[String]) {
    let mut by_id: HashMap<&str, usize> = HashMap::default();
    for (i, n) in data.nodes.iter().enumerate() {
        by_id.insert(n.id.as_str(), i);
    }
    let lanes: Vec<usize> = lane_order
        .iter()
        .filter_map(|id| by_id.get(id.as_str()).copied())
        .collect();
    if lanes.iter().all(|&l| is_placed(&data.nodes[l])) {
        return;
    }
    let sideways = data.direction.runs_across();
    let cross = if sideways { Axis::Y } else { Axis::X };
    let flow = cross.other();
    let reference = lanes.iter().copied().find(|&l| is_placed(&data.nodes[l]));
    let band = if sideways {
        left_title_band_width(lanes.iter().map(|&l| &data.nodes[l]))
    } else {
        0.0
    };
    let flow_size = match reference {
        Some(r) => {
            let n = &data.nodes[r];
            (if sideways { n.width } else { n.height }).unwrap_or(0.0)
        }
        None => 2.0 * 36.0 + band,
    };
    let flow_centre = match reference {
        Some(r) => data.nodes[r].at(flow).unwrap_or(0.0),
        None => flow_size / 2.0,
    };
    let mut at = reference.map_or(0.0, |r| edge_of(&data.nodes[r], cross, false));
    for l in lanes {
        if is_placed(&data.nodes[l]) {
            at = edge_of(&data.nodes[l], cross, true);
            continue;
        }
        let pad = top_lane_horizontal_padding(&data.nodes[l]);
        let size = jmax(
            2.0 * pad,
            data.nodes[l].title_size.map_or(0.0, |t| t.width) + 2.0 * pad,
        );
        shift_beyond(data, cross, at, size);
        let lane = &mut data.nodes[l];
        lane.set_at(cross, Some(at + size / 2.0));
        lane.set_at(flow, Some(flow_centre));
        lane.width = Some(if sideways { flow_size } else { size });
        lane.height = Some(if sideways { size } else { flow_size });
        let w = lane.width.unwrap_or(0.0);
        let h = lane.height.unwrap_or(0.0);
        let left = lane.x.unwrap_or(0.0) - w / 2.0;
        let top = lane.y.unwrap_or(0.0) - h / 2.0;
        lane.group_title_rect = Some(if sideways {
            Rect {
                left,
                right: left + band,
                top,
                bottom: top + h,
            }
        } else {
            Rect {
                left,
                right: left + w,
                top,
                bottom: top + top_lane_title_band_height(lane),
            }
        });
        at += size;
    }
}

fn box_of(n: Option<&Node>) -> LayoutModelNode {
    let n = n.cloned().unwrap_or_default();
    LayoutModelNode {
        x: n.x.unwrap_or(0.0),
        y: n.y.unwrap_or(0.0),
        width: n.width.unwrap_or(0.0),
        height: n.height.unwrap_or(0.0),
    }
}

fn side_of(b: &LayoutModelNode, p: Point) -> Side {
    let d = [
        (Side::Top, (p.y - (b.y - b.height / 2.0)).abs()),
        (Side::Bottom, (p.y - (b.y + b.height / 2.0)).abs()),
        (Side::Left, (p.x - (b.x - b.width / 2.0)).abs()),
        (Side::Right, (p.x - (b.x + b.width / 2.0)).abs()),
    ];
    let mut best = d[0];
    for s in &d[1..] {
        if s.1 < best.1 {
            best = *s;
        }
    }
    best.0
}

fn holds(by_id: &HashMap<&str, usize>, nodes: &[Node], group: &str, id: &str) -> bool {
    let mut seen: HashSet<&str> = HashSet::default();
    let mut p = by_id.get(id).and_then(|&i| nodes[i].parent());
    while let Some(pid) = p.filter(|pid| !seen.contains(pid)) {
        if pid == group {
            return true;
        }
        seen.insert(pid);
        p = by_id.get(pid).and_then(|&i| nodes[i].parent());
    }
    false
}

/// A placed route before it becomes a [`LayoutModelEdge`].
struct Placed {
    points: Vec<RoutePoint>,
    ports: (Side, Side),
    label: Option<Point>,
}

fn rp(x: f64, y: f64, h: bool) -> RoutePoint {
    RoutePoint { x, y, h }
}

/// `placeholderRoute` (`placeholderRoutes.ts`): a stand-in for routes the engine leaves
/// empty, or that join a group to something inside it.
fn placeholder_route(
    s: &LayoutModelNode,
    t: &LayoutModelNode,
    flow_vertical: bool,
    self_loop: bool,
) -> (Vec<RoutePoint>, (Side, Side)) {
    struct Sides {
        left: f64,
        right: f64,
        top: f64,
        bottom: f64,
    }
    let sides = |b: &LayoutModelNode| Sides {
        left: b.x - b.width / 2.0,
        right: b.x + b.width / 2.0,
        top: b.y - b.height / 2.0,
        bottom: b.y + b.height / 2.0,
    };
    if self_loop {
        let right = sides(s).right;
        let dy = s.height / 4.0;
        return (
            vec![
                rp(right, s.y - dy, true),
                rp(right + 10.0, s.y - dy, true),
                rp(right + 10.0, s.y + dy, false),
                rp(right, s.y + dy, true),
            ],
            (Side::Right, Side::Right),
        );
    }
    let a = sides(s);
    let b = sides(t);
    let apart_y = b.top >= a.bottom || a.top >= b.bottom;
    let apart_x = b.left >= a.right || a.left >= b.right;
    if apart_y && (flow_vertical || !apart_x) {
        let down = b.top >= a.bottom;
        let y0 = if down { a.bottom } else { a.top };
        let y1 = if down { b.top } else { b.bottom };
        let ports = if down {
            (Side::Bottom, Side::Top)
        } else {
            (Side::Top, Side::Bottom)
        };
        if (s.x - t.x).abs() < 0.5 {
            return (vec![rp(s.x, y0, false), rp(s.x, y1, false)], ports);
        }
        let mid = (y0 + y1) / 2.0;
        return (
            vec![
                rp(s.x, y0, false),
                rp(s.x, mid, false),
                rp(t.x, mid, true),
                rp(t.x, y1, false),
            ],
            ports,
        );
    }
    if apart_x {
        let right = b.left >= a.right;
        let x0 = if right { a.right } else { a.left };
        let x1 = if right { b.left } else { b.right };
        let ports = if right {
            (Side::Right, Side::Left)
        } else {
            (Side::Left, Side::Right)
        };
        if (s.y - t.y).abs() < 0.5 {
            return (vec![rp(x0, s.y, true), rp(x1, s.y, true)], ports);
        }
        let mid = (x0 + x1) / 2.0;
        return (
            vec![
                rp(x0, s.y, true),
                rp(mid, s.y, true),
                rp(mid, t.y, false),
                rp(x1, t.y, true),
            ],
            ports,
        );
    }
    let inner_is_s = s.width * s.height <= t.width * t.height;
    let inner = if inner_is_s { s } else { t };
    let outer_top = jmin(a.top, b.top);
    let inner_top = jmax(a.top, b.top);
    let (y0, y1) = if inner_is_s {
        (inner_top, outer_top)
    } else {
        (outer_top, inner_top)
    };
    (
        vec![rp(inner.x, y0, false), rp(inner.x, y1, false)],
        (Side::Top, Side::Top),
    )
}

fn routes(graph: &LayoutGraph, data: &Data) -> IdMap<Placed> {
    let mut by_id: HashMap<&str, usize> = HashMap::default();
    for (i, n) in data.nodes.iter().enumerate() {
        by_id.insert(n.id.as_str(), i);
    }
    let node = |id: &str| by_id.get(id).map(|&i| &data.nodes[i]);
    let flow_vertical = matches!(data.direction, Dir::TB | Dir::BT);
    let mut edge_by_id: HashMap<&str, usize> = HashMap::default();
    for (i, e) in data.edges.iter().enumerate() {
        edge_by_id.insert(e.id.as_str(), i);
    }
    let mut out: IdMap<Placed> = IdMap::with_capacity(graph.edges.len());
    for e in &graph.edges {
        let s = box_of(node(&e.source));
        let t = box_of(node(&e.target));
        let own = edge_by_id.get(e.id.as_str()).map(|&i| &data.edges[i]);
        let all = own.map_or(&[][..], |o| o.pts());
        let mut routed: Vec<super::Pt> = Vec::with_capacity(all.len());
        for (i, p) in all.iter().enumerate() {
            if i == 0 || (p.x - all[i - 1].x).abs() + (p.y - all[i - 1].y).abs() > 1e-6 {
                routed.push(*p);
            }
        }
        let nested = holds(&by_id, &data.nodes, &e.source, &e.target)
            || holds(&by_id, &data.nodes, &e.target, &e.source);
        let (points, ports) = if routed.len() < 2 || nested {
            placeholder_route(&s, &t, flow_vertical, e.source == e.target)
        } else {
            let points: Vec<RoutePoint> = routed
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    let prev = if i > 0 { routed[i - 1] } else { routed[i + 1] };
                    rp(p.x, p.y, (prev.x - p.x).abs() >= 0.5)
                })
                .collect();
            let first = Point {
                x: points[0].x,
                y: points[0].y,
            };
            let last = points[points.len() - 1];
            let ports = (
                side_of(&s, first),
                side_of(
                    &t,
                    Point {
                        x: last.x,
                        y: last.y,
                    },
                ),
            );
            (points, ports)
        };
        let label = own
            .and_then(|o| o.label_node_id.as_deref())
            .filter(|l| !l.is_empty())
            .and_then(node)
            .map(|l| Point {
                x: l.x.unwrap_or(0.0),
                y: l.y.unwrap_or(0.0),
            });
        out.set(
            &e.id,
            Placed {
                points,
                ports,
                label,
            },
        );
    }
    out
}

fn title_of(g: &Node, is_lane: bool) -> Point {
    if let Some(r) = g.group_title_rect {
        return Point {
            x: (r.left + r.right) / 2.0,
            y: (r.top + r.bottom) / 2.0,
        };
    }
    let top = g.y.unwrap_or(0.0) - g.height.unwrap_or(0.0) / 2.0;
    let band = if is_lane {
        top_lane_title_band_height(g)
    } else {
        nested_title_band(g)
    };
    Point {
        x: g.x.unwrap_or(0.0),
        y: top + band / 2.0,
    }
}

fn translate(model: &mut LayoutModel, dx: f64, dy: f64) {
    let mv = |p: Point| Point {
        x: p.x + dx,
        y: p.y + dy,
    };
    for b in model.nodes.values_mut() {
        b.x += dx;
        b.y += dy;
    }
    for g in model.groups.values_mut() {
        g.x += dx;
        g.y += dy;
    }
    for g in model.groups.values_mut() {
        g.title = mv(g.title);
    }
    for e in model.edges.values_mut() {
        for p in e.points.iter_mut() {
            p.x += dx;
            p.y += dy;
        }
        e.label = e.label.map(mv);
        e.start_label = e.start_label.map(mv);
        e.end_label = e.end_label.map(mv);
    }
}

fn extent(graph: &LayoutGraph, model: &LayoutModel) -> [f64; 4] {
    let (mut x0, mut y0, mut x1, mut y1) = (
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    );
    let mut take = |x: f64, y: f64, s: Option<Size>| {
        let (w, h) = s.map_or((0.0, 0.0), |s| (s.width, s.height));
        x0 = jmin(x0, x - w / 2.0);
        x1 = jmax(x1, x + w / 2.0);
        y0 = jmin(y0, y - h / 2.0);
        y1 = jmax(y1, y + h / 2.0);
    };
    for b in model.nodes.values() {
        take(
            b.x,
            b.y,
            Some(Size {
                width: b.width,
                height: b.height,
            }),
        );
    }
    for g in model.groups.values() {
        take(
            g.x,
            g.y,
            Some(Size {
                width: g.width,
                height: g.height,
            }),
        );
    }
    for e in &graph.edges {
        let Some(placed) = model.edges.get(&e.id) else {
            continue;
        };
        for p in &placed.points {
            take(p.x, p.y, None);
        }
        if let Some(l) = placed.label {
            take(l.x, l.y, e.label);
        }
        if let Some(l) = placed.start_label {
            take(l.x, l.y, e.start_label);
        }
        if let Some(l) = placed.end_label {
            take(l.x, l.y, e.end_label);
        }
    }
    if x0 == f64::INFINITY {
        [0.0, 0.0, 0.0, 0.0]
    } else {
        [x0, y0, x1, y1]
    }
}

/// `toLayoutModel`.
pub(crate) fn to_layout_model(graph: &LayoutGraph, mut data: Data) -> LayoutModel {
    let order = data.lane_order.clone().unwrap_or_default();
    place_empty_lanes(&mut data, &order);
    let lanes = LaneModel::new(&data.nodes);
    let mut by_id: HashMap<&str, usize> = HashMap::default();
    for (i, n) in data.nodes.iter().enumerate() {
        by_id.insert(n.id.as_str(), i);
    }
    let mut nodes = IdMap::with_capacity(graph.nodes.len());
    for n in &graph.nodes {
        nodes.set(
            &n.id,
            box_of(by_id.get(n.id.as_str()).map(|&i| &data.nodes[i])),
        );
    }
    let placed = routes(graph, &data);
    let mut edges = IdMap::with_capacity(placed.len());
    for (id, p) in placed.iter() {
        edges.set(
            id,
            LayoutModelEdge {
                points: p.points.clone(),
                label: p.label,
                start_label: None,
                end_label: None,
                ports: p.ports,
                curve: None,
                radius: None,
            },
        );
    }
    let mut groups = IdMap::default();
    for g in data.nodes.iter().filter(|n| n.is_group) {
        let b = box_of(Some(g));
        groups.set(
            &g.id,
            LayoutModelGroup {
                x: b.x,
                y: b.y,
                width: b.width,
                height: b.height,
                title: title_of(g, lanes.is_lane(&g.id)),
            },
        );
    }
    let mut model = LayoutModel {
        width: 0.0,
        height: 0.0,
        nodes,
        edges,
        groups,
        direction: graph.direction,
    };
    place_end_labels(graph, &mut model);
    let [x0, y0, x1, y1] = extent(graph, &model);
    let pad = graph.diagram_padding.unwrap_or(0.0);
    translate(&mut model, pad - x0, pad - y0);
    model.width = x1 - x0 + 2.0 * pad;
    model.height = y1 - y0 + 2.0 * pad;
    model
}

#[derive(Clone, Copy)]
struct Box4 {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

fn rect_of(c: Point, s: Size) -> Box4 {
    Box4 {
        x0: c.x - s.width / 2.0,
        y0: c.y - s.height / 2.0,
        x1: c.x + s.width / 2.0,
        y1: c.y + s.height / 2.0,
    }
}

fn hits(a: &Box4, b: &Box4) -> bool {
    let e = 1e-6;
    a.x0 < b.x1 - e && b.x0 < a.x1 - e && a.y0 < b.y1 - e && b.y0 < a.y1 - e
}

/// `OUTWARD[side]`: the axis is x for left/right, and the sign points away from the box.
fn outward(side: Side) -> (Axis, f64) {
    match side {
        Side::Top => (Axis::Y, -1.0),
        Side::Bottom => (Axis::Y, 1.0),
        Side::Left => (Axis::X, -1.0),
        Side::Right => (Axis::X, 1.0),
    }
}

fn get(p: Point, axis: Axis) -> f64 {
    match axis {
        Axis::X => p.x,
        Axis::Y => p.y,
    }
}

fn marker_rect(end: RoutePoint, side: Side, m: EndMarker) -> Box4 {
    let (axis, sign) = outward(side);
    let mut c = Point { x: end.x, y: end.y };
    match axis {
        Axis::X => c.x += sign * m.length / 2.0,
        Axis::Y => c.y += sign * m.length / 2.0,
    }
    let size = match axis {
        Axis::X => Size {
            width: m.length,
            height: m.width,
        },
        Axis::Y => Size {
            width: m.width,
            height: m.length,
        },
    };
    rect_of(c, size)
}

fn end_label_at(
    points: &[RoutePoint],
    side: Side,
    size: Size,
    along: f64,
    across: f64,
    walls: &[Box4],
    taken: &[Box4],
) -> Point {
    let p = Point {
        x: points[0].x,
        y: points[0].y,
    };
    let (axis, sign) = outward(side);
    let cross = axis.other();
    let mut lean = 0.0;
    for q in points {
        let d = get(Point { x: q.x, y: q.y }, cross) - get(p, cross);
        if d.abs() > 1e-6 {
            lean = super::sign(d);
            break;
        }
    }
    let (deep, wide) = match axis {
        Axis::X => (size.width, size.height),
        Axis::Y => (size.height, size.width),
    };
    let at = |away: f64, push: f64| {
        let out = get(p, axis) + sign * (along + push + deep / 2.0);
        let off = get(p, cross) + away * (across + wide / 2.0);
        match axis {
            Axis::X => Point { x: out, y: off },
            Axis::Y => Point { x: off, y: out },
        }
    };
    let push_for = |away: f64| -> Option<f64> {
        let mut push = 0.0;
        for _ in 0..=taken.len() {
            let r = rect_of(at(away, push), size);
            if walls.iter().any(|w| hits(&r, w)) {
                return None;
            }
            let Some(hit) = taken.iter().find(|t| hits(&r, t)) else {
                return Some(push);
            };
            let (lo, hi) = match axis {
                Axis::X => ((r.x0, hit.x0), (r.x1, hit.x1)),
                Axis::Y => ((r.y0, hit.y0), (r.y1, hit.y1)),
            };
            push += if sign > 0.0 { hi.1 - lo.0 } else { hi.0 - lo.1 };
        }
        None
    };
    let first = if lean > 0.0 { -1.0 } else { 1.0 };
    let a = push_for(first);
    let b = push_for(-first);
    if let Some(a) = a {
        if b.is_none_or(|b| a <= b) {
            return at(first, a);
        }
    }
    if let Some(b) = b {
        return at(-first, b);
    }
    at(first, 0.0)
}

/// `placeEndLabels` (`endLabels.ts`).
fn place_end_labels(graph: &LayoutGraph, model: &mut LayoutModel) {
    if !graph
        .edges
        .iter()
        .any(|e| e.start_label.is_some() || e.end_label.is_some())
    {
        return;
    }
    let m = graph.metrics.unwrap_or_default();
    let head_room = graph.head_room.unwrap_or(0.0);
    let mut walls: Vec<Box4> = model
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
    for g in &graph.groups {
        if let (Some(t), Some(placed)) = (g.title, model.groups.get(&g.id)) {
            walls.push(rect_of(placed.title, t));
        }
    }
    let mut taken: Vec<Box4> = Vec::new();
    for e in &graph.edges {
        let Some(placed) = model.edges.get(&e.id) else {
            continue;
        };
        if placed.points.len() < 2 {
            continue;
        }
        if let (Some(l), Some(at)) = (e.label, placed.label) {
            taken.push(rect_of(at, l));
        }
        if let Some(mk) = e.start_marker {
            taken.push(marker_rect(placed.points[0], placed.ports.0, mk));
        }
        if let Some(mk) = e.end_marker {
            taken.push(marker_rect(
                placed.points[placed.points.len() - 1],
                placed.ports.1,
                mk,
            ));
        }
    }
    for e in &graph.edges {
        let Some(placed) = model.edges.get(&e.id) else {
            continue;
        };
        if placed.points.len() < 2 {
            continue;
        }
        let points = placed.points.clone();
        let ports = placed.ports;
        let mut start = None;
        let mut end = None;
        if let Some(size) = e.start_label {
            let at = end_label_at(
                &points,
                ports.0,
                size,
                m.end_label_along,
                m.end_label_across,
                &walls,
                &taken,
            );
            start = Some(at);
            taken.push(rect_of(at, size));
        }
        if let Some(size) = e.end_label {
            let back: Vec<RoutePoint> = points.iter().rev().copied().collect();
            let at = end_label_at(
                &back,
                ports.1,
                size,
                m.end_label_along + head_room,
                m.end_label_across,
                &walls,
                &taken,
            );
            end = Some(at);
            taken.push(rect_of(at, size));
        }
        let placed = model.edges.get_mut(&e.id).expect("placed edge");
        if start.is_some() {
            placed.start_label = start;
        }
        if end.is_some() {
            placed.end_label = end;
        }
    }
}
