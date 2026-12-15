//! `routeEdgesOrthogonal` (`orthogonalRouter/router.ts`): ports on node
//! sides, a pipe grid around obstacles, A* over it, and track assignment.

use super::{js_sort, num_ord, pt, sign, LNode, LaneModel, Layout, Pt};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

const EPS: f64 = 1e-6;
const NODE_PADDING: f64 = 8.0;
const HORIZONTAL_PIPE_MARGIN: f64 = 15.0;
const VERTICAL_PIPE_MARGIN: f64 = 15.0;
const ROUTING_MARGIN: f64 = 25.0;
const ANCHOR_OFFSET: f64 = 20.0;
const TRACK_SPACING: f64 = 10.0;
const CROSSING_PENALTY: f64 = 1000.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub(super) enum Side {
    Top,
    Bottom,
    Left,
    Right,
}

impl Side {
    fn vertical(self) -> bool {
        matches!(self, Side::Top | Side::Bottom)
    }
    fn name(self) -> &'static str {
        match self {
            Side::Top => "top",
            Side::Bottom => "bottom",
            Side::Left => "left",
            Side::Right => "right",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Orient {
    H,
    V,
}

#[derive(Clone, Debug)]
struct SegRef {
    edge: usize,
    seg: usize,
    from: f64,
    to: f64,
}

#[derive(Clone, Debug)]
struct Track {
    index: usize,
    segments: Vec<SegRef>,
}

#[derive(Clone, Debug)]
struct Pipe {
    orientation: Orient,
    coord: f64,
    tracks: Vec<Track>,
}

#[derive(Clone, Debug)]
struct Routed {
    edge: usize,
    seg: usize,
    orientation: Orient,
    pipe: usize,
    track: usize,
    from: f64,
    to: f64,
}

#[derive(Clone, Copy, Debug)]
struct Obstacle<'a> {
    id: &'a str,
    min_x: f64,
    min_y: f64,
    max_x: f64,
    max_y: f64,
    visual_x_half: f64,
}

#[derive(Clone, Debug)]
struct SideInfo {
    edge: usize,
    src: String,
    dst: String,
    src_side: Side,
    dst_side: Side,
    abs_dx: f64,
    abs_dy: f64,
    dx_sign: f64,
    dy_sign: f64,
}

fn choose_side(node: &LNode, target: Pt, fallback: Side) -> Side {
    let cx = node.x.unwrap_or(0.0);
    let cy = node.y.unwrap_or(0.0);
    let dx = target.x - cx;
    let dy = target.y - cy;
    let (adx, ady) = (dx.abs(), dy.abs());
    if adx < EPS && ady < EPS {
        return fallback;
    }
    if ady > EPS && ady * 3.0 >= adx {
        return if dy > 0.0 { Side::Bottom } else { Side::Top };
    }
    if adx > EPS {
        return if dx > 0.0 { Side::Right } else { Side::Left };
    }
    fallback
}

fn drawn_size(node: &LNode, fallback: f64) -> (f64, f64) {
    (
        node.width.unwrap_or(fallback),
        node.height.unwrap_or(fallback),
    )
}

fn port_for_side(node: &LNode, side: Side) -> Pt {
    let (w, h) = drawn_size(node, 10.0);
    let cx = node.x.unwrap_or(0.0);
    let cy = node.y.unwrap_or(0.0);
    match side {
        Side::Top => pt(cx, cy - h / 2.0),
        Side::Bottom => pt(cx, cy + h / 2.0),
        Side::Left => pt(cx - w / 2.0, cy),
        Side::Right => pt(cx + w / 2.0, cy),
    }
}

struct Line {
    orient: Orient,
    coord: f64,
    from: f64,
    to: f64,
}

fn shared_endpoint(line: &Line, next: &Line) -> f64 {
    if (line.to - next.from).abs() < EPS || (line.to - next.to).abs() < EPS {
        line.to
    } else {
        line.from
    }
}

fn point_on(line: &Line, along: f64) -> Pt {
    if line.orient == Orient::V {
        pt(line.coord, along)
    } else {
        pt(along, line.coord)
    }
}

fn key(x: f64, y: f64) -> String {
    format!("{},{}", to_fixed1(x), to_fixed1(y))
}

/// `Number.prototype.toFixed(1)`.
fn to_fixed1(v: f64) -> String {
    let s = format!("{v:.1}");
    if s == "-0.0" {
        "0.0".into()
    } else {
        s
    }
}

#[allow(clippy::too_many_lines, clippy::cognitive_complexity)]
pub(super) fn route_edges_orthogonal(layout: &mut Layout, direction: &str) {
    let nodes = &layout.nodes;
    // Routed edges: every edge but the layout-only ones.
    let edge_ix: Vec<usize> = layout
        .edges
        .iter()
        .enumerate()
        .filter(|(_, e)| !e.is_layout_only)
        .map(|(i, _)| i)
        .collect();
    let edges: Vec<&super::LEdge> = edge_ix.iter().map(|&i| &layout.edges[i]).collect();
    let mut node_by_id: HashMap<&str, &LNode> = HashMap::new();
    for n in nodes {
        node_by_id.insert(n.id.as_str(), n);
    }
    let is_lr = direction == "LR";
    let model = LaneModel::new(nodes);
    let mut lane_by_node: HashMap<&str, &str> = HashMap::new();
    for group in nodes.iter().filter(|n| model.is_lane(&n.id)) {
        // assignLane: depth first, children in node order.
        fn assign<'a>(
            n: &'a LNode,
            lane: &'a str,
            nodes: &'a [LNode],
            out: &mut HashMap<&'a str, &'a str>,
        ) {
            out.insert(n.id.as_str(), lane);
            for c in nodes
                .iter()
                .filter(|c| c.parent_id.as_deref() == Some(n.id.as_str()))
            {
                assign(c, lane, nodes, out);
            }
        }
        assign(group, group.id.as_str(), nodes, &mut lane_by_node);
    }
    let obstacles: Vec<Obstacle> = nodes
        .iter()
        .filter(|n| !n.is_group && !n.is_edge_label)
        .map(|n| {
            let w = n.width.unwrap_or(10.0);
            let h = n.height.unwrap_or(10.0);
            let x = n.x.unwrap_or(0.0);
            let y = n.y.unwrap_or(0.0);
            Obstacle {
                id: n.id.as_str(),
                min_x: x - w / 2.0 - NODE_PADDING,
                max_x: x + w / 2.0 + NODE_PADDING,
                min_y: y - h / 2.0 - NODE_PADDING,
                max_y: y + h / 2.0 + NODE_PADDING,
                visual_x_half: if is_lr {
                    h / 2.0 + NODE_PADDING
                } else {
                    w / 2.0 + NODE_PADDING
                },
            }
        })
        .collect();

    // All pipes; `listed` are the ones in Mermaid's `pipes` array (the
    // fast-path pipes are not).
    let mut arena: Vec<Pipe> = Vec::new();
    let mut listed: Vec<usize> = Vec::new();
    fn get_or_add(
        arena: &mut Vec<Pipe>,
        listed: &mut Vec<usize>,
        orientation: Orient,
        coord: f64,
    ) -> usize {
        if let Some(&p) = listed
            .iter()
            .find(|&&p| arena[p].orientation == orientation && (arena[p].coord - coord).abs() < 1.0)
        {
            return p;
        }
        arena.push(Pipe {
            orientation,
            coord,
            tracks: Vec::new(),
        });
        listed.push(arena.len() - 1);
        arena.len() - 1
    }

    let mut fast: Vec<(usize, Vec<Pt>)> = Vec::new();
    let mut all: Vec<Routed> = Vec::new();
    let mut edge_segs: Vec<Vec<usize>> = vec![Vec::new(); edges.len()];
    let mut straight: HashSet<usize> = HashSet::new();

    let crossing_penalty = |all: &[Routed], arena: &[Pipe], edge: usize, from: Pt, to: Pt| -> f64 {
        if all.is_empty() {
            return 0.0;
        }
        let horizontal = (from.y - to.y).abs() < EPS;
        let vertical = (from.x - to.x).abs() < EPS;
        if !horizontal && !vertical {
            return 0.0;
        }
        let mut p = 0.0;
        if horizontal {
            let y = from.y;
            let min_x = from.x.min(to.x) - EPS;
            let max_x = from.x.max(to.x) + EPS;
            if max_x <= min_x {
                return 0.0;
            }
            for s in all {
                if s.edge == edge || s.orientation != Orient::V {
                    continue;
                }
                let c = arena[s.pipe].coord;
                if c < min_x || c > max_x {
                    continue;
                }
                if s.from - EPS <= y && s.to + EPS >= y {
                    p += CROSSING_PENALTY;
                }
            }
        } else {
            let x = from.x;
            let min_y = from.y.min(to.y) - EPS;
            let max_y = from.y.max(to.y) + EPS;
            if max_y <= min_y {
                return 0.0;
            }
            for s in all {
                if s.edge == edge || s.orientation != Orient::H {
                    continue;
                }
                let c = arena[s.pipe].coord;
                if c < min_y || c > max_y {
                    continue;
                }
                if s.from - EPS <= x && s.to + EPS >= x {
                    p += CROSSING_PENALTY;
                }
            }
        }
        p
    };

    let node_xy = |id: &str| {
        node_by_id
            .get(id)
            .map(|n| (n.x.unwrap_or(0.0), n.y.unwrap_or(0.0)))
    };
    let mut routing: Vec<(usize, i32, f64, f64)> = edges
        .iter()
        .enumerate()
        .map(|(idx, e)| {
            if e.start.is_empty() || e.end.is_empty() {
                return (idx, 0, 0.0, 0.0);
            }
            let sl = lane_by_node.get(e.start.as_str());
            let dl = lane_by_node.get(e.end.as_str());
            let cross = i32::from(matches!((sl, dl), (Some(a), Some(b)) if a != b));
            match (node_xy(&e.start), node_xy(&e.end)) {
                (Some(s), Some(d)) => (idx, cross, (d.0 - s.0).abs(), (d.1 - s.1).abs()),
                _ => (idx, cross, 0.0, 0.0),
            }
        })
        .collect();
    js_sort(&mut routing, |a, b| {
        if a.1 != b.1 {
            return b.1.cmp(&a.1);
        }
        let ad = a.2 + a.3;
        let bd = b.2 + b.3;
        if (ad - bd).abs() > 1.0 {
            return num_ord(ad - bd);
        }
        a.0.cmp(&b.0)
    });
    let routing_order: Vec<usize> = routing.into_iter().map(|r| r.0).collect();

    let is_blocked = |p1: Pt, p2: Pt, ex_start: &str, ex_end: &str| -> bool {
        let (sx0, sx1) = (p1.x.min(p2.x), p1.x.max(p2.x));
        let (sy0, sy1) = (p1.y.min(p2.y), p1.y.max(p2.y));
        obstacles.iter().any(|o| {
            if !ex_start.is_empty() && o.id == ex_start {
                return false;
            }
            if !ex_end.is_empty() && o.id == ex_end {
                return false;
            }
            if (p1.x - p2.x).abs() > EPS {
                o.min_y < p1.y && o.max_y > p1.y && o.max_x > sx0 && o.min_x < sx1
            } else {
                o.min_x < p1.x && o.max_x > p1.x && o.max_y > sy0 && o.min_y < sy1
            }
        })
    };

    // Port groups, keyed `${nodeId}:${side}:${role}`, in insertion order.
    let mut port_groups: Vec<(String, Vec<(usize, f64)>)> = Vec::new();
    fn group_mut<'a>(
        groups: &'a mut Vec<(String, Vec<(usize, f64)>)>,
        key: &str,
    ) -> &'a mut Vec<(usize, f64)> {
        if let Some(p) = groups.iter().position(|(k, _)| k == key) {
            &mut groups[p].1
        } else {
            groups.push((key.to_string(), Vec::new()));
            &mut groups.last_mut().unwrap().1
        }
    }
    let mut incident: HashMap<&str, usize> = HashMap::new();
    for e in &edges {
        if e.start.is_empty() || e.end.is_empty() || e.start == e.end {
            continue;
        }
        *incident.entry(e.start.as_str()).or_default() += 1;
        *incident.entry(e.end.as_str()).or_default() += 1;
    }
    let determine = |node: &LNode, target: Pt| choose_side(node, target, Side::Bottom);
    let mut infos: Vec<SideInfo> = Vec::new();
    for (i, e) in edges.iter().enumerate() {
        if e.start.is_empty() || e.end.is_empty() || e.start == e.end {
            continue;
        }
        let (Some(src), Some(dst)) = (
            node_by_id.get(e.start.as_str()),
            node_by_id.get(e.end.as_str()),
        ) else {
            continue;
        };
        let (sx, sy) = (src.x.unwrap_or(0.0), src.y.unwrap_or(0.0));
        let (dx_, dy_) = (dst.x.unwrap_or(0.0), dst.y.unwrap_or(0.0));
        let dx = dx_ - sx;
        let dy = dy_ - sy;
        infos.push(SideInfo {
            edge: i,
            src: e.start.clone(),
            dst: e.end.clone(),
            src_side: determine(src, pt(dx_, dy_)),
            dst_side: determine(dst, pt(sx, sy)),
            abs_dx: dx.abs(),
            abs_dy: dy.abs(),
            dx_sign: sign(dx),
            dy_sign: sign(dy),
        });
    }
    let strength = |i: &SideInfo| -> f64 {
        if i.src_side.vertical() {
            if i.abs_dx == 0.0 {
                f64::INFINITY
            } else {
                i.abs_dy / i.abs_dx
            }
        } else if i.abs_dy == 0.0 {
            f64::INFINITY
        } else {
            i.abs_dx / i.abs_dy
        }
    };
    let secondary_sides = |i: &SideInfo| -> Vec<Side> {
        if i.src_side.vertical() {
            if i.dx_sign == 0.0 {
                return vec![Side::Right, Side::Left];
            }
            return vec![if i.dx_sign > 0.0 {
                Side::Right
            } else {
                Side::Left
            }];
        }
        if i.dy_sign == 0.0 {
            return vec![Side::Bottom, Side::Top];
        }
        vec![if i.dy_sign > 0.0 {
            Side::Bottom
        } else {
            Side::Top
        }]
    };
    let mut groups: Vec<(String, Vec<usize>)> = Vec::new();
    for (k, i) in infos.iter().enumerate() {
        let key = format!("{}:{}", i.src, i.src_side.name());
        match groups.iter_mut().find(|(g, _)| *g == key) {
            Some((_, v)) => v.push(k),
            None => groups.push((key, vec![k])),
        }
    }
    let mut load: HashMap<(String, Side), i64> = HashMap::new();
    for i in &infos {
        *load.entry((i.src.clone(), i.src_side)).or_default() += 1;
        *load.entry((i.dst.clone(), i.dst_side)).or_default() += 1;
    }
    let get_load = |load: &HashMap<(String, Side), i64>, id: &str, s: Side| {
        load.get(&(id.to_string(), s)).copied().unwrap_or(0)
    };
    for (_, group) in &mut groups {
        if group.len() < 2 {
            continue;
        }
        js_sort(group, |&a, &b| {
            let sa = strength(&infos[a]);
            let sb = strength(&infos[b]);
            if (sa - sb).abs() > 1e-9 {
                return num_ord(sb - sa);
            }
            infos[a].edge.cmp(&infos[b].edge)
        });
        for g in 1..group.len() {
            let k = group[g];
            let info = infos[k].clone();
            let primary = get_load(&load, &info.src, info.src_side);
            let sides = secondary_sides(&info);
            let mut secondary = sides[0];
            for &s in &sides[1..] {
                if get_load(&load, &info.src, s) < get_load(&load, &info.src, secondary) {
                    secondary = s;
                }
            }
            let sl = get_load(&load, &info.src, secondary);
            if sl >= primary {
                continue;
            }
            load.insert((info.src.clone(), info.src_side), primary - 1);
            load.insert((info.src.clone(), secondary), sl + 1);
            infos[k].src_side = secondary;
        }
    }
    let is_diamond = |id: &str| {
        node_by_id
            .get(id)
            .is_some_and(|n| n.shape == "question" || n.shape == "diamond")
    };
    let mut in_sides: Vec<(String, Vec<Side>)> = Vec::new();
    fn add_side(map: &mut Vec<(String, Vec<Side>)>, id: &str, s: Side) {
        match map.iter_mut().find(|(k, _)| k == id) {
            Some((_, v)) => {
                if !v.contains(&s) {
                    v.push(s);
                }
            }
            None => map.push((id.to_string(), vec![s])),
        }
    }
    fn has_side(map: &[(String, Vec<Side>)], id: &str, s: Side) -> bool {
        map.iter().any(|(k, v)| k == id && v.contains(&s))
    }
    fn has_entry(map: &[(String, Vec<Side>)], id: &str) -> bool {
        map.iter().any(|(k, _)| k == id)
    }
    for i in &infos {
        add_side(&mut in_sides, &i.dst, i.dst_side);
    }
    for k in 0..infos.len() {
        let info = infos[k].clone();
        if !is_diamond(&info.src) {
            continue;
        }
        if !has_entry(&in_sides, &info.src) || !has_side(&in_sides, &info.src, info.src_side) {
            continue;
        }
        let secondary = secondary_sides(&info)[0];
        if has_side(&in_sides, &info.src, secondary) || get_load(&load, &info.src, secondary) > 0 {
            continue;
        }
        let primary = get_load(&load, &info.src, info.src_side);
        load.insert((info.src.clone(), info.src_side), (primary - 1).max(0));
        load.insert((info.src.clone(), secondary), 1);
        infos[k].src_side = secondary;
    }
    let has_vertex_faces = |id: &str| {
        node_by_id
            .get(id)
            .is_some_and(|n| n.shape == "hexagon" || n.shape == "notch-pent")
    };
    let mut out_sides: Vec<(String, Vec<Side>)> = Vec::new();
    for i in &infos {
        add_side(&mut out_sides, &i.src, i.src_side);
    }
    for k in 0..infos.len() {
        let info = infos[k].clone();
        if !has_vertex_faces(&info.dst) {
            continue;
        }
        if !has_side(&out_sides, &info.dst, info.dst_side) {
            continue;
        }
        let secondary = if info.dst_side.vertical() {
            if info.dx_sign >= 0.0 {
                Side::Left
            } else {
                Side::Right
            }
        } else if info.dy_sign >= 0.0 {
            Side::Top
        } else {
            Side::Bottom
        };
        if has_side(&out_sides, &info.dst, secondary) || get_load(&load, &info.dst, secondary) > 0 {
            continue;
        }
        let primary = get_load(&load, &info.dst, info.dst_side);
        load.insert((info.dst.clone(), info.dst_side), (primary - 1).max(0));
        load.insert((info.dst.clone(), secondary), 1);
        infos[k].dst_side = secondary;
        let facing = if info.dy_sign >= 0.0 {
            Side::Bottom
        } else {
            Side::Top
        };
        if secondary.vertical()
            && has_side(&in_sides, &info.src, info.src_side)
            && !has_side(&in_sides, &info.src, facing)
            && get_load(&load, &info.src, facing) == 0
        {
            let sl = get_load(&load, &info.src, info.src_side);
            load.insert((info.src.clone(), info.src_side), (sl - 1).max(0));
            load.insert((info.src.clone(), facing), 1);
            infos[k].src_side = facing;
        }
    }
    let info_of: HashMap<usize, usize> =
        infos.iter().enumerate().map(|(k, i)| (i.edge, k)).collect();
    for i in &infos {
        let src = node_by_id[i.src.as_str()];
        let dst = node_by_id[i.dst.as_str()];
        let dst_coord = if i.src_side.vertical() {
            dst.x.unwrap_or(0.0)
        } else {
            dst.y.unwrap_or(0.0)
        };
        group_mut(
            &mut port_groups,
            &format!("{}:{}:src", i.src, i.src_side.name()),
        )
        .push((i.edge, dst_coord));
        let src_coord = if i.dst_side.vertical() {
            src.x.unwrap_or(0.0)
        } else {
            src.y.unwrap_or(0.0)
        };
        group_mut(
            &mut port_groups,
            &format!("{}:{}:dst", i.dst, i.dst_side.name()),
        )
        .push((i.edge, src_coord));
    }
    let mut port_offsets: HashMap<(usize, bool), f64> = HashMap::new();
    for (key, group) in &mut port_groups {
        if group.len() < 2 {
            continue;
        }
        js_sort(group, |a, b| num_ord(a.1 - b.1));
        let parts: Vec<&str> = key.split(':').collect();
        let node_id = parts[..parts.len() - 2].join(":");
        let side = parts[parts.len() - 2];
        let is_src = parts[parts.len() - 1] == "src";
        let Some(node) = node_by_id.get(node_id.as_str()) else {
            continue;
        };
        let vertical_side = side == "left" || side == "right";
        let (w, h) = drawn_size(node, 10.0);
        let side_len = if vertical_side { h } else { w };
        let diamond = node.shape == "question" || node.shape == "diamond";
        let eff = if diamond { side_len * 0.3 } else { side_len };
        let n = group.len() as f64;
        let spacing = 20f64.min(eff / (n - 1.0)).min(8f64.max(eff / (n + 1.0)));
        let total = spacing * (n - 1.0);
        let start = -total / 2.0;
        for (j, el) in group.iter().enumerate() {
            port_offsets.insert((el.0, is_src), start + j as f64 * spacing);
        }
    }
    let group_len = |groups: &[(String, Vec<(usize, f64)>)], key: &str| {
        groups
            .iter()
            .find(|(k, _)| k == key)
            .map_or(0, |(_, v)| v.len())
    };
    let face_has_label = |groups: &[(String, Vec<(usize, f64)>)], id: &str, side: Side| {
        if id.is_empty() {
            return false;
        }
        ["src", "dst"].iter().any(|role| {
            groups
                .iter()
                .find(|(k, _)| *k == format!("{id}:{}:{role}", side.name()))
                .is_some_and(|(_, v)| v.iter().any(|(e, _)| edges[*e].label_node_id.is_some()))
        })
    };
    let ports_for_edge = |i: usize, src: &LNode, dst: &LNode| -> (Pt, Pt, Side, Side) {
        let info = info_of.get(&i).map(|&k| &infos[k]);
        let st = pt(dst.x.unwrap_or(0.0), dst.y.unwrap_or(0.0));
        let dt = pt(src.x.unwrap_or(0.0), src.y.unwrap_or(0.0));
        let ss = info.map_or_else(|| determine(src, st), |i| i.src_side);
        let ds = info.map_or_else(|| determine(dst, dt), |i| i.dst_side);
        let mut ps = match info {
            Some(i) => port_for_side(src, i.src_side),
            None => port_for_side(src, choose_side(src, st, Side::Bottom)),
        };
        let mut pd = match info {
            Some(i) => port_for_side(dst, i.dst_side),
            None => port_for_side(dst, choose_side(dst, dt, Side::Top)),
        };
        let apply = |p: Pt, s: Side, o: f64| {
            if s.vertical() {
                pt(p.x + o, p.y)
            } else {
                pt(p.x, p.y + o)
            }
        };
        if let Some(&o) = port_offsets.get(&(i, true)) {
            ps = apply(ps, ss, o);
        }
        if let Some(&o) = port_offsets.get(&(i, false)) {
            pd = apply(pd, ds, o);
        }
        (ps, pd, ss, ds)
    };

    // The obstacles each pipe step runs through (up to three, enough to
    // know whether one is neither end of a link): the same steps come back
    // for every link and every A* pass.
    let mut step_blockers: HashMap<[u64; 4], Vec<usize>> = HashMap::new();
    for &i in &routing_order {
        let e = edges[i];
        edge_segs[i] = Vec::new();
        if e.start.is_empty() || e.end.is_empty() || e.start == e.end {
            continue;
        }
        let (Some(&src), Some(&dst)) = (
            node_by_id.get(e.start.as_str()),
            node_by_id.get(e.end.as_str()),
        ) else {
            continue;
        };
        let (p_src, p_dst, src_side, dst_side) = ports_for_edge(i, src, dst);
        let mut a_src = p_src;
        let mut a_dst = p_dst;
        if src_side.vertical() {
            a_src.y = if p_src.y > src.y.unwrap_or(0.0) {
                p_src.y + ANCHOR_OFFSET
            } else {
                p_src.y - ANCHOR_OFFSET
            };
        } else {
            a_src.x = if p_src.x > src.x.unwrap_or(0.0) {
                p_src.x + ANCHOR_OFFSET
            } else {
                p_src.x - ANCHOR_OFFSET
            };
        }
        if dst_side.vertical() {
            a_dst.y = if p_dst.y > dst.y.unwrap_or(0.0) {
                p_dst.y + ANCHOR_OFFSET
            } else {
                p_dst.y - ANCHOR_OFFSET
            };
        } else {
            a_dst.x = if p_dst.x > dst.x.unwrap_or(0.0) {
                p_dst.x + ANCHOR_OFFSET
            } else {
                p_dst.x - ANCHOR_OFFSET
            };
        }
        let in_obstacle = |p: Pt| -> Option<Obstacle> {
            obstacles
                .iter()
                .filter(|o| o.id != e.start && o.id != e.end)
                .find(|o| p.x > o.min_x && p.x < o.max_x && p.y > o.min_y && p.y < o.max_y)
                .copied()
        };
        // obstacleDetour
        let detour = |port: Pt, node: &LNode, opposite: &LNode, o: &Obstacle, vertical: bool| {
            if vertical {
                let pos = port.y > node.y.unwrap_or(0.0);
                let right = opposite.x.unwrap_or(0.0) >= port.x;
                (
                    if right {
                        o.max_x + HORIZONTAL_PIPE_MARGIN
                    } else {
                        o.min_x - HORIZONTAL_PIPE_MARGIN
                    },
                    if pos {
                        o.max_y + VERTICAL_PIPE_MARGIN
                    } else {
                        o.min_y - VERTICAL_PIPE_MARGIN
                    },
                    pos,
                )
            } else {
                let pos = port.x > node.x.unwrap_or(0.0);
                let down = opposite.y.unwrap_or(0.0) >= port.y;
                (
                    if pos {
                        o.max_x + HORIZONTAL_PIPE_MARGIN
                    } else {
                        o.min_x - HORIZONTAL_PIPE_MARGIN
                    },
                    if down {
                        o.max_y + VERTICAL_PIPE_MARGIN
                    } else {
                        o.min_y - VERTICAL_PIPE_MARGIN
                    },
                    pos,
                )
            }
        };
        let mut src_way: Vec<Pt> = Vec::new();
        if let Some(o) = in_obstacle(a_src) {
            if src_side.vertical() {
                let (dx, dy, pos) = detour(p_src, src, dst, &o, true);
                a_src = pt(dx, dy);
                let gap_y = if pos {
                    (o.min_y - 2.0).min(p_src.y + ANCHOR_OFFSET)
                } else {
                    (o.max_y + 2.0).max(p_src.y - ANCHOR_OFFSET)
                };
                src_way = vec![pt(p_src.x, gap_y), pt(dx, gap_y), pt(dx, dy)];
            } else {
                let (dx, dy, pos) = detour(p_src, src, dst, &o, false);
                let gap_x = if pos {
                    (o.min_x - 2.0).min(p_src.x + ANCHOR_OFFSET)
                } else {
                    (o.max_x + 2.0).max(p_src.x - ANCHOR_OFFSET)
                };
                a_src = pt(dx, dy);
                src_way = vec![pt(gap_x, p_src.y), pt(gap_x, dy), pt(dx, dy)];
            }
        }
        let mut dst_way: Vec<Pt> = Vec::new();
        if let Some(o) = in_obstacle(a_dst) {
            if dst_side.vertical() {
                let (dx, dy, _) = detour(p_dst, dst, src, &o, true);
                a_dst = pt(dx, dy);
                dst_way = vec![pt(dx, dy), pt(p_dst.x, dy)];
            } else {
                let (dx, dy, _) = detour(p_dst, dst, src, &o, false);
                a_dst = pt(dx, dy);
                dst_way = vec![pt(dx, dy), pt(dx, p_dst.y)];
            }
        }
        if src_way.is_empty() && dst_way.is_empty() {
            let same_x = (a_src.x - a_dst.x).abs() < HORIZONTAL_PIPE_MARGIN;
            let same_y = (a_src.y - a_dst.y).abs() < HORIZONTAL_PIPE_MARGIN;
            let has_offset =
                port_offsets.contains_key(&(i, true)) || port_offsets.contains_key(&(i, false));
            let face = |id: &str, s: Side| {
                group_len(&port_groups, &format!("{id}:{}:src", s.name()))
                    + group_len(&port_groups, &format!("{id}:{}:dst", s.name()))
            };
            let src_face = face(&e.start, src_side);
            let dst_face = face(&e.end, dst_side);
            let contested = src_face > 1 || dst_face > 1;
            let src_inc = incident.get(e.start.as_str()).copied().unwrap_or(0);
            let dst_inc = incident.get(e.end.as_str()).copied().unwrap_or(0);
            let contested_label = (src_face > 1
                && face_has_label(&port_groups, &e.start, src_side))
                || (dst_face > 1 && face_has_label(&port_groups, &e.end, dst_side));
            let keep = contested
                && !contested_label
                && (src_face <= 1 || src_inc <= 2)
                && (dst_face <= 1 || dst_inc <= 2);
            if (same_x || same_y) && !has_offset && (!contested || keep) {
                let blocked = is_blocked(p_src, p_dst, &e.start, &e.end);
                if !blocked {
                    straight.insert(i);
                    let orientation = if same_y { Orient::H } else { Orient::V };
                    let coord = if same_y { p_src.y } else { p_src.x };
                    let (from, to) = if same_y {
                        (p_src.x.min(p_dst.x), p_src.x.max(p_dst.x))
                    } else {
                        (p_src.y.min(p_dst.y), p_src.y.max(p_dst.y))
                    };
                    arena.push(Pipe {
                        orientation,
                        coord,
                        tracks: Vec::new(),
                    });
                    all.push(Routed {
                        edge: i,
                        seg: 0,
                        orientation,
                        pipe: arena.len() - 1,
                        track: 0,
                        from,
                        to,
                    });
                    fast.push((i, vec![p_src, a_src, a_dst, p_dst]));
                    continue;
                }
            }
        }
        let sp = get_or_add(&mut arena, &mut listed, Orient::V, a_src.x);
        a_src.x = arena[sp].coord;
        let dp = get_or_add(&mut arena, &mut listed, Orient::V, a_dst.x);
        a_dst.x = arena[dp].coord;
        let mut bb_min_x = a_src.x.min(a_dst.x) - 50.0;
        let mut bb_max_x = a_src.x.max(a_dst.x) + 50.0;
        let mut bb_min_y = a_src.y.min(a_dst.y) - 50.0;
        let mut bb_max_y = a_src.y.max(a_dst.y) + 50.0;
        for o in &obstacles {
            let (px0, px1) = (a_src.x.min(a_dst.x), a_src.x.max(a_dst.x));
            let (py0, py1) = (a_src.y.min(a_dst.y), a_src.y.max(a_dst.y));
            if o.min_x < px1 && o.max_x > px0 && o.min_y < py1 && o.max_y > py0 {
                bb_min_x = bb_min_x.min(o.min_x - ROUTING_MARGIN);
                bb_max_x = bb_max_x.max(o.max_x + ROUTING_MARGIN);
                bb_min_y = bb_min_y.min(o.min_y - ROUTING_MARGIN);
                bb_max_y = bb_max_y.max(o.max_y + ROUTING_MARGIN);
            }
        }
        for o in &obstacles {
            if o.max_x < bb_min_x || o.min_x > bb_max_x || o.max_y < bb_min_y || o.min_y > bb_max_y
            {
                continue;
            }
            get_or_add(
                &mut arena,
                &mut listed,
                Orient::H,
                o.min_y - HORIZONTAL_PIPE_MARGIN,
            );
            get_or_add(
                &mut arena,
                &mut listed,
                Orient::H,
                o.max_y + HORIZONTAL_PIPE_MARGIN,
            );
            get_or_add(
                &mut arena,
                &mut listed,
                Orient::V,
                o.min_x - VERTICAL_PIPE_MARGIN,
            );
            get_or_add(
                &mut arena,
                &mut listed,
                Orient::V,
                o.max_x + VERTICAL_PIPE_MARGIN,
            );
        }
        get_or_add(&mut arena, &mut listed, Orient::H, a_src.y);
        get_or_add(&mut arena, &mut listed, Orient::H, a_dst.y);
        let mut h_pipes: Vec<f64> = listed
            .iter()
            .filter(|&&p| {
                arena[p].orientation == Orient::H
                    && arena[p].coord >= bb_min_y
                    && arena[p].coord <= bb_max_y
            })
            .map(|&p| arena[p].coord)
            .collect();
        let mut v_pipes: Vec<f64> = listed
            .iter()
            .filter(|&&p| {
                arena[p].orientation == Orient::V
                    && arena[p].coord >= bb_min_x
                    && arena[p].coord <= bb_max_x
            })
            .map(|&p| arena[p].coord)
            .collect();
        let check = |p1: Pt, p2: Pt| is_blocked(p1, p2, &e.start, &e.end);
        let mut found: Vec<Pt> = Vec::new();
        let corner_hv = pt(a_dst.x, a_src.y);
        let hv_blocked = check(a_src, corner_hv) || check(corner_hv, a_dst);
        let corner_vh = pt(a_src.x, a_dst.y);
        let vh_blocked = check(a_src, corner_vh) || check(corner_vh, a_dst);
        if !hv_blocked {
            if (a_src.y - a_dst.y).abs() < EPS || (a_src.x - a_dst.x).abs() < EPS {
                found = vec![a_src, a_dst];
            } else {
                found = vec![a_src, corner_hv, a_dst];
            }
        } else if !vh_blocked {
            if (a_src.x - a_dst.x).abs() < EPS {
                found = vec![a_src, a_dst];
            } else {
                found = vec![a_src, corner_vh, a_dst];
            }
        }
        if found.is_empty() {
            let start_key = key(a_src.x, a_src.y);
            let end_key = key(a_dst.x, a_dst.y);
            let mut g_score: HashMap<String, f64> = HashMap::new();
            let mut came_from: HashMap<String, Pt> = HashMap::new();
            let mut arrival: HashMap<String, char> = HashMap::new();
            let mut open_set: HashSet<String> = HashSet::new();
            let mut open: Vec<(String, f64, Pt)> = Vec::new();
            g_score.insert(start_key.clone(), 0.0);
            arrival.insert(start_key.clone(), 'n');
            open.push((
                start_key.clone(),
                (a_dst.x - a_src.x).hypot(a_dst.y - a_src.y),
                a_src,
            ));
            open_set.insert(start_key);
            js_sort(&mut v_pipes, |a, b| num_ord(a - b));
            js_sort(&mut h_pipes, |a, b| num_ord(a - b));
            while !open.is_empty() {
                js_sort(&mut open, |a, b| num_ord(a.1 - b.1));
                let current = open.remove(0);
                open_set.remove(&current.0);
                if current.0 == end_key {
                    let mut ck = end_key.clone();
                    found = vec![a_dst];
                    while let Some(prev) = came_from.get(&ck).copied() {
                        found.insert(0, prev);
                        ck = key(prev.x, prev.y);
                    }
                    break;
                }
                let (cx, cy) = (current.2.x, current.2.y);
                let v_idx = v_pipes.iter().position(|c| (c - cx).abs() < 1.0);
                let h_idx = h_pipes.iter().position(|c| (c - cy).abs() < 1.0);
                let mut neighbors = Vec::new();
                if let Some(v) = v_idx {
                    if v > 0 {
                        neighbors.push(pt(v_pipes[v - 1], cy));
                    }
                    if v < v_pipes.len() - 1 {
                        neighbors.push(pt(v_pipes[v + 1], cy));
                    }
                }
                if let Some(h) = h_idx {
                    if h > 0 {
                        neighbors.push(pt(cx, h_pipes[h - 1]));
                    }
                    if h < h_pipes.len() - 1 {
                        neighbors.push(pt(cx, h_pipes[h + 1]));
                    }
                }
                for nb in neighbors {
                    let (min_x, max_x) = (cx.min(nb.x), cx.max(nb.x));
                    let (min_y, max_y) = (cy.min(nb.y), cy.max(nb.y));
                    let blockers = step_blockers
                        .entry([cx.to_bits(), cy.to_bits(), nb.x.to_bits(), nb.y.to_bits()])
                        .or_insert_with(|| {
                            let mut found: Vec<usize> = Vec::new();
                            for (k, o) in obstacles.iter().enumerate() {
                                let hit = if min_x != max_x {
                                    o.min_y < cy
                                        && o.max_y > cy
                                        && o.max_x > min_x
                                        && o.min_x < max_x
                                } else {
                                    o.min_x < cx
                                        && o.max_x > cx
                                        && o.max_y > min_y
                                        && o.min_y < max_y
                                };
                                if hit && found.iter().all(|&f| obstacles[f].id != o.id) {
                                    found.push(k);
                                    if found.len() == 3 {
                                        break;
                                    }
                                }
                            }
                            found
                        });
                    let blocked = blockers.iter().any(|&k| {
                        let o = &obstacles[k];
                        o.id != e.start && o.id != e.end
                    });
                    if blocked {
                        continue;
                    }
                    let nk = key(nb.x, nb.y);
                    let dist = (nb.x - cx).abs() + (nb.y - cy).abs();
                    let penalty = crossing_penalty(&all, &arena, i, current.2, nb);
                    let mut dir_penalty = 0.0;
                    let dest_dx = a_dst.x - a_src.x;
                    let dest_dy = a_dst.y - a_src.y;
                    let mdx = nb.x - cx;
                    let mdy = nb.y - cy;
                    if (dest_dy > 10.0 && mdy < -5.0) || (dest_dy < -10.0 && mdy > 5.0) {
                        dir_penalty = mdy.abs() * 100.0;
                    }
                    if (dest_dx > 10.0 && mdx < -5.0) || (dest_dx < -10.0 && mdx > 5.0) {
                        dir_penalty += mdx.abs() * 50.0;
                    }
                    let cur_dir = arrival.get(&current.0).copied().unwrap_or('n');
                    let move_dir = if mdx.abs() > EPS { 'h' } else { 'v' };
                    let bend = if cur_dir != 'n' && cur_dir != move_dir {
                        50.0
                    } else {
                        0.0
                    };
                    let step = dist + penalty + dir_penalty + bend;
                    let tentative =
                        g_score.get(&current.0).copied().unwrap_or(f64::INFINITY) + step;
                    let h = (a_dst.x - nb.x).abs() + (a_dst.y - nb.y).abs();
                    if tentative < g_score.get(&nk).copied().unwrap_or(f64::INFINITY) {
                        came_from.insert(nk.clone(), current.2);
                        g_score.insert(nk.clone(), tentative);
                        arrival.insert(nk.clone(), move_dir);
                        if open_set.contains(&nk) {
                            if let Some(entry) = open.iter_mut().find(|x| x.0 == nk) {
                                entry.1 = tentative + h;
                            }
                        } else {
                            open.push((nk.clone(), tentative + h, nb));
                            open_set.insert(nk);
                        }
                    }
                }
            }
        }
        if found.is_empty() {
            found = vec![a_src, pt(a_src.x, a_dst.y), a_dst];
        }
        if found.len() > 4 {
            let start = found[0];
            let end = *found.last().unwrap();
            let mut min_x = start.x.min(end.x);
            let mut max_x = start.x.max(end.x);
            let mut min_y = start.y.min(end.y);
            let mut max_y = start.y.max(end.y);
            for p in &found {
                min_x = min_x.min(p.x);
                max_x = max_x.max(p.x);
                min_y = min_y.min(p.y);
                max_y = max_y.max(p.y);
            }
            let _ = (min_y, max_y);
            let went_right = max_x > start.x.max(end.x);
            let went_left = min_x < start.x.min(end.x);
            if is_lr {
                let margin = VERTICAL_PIPE_MARGIN;
                if went_right {
                    let path_x = start.x.max(end.x);
                    let (py0, py1) = (start.y.min(end.y), start.y.max(end.y));
                    let det: Vec<&Obstacle> = obstacles
                        .iter()
                        .filter(|o| {
                            o.min_x < path_x && o.max_x > path_x && o.min_y < py1 && o.max_y > py0
                        })
                        .collect();
                    if !det.is_empty() {
                        let mut vmax = start.x.max(end.x);
                        for o in det {
                            let ocx = (o.min_x + o.max_x) / 2.0;
                            if o.visual_x_half.is_nan() {
                                continue;
                            }
                            vmax = vmax.max(ocx + o.visual_x_half + margin);
                        }
                        if !vmax.is_nan() {
                            max_x = vmax;
                        }
                    }
                }
                if went_left {
                    let det: Vec<&Obstacle> = obstacles
                        .iter()
                        .filter(|o| {
                            o.min_x < start.x.min(end.x) + margin
                                && o.min_y < start.y.max(end.y)
                                && o.max_y > start.y.min(end.y)
                        })
                        .collect();
                    if !det.is_empty() {
                        let mut vmin = start.x.min(end.x);
                        for o in det {
                            let ocx = (o.min_x + o.max_x) / 2.0;
                            vmin = vmin.min(ocx - o.visual_x_half - margin);
                        }
                        min_x = vmin;
                    }
                }
            }
            let best_return_y = |detour_x: f64| -> f64 {
                let going_down = end.y > start.y;
                let relevant: Vec<&Obstacle> = obstacles
                    .iter()
                    .filter(|o| {
                        start.x.min(end.x) < o.max_x
                            && start.x.max(end.x) > o.min_x
                            && start.y.min(end.y) < o.max_y
                            && start.y.max(end.y) > o.min_y
                    })
                    .collect();
                let mut filtered = relevant.clone();
                if is_lr && !relevant.is_empty() {
                    let at: Vec<&Obstacle> = relevant
                        .iter()
                        .filter(|o| o.min_x < detour_x && o.max_x > detour_x)
                        .copied()
                        .collect();
                    if !at.is_empty() {
                        filtered = at;
                    }
                }
                if filtered.is_empty() {
                    return end.y;
                }
                if going_down {
                    let lowest = filtered
                        .iter()
                        .fold(f64::NEG_INFINITY, |m, o| m.max(o.max_y));
                    let best = lowest + HORIZONTAL_PIPE_MARGIN;
                    if best < end.y - EPS {
                        return best;
                    }
                } else {
                    let highest = filtered.iter().fold(f64::INFINITY, |m, o| m.min(o.min_y));
                    let best = highest - HORIZONTAL_PIPE_MARGIN;
                    if best > end.y + EPS {
                        return best;
                    }
                }
                end.y
            };
            let try_simplify = |detour_x: f64| -> Option<Vec<Pt>> {
                let best_y = best_return_y(detour_x);
                let c1 = pt(detour_x, start.y);
                let c2 = pt(detour_x, best_y);
                let c3 = pt(end.x, best_y);
                let b1 = check(start, c1);
                let b2 = check(c1, c2);
                let b3 = check(c2, c3);
                let b4 = if best_y != end.y {
                    check(c3, end)
                } else {
                    false
                };
                if !b1 && !b2 && !b3 && !b4 {
                    if (best_y - end.y).abs() < EPS {
                        return Some(vec![start, c1, c2, end]);
                    }
                    return Some(vec![start, c1, c2, c3, end]);
                }
                None
            };
            let simplified = if went_right && !went_left {
                try_simplify(max_x)
            } else if went_left && !went_right {
                try_simplify(min_x)
            } else {
                None
            };
            if let Some(s) = simplified {
                found = s;
            }
        }
        let mut full: Vec<Pt> = vec![p_src];
        full.extend(src_way);
        full.extend(found);
        dst_way.reverse();
        full.extend(dst_way);
        full.push(p_dst);
        if full.len() >= 3 {
            let n = full.len();
            let (a, b, c) = (full[n - 3], full[n - 2], full[n - 1]);
            let horiz = (a.y - b.y).abs() < EPS && (b.y - c.y).abs() < EPS;
            let vert = (a.x - b.x).abs() < EPS && (b.x - c.x).abs() < EPS;
            if horiz {
                let sab = sign(b.x - a.x);
                let sac = sign(c.x - a.x);
                if sab != 0.0 && sab == sac && (b.x - a.x).abs() > (c.x - a.x).abs() {
                    full.remove(n - 2);
                }
            } else if vert {
                let sab = sign(b.y - a.y);
                let sac = sign(c.y - a.y);
                if sab != 0.0 && sab == sac && (b.y - a.y).abs() > (c.y - a.y).abs() {
                    full.remove(n - 2);
                }
            }
        }
        let mut simplified: Vec<Pt> = vec![full[0]];
        for k in 1..full.len() - 1 {
            if k == 1 {
                simplified.push(full[k]);
                continue;
            }
            let prev = *simplified.last().unwrap();
            let curr = full[k];
            let next = full[k + 1];
            if (prev.y - curr.y).abs() < EPS && (curr.y - next.y).abs() < EPS {
                if (curr.x > prev.x) != (next.x > curr.x) {
                    simplified.push(curr);
                }
                continue;
            }
            if (prev.x - curr.x).abs() < EPS && (curr.x - next.x).abs() < EPS {
                if (curr.y > prev.y) != (next.y > curr.y) {
                    simplified.push(curr);
                }
                continue;
            }
            simplified.push(curr);
        }
        simplified.push(*full.last().unwrap());
        for k in 0..simplified.len() - 1 {
            let (p1, p2) = (simplified[k], simplified[k + 1]);
            let orientation = if (p1.x - p2.x).abs() < EPS {
                Orient::V
            } else {
                Orient::H
            };
            let (coord, from, to) = if orientation == Orient::V {
                (p1.x, p1.y.min(p2.y), p1.y.max(p2.y))
            } else {
                (p1.y, p1.x.min(p2.x), p1.x.max(p2.x))
            };
            let pipe = get_or_add(&mut arena, &mut listed, orientation, coord);
            all.push(Routed {
                edge: i,
                seg: k,
                orientation,
                pipe,
                track: 0,
                from,
                to,
            });
            edge_segs[i].push(all.len() - 1);
            if arena[pipe].tracks.is_empty() {
                arena[pipe].tracks.push(Track {
                    index: 0,
                    segments: Vec::new(),
                });
            }
            arena[pipe].tracks[0].segments.push(SegRef {
                edge: i,
                seg: k,
                from,
                to,
            });
        }
    }

    // Track assignment.
    let mut st = TrackState {
        all,
        arena,
        edge_segs,
        dest_cache: HashMap::new(),
    };
    let mut iterations = 0;
    while iterations < 10 {
        let mut changed = 0;
        changed += st.fix_source_handles(&edges, &node_by_id);
        changed += st.fix_target_handles(&edges);
        changed += st.fix_pipes(&listed);
        if changed == 0 {
            break;
        }
        iterations += 1;
    }
    let mut seg_coords: HashMap<(usize, usize), f64> = HashMap::new();
    for &p in &listed {
        let pipe_coord = st.arena[p].coord;
        let mut segs: Vec<(usize, usize, usize, f64, f64)> = Vec::new();
        for t in &st.arena[p].tracks {
            for s in &t.segments {
                segs.push((s.edge, s.seg, t.index, s.from, s.to));
            }
        }
        js_sort(&mut segs, |a, b| num_ord(a.3 - b.3));
        let mut clusters: Vec<Vec<(usize, usize, usize, f64, f64)>> = Vec::new();
        if !segs.is_empty() {
            let mut cur = vec![segs[0]];
            let mut end = segs[0].4;
            for s in &segs[1..] {
                if s.3 < end {
                    cur.push(*s);
                    end = end.max(s.4);
                } else {
                    clusters.push(cur);
                    cur = vec![*s];
                    end = s.4;
                }
            }
            clusters.push(cur);
        }
        for cluster in &clusters {
            let mut used: Vec<usize> = Vec::new();
            for s in cluster {
                if !used.contains(&s.2) {
                    used.push(s.2);
                }
            }
            let mut scores: Vec<(usize, f64)> = Vec::new();
            for s in cluster {
                let d = st.dest_info(s.0).3;
                match scores.iter_mut().find(|(t, _)| *t == s.2) {
                    Some((_, v)) => *v += d,
                    None => scores.push((s.2, d)),
                }
            }
            let score = |t: usize| {
                scores
                    .iter()
                    .find(|(k, _)| *k == t)
                    .map_or(0.0, |(_, v)| *v)
            };
            let mut left: Vec<usize> = used.iter().copied().filter(|&t| score(t) < -1.0).collect();
            let mut right: Vec<usize> = used.iter().copied().filter(|&t| score(t) > 1.0).collect();
            let mut neutral: Vec<usize> = used
                .iter()
                .copied()
                .filter(|&t| score(t).abs() <= 1.0)
                .collect();
            js_sort(&mut left, |&a, &b| num_ord(score(b) - score(a)));
            js_sort(&mut right, |&a, &b| num_ord(score(a) - score(b)));
            let assign = |track: usize, coord: f64, out: &mut HashMap<(usize, usize), f64>| {
                for s in cluster.iter().filter(|s| s.2 == track) {
                    let eff = if straight.contains(&s.0) {
                        pipe_coord
                    } else {
                        coord
                    };
                    out.insert((s.0, s.1), eff);
                }
            };
            let mut lc = 0.0;
            for &t in &left {
                lc += 1.0;
                assign(t, pipe_coord - lc * TRACK_SPACING, &mut seg_coords);
            }
            if neutral.is_empty() && !used.is_empty() {
                let mut by_abs = used.clone();
                js_sort(&mut by_abs, |&a, &b| {
                    num_ord(score(a).abs() - score(b).abs())
                });
                let best = by_abs[0];
                if let Some(p) = left.iter().position(|&t| t == best) {
                    left.remove(p);
                }
                if let Some(p) = right.iter().position(|&t| t == best) {
                    right.remove(p);
                }
                neutral.push(best);
            }
            for (n, &t) in neutral.iter().enumerate() {
                if n == 0 {
                    assign(t, pipe_coord, &mut seg_coords);
                } else {
                    let dir = if n % 2 == 1 { 1.0 } else { -1.0 };
                    let mag = (n as f64 / 2.0).ceil();
                    assign(
                        t,
                        pipe_coord + dir * mag * TRACK_SPACING * 0.5,
                        &mut seg_coords,
                    );
                }
            }
            let mut rc = 0.0;
            for &t in &right {
                rc += 1.0;
                assign(t, pipe_coord + rc * TRACK_SPACING, &mut seg_coords);
            }
        }
    }
    let mut results: Vec<Option<Vec<Pt>>> = vec![None; edges.len()];
    for (i, pts) in fast {
        results[i] = Some(pts);
    }
    for i in 0..edges.len() {
        let indices = &st.edge_segs[i];
        if indices.is_empty() {
            continue;
        }
        let e = edges[i];
        let src = node_by_id[e.start.as_str()];
        let dst = node_by_id[e.end.as_str()];
        let (p_src, p_dst, _, _) = ports_for_edge(i, src, dst);
        let lines: Vec<Line> = indices
            .iter()
            .map(|&ix| {
                let s = &st.all[ix];
                Line {
                    orient: s.orientation,
                    coord: seg_coords
                        .get(&(s.edge, s.seg))
                        .copied()
                        .unwrap_or(st.arena[s.pipe].coord),
                    from: s.from,
                    to: s.to,
                }
            })
            .collect();
        let mut np: Vec<Pt> = vec![p_src];
        for k in 0..lines.len() {
            let line = &lines[k];
            let prev = *np.last().unwrap();
            let prev_along = if line.orient == Orient::V {
                prev.y
            } else {
                prev.x
            };
            let prev_track = if line.orient == Orient::V {
                prev.x
            } else {
                prev.y
            };
            let has_next = k < lines.len() - 1;
            if (prev_track - line.coord).abs() > EPS {
                np.push(point_on(line, prev_along));
            }
            if has_next && lines[k + 1].orient == line.orient {
                let next = &lines[k + 1];
                if (line.coord - next.coord).abs() > EPS {
                    let junction = if line.orient == Orient::V {
                        (prev_along + next.from) / 2.0
                    } else {
                        shared_endpoint(line, next)
                    };
                    np.push(point_on(line, junction));
                    np.push(point_on(next, junction));
                } else if k == 0 || k == lines.len() - 2 {
                    np.push(point_on(line, shared_endpoint(line, next)));
                }
            } else if has_next {
                np.push(point_on(line, lines[k + 1].coord));
            } else {
                let end_along = if (line.from - prev_along).abs() < (line.to - prev_along).abs() {
                    line.to
                } else {
                    line.from
                };
                np.push(point_on(line, end_along));
            }
        }
        let last = *np.last().unwrap();
        if (last.x - p_dst.x).abs() > EPS || (last.y - p_dst.y).abs() > EPS {
            np.push(p_dst);
        }
        let first = np[0];
        if (first.x - p_src.x).abs() > EPS || (first.y - p_src.y).abs() > EPS {
            np.insert(0, p_src);
        }
        let mut filtered: Vec<Pt> = vec![np[0]];
        for p in &np[1..] {
            let prev = *filtered.last().unwrap();
            if (p.x - prev.x).abs() > EPS || (p.y - prev.y).abs() > EPS {
                filtered.push(*p);
            }
        }
        results[i] = Some(filtered);
    }
    // Write back, drop the layout-only edges, clamp the ends onto the nodes.
    for (i, &ix) in edge_ix.iter().enumerate() {
        if let Some(p) = results[i].take() {
            layout.edges[ix].points = Some(p);
        }
    }
    layout.edges.retain(|e| !e.is_layout_only);
    let idx = layout.index();
    for e in &mut layout.edges {
        let Some(pts) = e.points.as_mut() else {
            continue;
        };
        if pts.len() < 2 {
            continue;
        }
        if let Some(&s) = idx.get(&e.start) {
            pts[0] = clamp(pts[0], &layout.nodes[s]);
        }
        if let Some(&d) = idx.get(&e.end) {
            let n = pts.len();
            pts[n - 1] = clamp(pts[n - 1], &layout.nodes[d]);
        }
    }
}

fn clamp(p: Pt, node: &LNode) -> Pt {
    let cx = node.x.unwrap_or(0.0);
    let cy = node.y.unwrap_or(0.0);
    let (w, h) = drawn_size(node, 0.0);
    if w <= 0.0 || h <= 0.0 {
        return p;
    }
    let (l, r, t, b) = (cx - w / 2.0, cx + w / 2.0, cy - h / 2.0, cy + h / 2.0);
    if p.x < l || p.x > r || p.y < t || p.y > b {
        return p;
    }
    let dl = p.x - l;
    let dr = r - p.x;
    let dt = p.y - t;
    let db = b - p.y;
    let m = dl.min(dr).min(dt).min(db);
    if m == dl {
        pt(l, p.y)
    } else if m == dr {
        pt(r, p.y)
    } else if m == dt {
        pt(p.x, t)
    } else {
        pt(p.x, b)
    }
}

struct TrackState {
    all: Vec<Routed>,
    arena: Vec<Pipe>,
    edge_segs: Vec<Vec<usize>>,
    dest_cache: HashMap<usize, (f64, f64, f64, f64)>,
}

fn overlap(a: (f64, f64), b: (f64, f64)) -> bool {
    a.0 < b.1 && b.0 < a.1
}

impl TrackState {
    fn same(r: &SegRef, s: &Routed) -> bool {
        r.edge == s.edge && r.seg == s.seg
    }

    fn try_swap(&mut self, s1: usize, s2: usize) -> bool {
        let (a, b) = (self.all[s1].clone(), self.all[s2].clone());
        let (p1, t1) = (a.pipe, a.track);
        let (p2, t2) = (b.pipe, b.track);
        let can12 = !self.arena[p2].tracks[t2]
            .segments
            .iter()
            .any(|r| !Self::same(r, &b) && overlap((r.from, r.to), (a.from, a.to)));
        let can21 = !self.arena[p1].tracks[t1]
            .segments
            .iter()
            .any(|r| !Self::same(r, &a) && overlap((r.from, r.to), (b.from, b.to)));
        if can12 && can21 {
            let t2_index = self.arena[p2].tracks[t2].index;
            let t1_index = self.arena[p1].tracks[t1].index;
            self.all[s1].track = t2_index;
            self.all[s2].track = t1_index;
            let mut n1: Vec<SegRef> = self.arena[p1].tracks[t1]
                .segments
                .iter()
                .filter(|r| !Self::same(r, &a))
                .cloned()
                .collect();
            n1.push(SegRef {
                edge: b.edge,
                seg: b.seg,
                from: b.from,
                to: b.to,
            });
            self.arena[p1].tracks[t1].segments = n1;
            let mut n2: Vec<SegRef> = self.arena[p2].tracks[t2]
                .segments
                .iter()
                .filter(|r| !Self::same(r, &b))
                .cloned()
                .collect();
            n2.push(SegRef {
                edge: a.edge,
                seg: a.seg,
                from: a.from,
                to: a.to,
            });
            self.arena[p2].tracks[t2].segments = n2;
            return true;
        }
        false
    }

    fn new_track(&mut self, pipe: usize) -> usize {
        let idx = self.arena[pipe].tracks.len();
        self.arena[pipe].tracks.push(Track {
            index: idx,
            segments: Vec::new(),
        });
        idx
    }

    fn move_to(&mut self, s: usize, track: usize) {
        let seg = self.all[s].clone();
        let old = &mut self.arena[seg.pipe].tracks[seg.track];
        old.segments.retain(|r| !Self::same(r, &seg));
        self.all[s].track = track;
        self.arena[seg.pipe].tracks[track].segments.push(SegRef {
            edge: seg.edge,
            seg: seg.seg,
            from: seg.from,
            to: seg.to,
        });
    }

    fn move_chain(&mut self, s: usize, track: usize) {
        let edge = self.all[s].edge;
        let pipe = self.all[s].pipe;
        for ix in self.edge_segs[edge].clone() {
            if self.all[ix].pipe == pipe {
                self.move_to(ix, track);
            }
        }
    }

    fn adjacent(&self, s: usize) -> Vec<usize> {
        let indices = &self.edge_segs[self.all[s].edge];
        let Some(p) = indices.iter().position(|&ix| ix == s) else {
            // `indexOf` gives -1: only the segment after index -1.
            return indices.first().copied().into_iter().collect();
        };
        let mut adj = Vec::new();
        if p > 0 {
            adj.push(indices[p - 1]);
        }
        if p + 1 < indices.len() {
            adj.push(indices[p + 1]);
        }
        adj
    }

    fn crossing(&self, a: usize, b: usize) -> bool {
        let (sa, sb) = (&self.all[a], &self.all[b]);
        if sa.orientation == sb.orientation {
            return false;
        }
        let (h, v) = if sa.orientation == Orient::H {
            (sa, sb)
        } else {
            (sb, sa)
        };
        let vc = self.arena[v.pipe].coord;
        let hc = self.arena[h.pipe].coord;
        vc > h.from && vc < h.to && hc > v.from && hc < v.to
    }

    fn available(&self, pipe: usize, s: usize) -> Option<usize> {
        let seg = &self.all[s];
        for t in &self.arena[pipe].tracks {
            let clash = t
                .segments
                .iter()
                .any(|r| !Self::same(r, seg) && overlap((r.from, r.to), (seg.from, seg.to)));
            if !clash {
                return Some(t.index);
            }
        }
        None
    }

    fn conflict(&self, s1: usize, s2: usize) -> bool {
        let (a, b) = (&self.all[s1], &self.all[s2]);
        if a.track == b.track {
            return overlap((a.from, a.to), (b.from, b.to));
        }
        let adj1 = self.adjacent(s1);
        let adj2 = self.adjacent(s2);
        adj1.iter()
            .any(|&x| adj2.iter().any(|&y| self.crossing(x, y)))
    }

    fn resolve(&mut self, s1: usize, s2: usize, chain: bool) {
        if self.try_swap(s1, s2) {
            return;
        }
        let pipe = self.all[s1].pipe;
        let t = match self.available(pipe, s2) {
            Some(t) => t,
            None => self.new_track(pipe),
        };
        if chain {
            self.move_chain(s2, t);
        } else {
            self.move_to(s2, t);
        }
    }

    fn resolve_handles(&mut self, handles: &[usize]) -> usize {
        let mut crossings = 0;
        for i in 0..handles.len() {
            for j in i + 1..handles.len() {
                let (h1, h2) = (handles[i], handles[j]);
                if self.all[h1].pipe != self.all[h2].pipe {
                    continue;
                }
                if self.conflict(h1, h2) {
                    crossings += 1;
                    self.resolve(h1, h2, true);
                }
            }
        }
        crossings
    }

    /// `getDestInfo`: (dest, deviation, base, delta).
    fn dest_info(&mut self, edge: usize) -> (f64, f64, f64, f64) {
        if let Some(&d) = self.dest_cache.get(&edge) {
            return d;
        }
        let indices = &self.edge_segs[edge];
        if indices.is_empty() {
            self.dest_cache.insert(edge, (0.0, 0.0, 0.0, 0.0));
            return (0.0, 0.0, 0.0, 0.0);
        }
        let base = self.arena[self.all[indices[0]].pipe].coord;
        let mut dest = base;
        for &ix in &indices[1..] {
            let s = &self.all[ix];
            if s.orientation == Orient::H {
                dest = if (s.from - base).abs() > (s.to - base).abs() {
                    s.from
                } else {
                    s.to
                };
                break;
            }
        }
        let info = (dest, (dest - base).abs(), base, dest - base);
        self.dest_cache.insert(edge, info);
        info
    }

    fn fix_source_handles(
        &mut self,
        edges: &[&super::LEdge],
        nodes: &HashMap<&str, &LNode>,
    ) -> usize {
        let mut crossings = 0;
        let mut by_source: Vec<(String, Vec<usize>)> = Vec::new();
        for (i, e) in edges.iter().enumerate() {
            if self.edge_segs[i].is_empty() || e.start.is_empty() {
                continue;
            }
            match by_source.iter_mut().find(|(k, _)| *k == e.start) {
                Some((_, v)) => v.push(i),
                None => by_source.push((e.start.clone(), vec![i])),
            }
        }
        let distance = |i: usize| -> f64 {
            let e = edges[i];
            match (nodes.get(e.start.as_str()), nodes.get(e.end.as_str())) {
                (Some(s), Some(d)) => {
                    (d.x.unwrap_or(0.0) - s.x.unwrap_or(0.0)).abs()
                        + (d.y.unwrap_or(0.0) - s.y.unwrap_or(0.0)).abs()
                }
                _ => 0.0,
            }
        };
        for (_, mut grp) in by_source {
            for &k in &grp {
                self.dest_info(k);
            }
            let cache = self.dest_cache.clone();
            js_sort(&mut grp, |&a, &b| {
                let ia = cache[&a];
                let ib = cache[&b];
                if (ia.1 - ib.1).abs() > 1.0 {
                    return num_ord(ia.1 - ib.1);
                }
                if (ia.0 - ib.0).abs() > 1.0 {
                    return num_ord(ia.0 - ib.0);
                }
                let (da, db) = (distance(a), distance(b));
                if (da - db).abs() > 1.0 {
                    return num_ord(db - da);
                }
                let (la, lb) = (self.edge_segs[a].len(), self.edge_segs[b].len());
                if la != lb {
                    return la.cmp(&lb);
                }
                if la == 1 {
                    let sa = &self.all[self.edge_segs[a][0]];
                    let sb = &self.all[self.edge_segs[b][0]];
                    let (da, db) = ((sa.to - sa.from).abs(), (sb.to - sb.from).abs());
                    if (da - db).abs() > 1.0 {
                        return num_ord(da - db);
                    }
                }
                Ordering::Equal
            });
            let handles: Vec<usize> = grp.iter().map(|&e| self.edge_segs[e][0]).collect();
            crossings += self.resolve_handles(&handles);
        }
        crossings
    }

    fn fix_target_handles(&mut self, edges: &[&super::LEdge]) -> usize {
        let mut crossings = 0;
        let mut by_target: Vec<(String, Vec<usize>)> = Vec::new();
        for (i, e) in edges.iter().enumerate() {
            if self.edge_segs[i].is_empty() || e.end.is_empty() {
                continue;
            }
            match by_target.iter_mut().find(|(k, _)| *k == e.end) {
                Some((_, v)) => v.push(i),
                None => by_target.push((e.end.clone(), vec![i])),
            }
        }
        for (_, mut grp) in by_target {
            let dist = |e: usize| -> f64 {
                let ix = &self.edge_segs[e];
                if ix.len() < 2 {
                    return 0.0;
                }
                let prev = &self.all[ix[ix.len() - 2]];
                (prev.to - prev.from).abs()
            };
            js_sort(&mut grp, |&a, &b| {
                let (sa, sb) = (dist(a), dist(b));
                if (sa - sb).abs() > 0.1 {
                    return num_ord(sa - sb);
                }
                a.cmp(&b)
            });
            let handles: Vec<usize> = grp
                .iter()
                .map(|&e| *self.edge_segs[e].last().unwrap())
                .collect();
            crossings += self.resolve_handles(&handles);
        }
        crossings
    }

    fn fix_pipes(&mut self, listed: &[usize]) -> usize {
        let mut crossings = 0;
        for &p in listed {
            let mut segs: Vec<usize> = Vec::new();
            for t in &self.arena[p].tracks {
                for r in &t.segments {
                    if let Some(&ix) = self.edge_segs[r.edge]
                        .iter()
                        .find(|&&ix| self.all[ix].seg == r.seg)
                    {
                        segs.push(ix);
                    }
                }
            }
            js_sort(&mut segs, |&a, &b| {
                let (sa, sb) = (&self.all[a], &self.all[b]);
                sa.edge.cmp(&sb.edge).then(sa.seg.cmp(&sb.seg))
            });
            for i in 0..segs.len() {
                for j in i + 1..segs.len() {
                    if self.conflict(segs[i], segs[j]) {
                        crossings += 1;
                        self.resolve(segs[i], segs[j], false);
                    }
                }
            }
        }
        crossings
    }
}
