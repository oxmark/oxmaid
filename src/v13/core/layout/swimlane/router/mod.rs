//! The orthogonal router (`orthogonalRouter/router.ts`): each edge leaves and enters its
//! nodes on a chosen side, runs an A* search over the pipes (lines beside the obstacles),
//! and shares the pipes with other edges on separate tracks.
//!
//! The router only ever runs top to bottom (`routeForDirection` turns sideways flows), so
//! its `isLR` branches never run and are left out.

mod grid;

use std::rc::Rc;

use crate::grid::hash::{HashMap, HashSet};
use grid::{first_pipe_near, Obstacle, ObstacleLines, OpenEntry, OpenList, RoutedSegmentIndex};

use super::config::{is_diamond_shape, is_hexagon_shape};
use super::lanes::LaneModel;
use super::{hypot, jmax, jmin, js_sort, ord, pt, sign, Data, Node, PointKeys, Pt, RSide};
use crate::v13::core::layout::types::Dir;

const EPS: f64 = 1e-6;
const NODE_PADDING: f64 = 8.0;
const HORIZONTAL_PIPE_MARGIN: f64 = 15.0;
const VERTICAL_PIPE_MARGIN: f64 = 15.0;
const ROUTING_MARGIN: f64 = 25.0;
const ANCHOR_OFFSET: f64 = 20.0;
const TRACK_SPACING: f64 = 10.0;
const CROSSING_PENALTY: f64 = 1e3;
const MIN_PORT_SPACING: f64 = 8.0;
const MAX_PORT_SPACING: f64 = 20.0;

fn vertical_side(s: RSide) -> bool {
    matches!(s, RSide::Top | RSide::Bottom)
}

/// `chooseOrthogonalSide`.
fn choose_side(node: &Node, target: Pt, fallback: RSide) -> RSide {
    let dx = target.x - node.x.unwrap_or(0.0);
    let dy = target.y - node.y.unwrap_or(0.0);
    let (adx, ady) = (dx.abs(), dy.abs());
    if adx < EPS && ady < EPS {
        return fallback;
    }
    if ady > EPS && ady * 3.0 >= adx {
        return if dy > 0.0 { RSide::Bottom } else { RSide::Top };
    }
    if adx > EPS {
        return if dx > 0.0 { RSide::Right } else { RSide::Left };
    }
    fallback
}

/// `drawnSize` (the engine's nodes carry no drawn extent).
fn drawn_size(node: &Node, fallback: f64) -> (f64, f64) {
    (
        node.width.unwrap_or(fallback),
        node.height.unwrap_or(fallback),
    )
}

fn port_for_side(node: &Node, side: RSide) -> Pt {
    let (w, h) = drawn_size(node, 10.0);
    let (cx, cy) = (node.x.unwrap_or(0.0), node.y.unwrap_or(0.0));
    match side {
        RSide::Top => pt(cx, cy - h / 2.0),
        RSide::Bottom => pt(cx, cy + h / 2.0),
        RSide::Left => pt(cx - w / 2.0, cy),
        RSide::Right => pt(cx + w / 2.0, cy),
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Orient {
    H,
    V,
}

/// A track's record of a segment.
#[derive(Clone, Copy, Debug)]
struct TrackRef {
    edge: usize,
    seg: usize,
    from: f64,
    to: f64,
}

#[derive(Clone, Debug)]
struct Track {
    index: usize,
    segments: Vec<TrackRef>,
}

#[derive(Clone, Debug)]
struct Pipe {
    orient: Orient,
    coord: f64,
    span_min: f64,
    span_max: f64,
    tracks: Vec<Option<Track>>,
}

/// A routed segment (`allRoutedSegments`).
#[derive(Clone, Copy, Debug)]
struct Seg {
    edge: usize,
    seg: usize,
    orient: Orient,
    pipe: usize,
    track: usize,
    from: f64,
    to: f64,
}

/// The pipes, with the registry `getOrAddPipe` searches indexed by coordinate.
struct Pipes {
    arena: Vec<Pipe>,
    /// The registered pipes (`pipes`), in order.
    list: Vec<usize>,
    /// Per orientation, `(coord, pipe)` sorted by coord.
    by_coord: [Vec<(f64, usize)>; 2],
}

fn ok(o: Orient) -> usize {
    match o {
        Orient::H => 0,
        Orient::V => 1,
    }
}

impl Pipes {
    /// `getOrAddPipe`: the first registered pipe of `orient` within 1 of `coord`, else a new one.
    fn get_or_add(&mut self, orient: Orient, coord: f64, span_min: f64, span_max: f64) -> usize {
        let list = &self.by_coord[ok(orient)];
        let mut found: Option<usize> = None;
        if !coord.is_nan() {
            let mut i = list.partition_point(|&(c, _)| c <= coord - 1.0);
            while i < list.len() && list[i].0 < coord + 1.0 {
                let (c, p) = list[i];
                if (c - coord).abs() < 1.0 && found.is_none_or(|f| p < f) {
                    found = Some(p);
                }
                i += 1;
            }
        }
        let p = match found {
            Some(p) => p,
            None => {
                let p = self.arena.len();
                self.arena.push(Pipe {
                    orient,
                    coord,
                    span_min,
                    span_max,
                    tracks: Vec::new(),
                });
                self.list.push(p);
                let list = &mut self.by_coord[ok(orient)];
                let at = list.partition_point(|&(c, _)| c < coord);
                list.insert(at, (coord, p));
                p
            }
        };
        let pipe = &mut self.arena[p];
        pipe.span_min = jmin(pipe.span_min, span_min);
        pipe.span_max = jmax(pipe.span_max, span_max);
        p
    }

    /// The registered pipes of `orient` with `lo <= coord <= hi`, by coord.
    fn within(&self, orient: Orient, lo: f64, hi: f64) -> Vec<f64> {
        let list = &self.by_coord[ok(orient)];
        let start = list.partition_point(|&(c, _)| c < lo);
        list[start..]
            .iter()
            .take_while(|&&(c, _)| c <= hi)
            .map(|&(c, _)| c)
            .collect()
    }
}

/// A router edge: a non-layout-only data edge.
struct REdge {
    orig: usize,
    start: Rc<str>,
    end: Rc<str>,
    has_label_node: bool,
    points: Option<Vec<Pt>>,
}

#[derive(Clone, Copy, Debug)]
struct SideInfo {
    edge: usize,
    src: usize,
    dst: usize,
    src_side: RSide,
    dst_side: RSide,
    abs_dx: f64,
    abs_dy: f64,
    dx_sign: f64,
    dy_sign: f64,
}

#[derive(Clone, Copy, Debug)]
struct DestInfo {
    dest: f64,
    deviation: f64,
    delta: f64,
}

struct Router<'a> {
    nodes: &'a [Node],
    edges: Vec<REdge>,
    node_by_id: HashMap<&'a str, usize>,
    obstacles: Vec<Obstacle>,
    pipes: Pipes,
    segs: Vec<Seg>,
    edge_segs: Vec<Vec<usize>>,
    dest_cache: HashMap<usize, DestInfo>,
}

impl Router<'_> {
    /// `isSegmentBlocked`.
    fn segment_blocked(&self, p1: Pt, p2: Pt, start: &str, end: &str) -> bool {
        let (sx0, sx1) = (jmin(p1.x, p2.x), jmax(p1.x, p2.x));
        let (sy0, sy1) = (jmin(p1.y, p2.y), jmax(p1.y, p2.y));
        let horizontal = (p1.x - p2.x).abs() > EPS;
        self.obstacles.iter().any(|o| {
            if (!start.is_empty() && &*o.node_id == start)
                || (!end.is_empty() && &*o.node_id == end)
            {
                return false;
            }
            if horizontal {
                o.min_y < p1.y && o.max_y > p1.y && o.max_x > sx0 && o.min_x < sx1
            } else {
                o.min_x < p1.x && o.max_x > p1.x && o.max_y > sy0 && o.min_y < sy1
            }
        })
    }

    fn node(&self, id: &str) -> Option<&Node> {
        self.node_by_id.get(id).map(|&i| &self.nodes[i])
    }

    fn same_ref(r: &TrackRef, s: &Seg) -> bool {
        r.edge == s.edge && r.seg == s.seg
    }

    fn overlap(a_from: f64, a_to: f64, b_from: f64, b_to: f64) -> bool {
        a_from < b_to && b_from < a_to
    }

    fn track(&self, pipe: usize, t: usize) -> &Track {
        self.pipes.arena[pipe].tracks[t].as_ref().expect("track")
    }

    fn track_mut(&mut self, pipe: usize, t: usize) -> &mut Track {
        self.pipes.arena[pipe].tracks[t].as_mut().expect("track")
    }

    /// `trySwapSegmentsAcrossTracks`.
    fn try_swap(&mut self, s1: usize, s2: usize) -> bool {
        let (a, b) = (self.segs[s1], self.segs[s2]);
        let (t1, t2) = (a.track, b.track);
        let can1 = !self
            .track(b.pipe, t2)
            .segments
            .iter()
            .any(|r| !Self::same_ref(r, &b) && Self::overlap(r.from, r.to, a.from, a.to));
        let can2 = !self
            .track(a.pipe, t1)
            .segments
            .iter()
            .any(|r| !Self::same_ref(r, &a) && Self::overlap(r.from, r.to, b.from, b.to));
        if !(can1 && can2) {
            return false;
        }
        self.segs[s1].track = t2;
        self.segs[s2].track = t1;
        let tr1 = self.track_mut(a.pipe, t1);
        tr1.segments.retain(|r| !Self::same_ref(r, &a));
        tr1.segments.push(TrackRef {
            edge: b.edge,
            seg: b.seg,
            from: b.from,
            to: b.to,
        });
        let tr2 = self.track_mut(b.pipe, t2);
        tr2.segments.retain(|r| !Self::same_ref(r, &b));
        tr2.segments.push(TrackRef {
            edge: a.edge,
            seg: a.seg,
            from: a.from,
            to: a.to,
        });
        true
    }

    fn create_track(&mut self, pipe: usize) -> usize {
        let tracks = &mut self.pipes.arena[pipe].tracks;
        let idx = tracks.len();
        tracks.push(Some(Track {
            index: idx,
            segments: Vec::new(),
        }));
        idx
    }

    fn move_to_track(&mut self, s: usize, t: usize) {
        let seg = self.segs[s];
        self.track_mut(seg.pipe, seg.track)
            .segments
            .retain(|r| !Self::same_ref(r, &seg));
        self.segs[s].track = t;
        self.track_mut(seg.pipe, t).segments.push(TrackRef {
            edge: seg.edge,
            seg: seg.seg,
            from: seg.from,
            to: seg.to,
        });
    }

    fn move_chain_to_track(&mut self, s: usize, t: usize) {
        let pipe = self.segs[s].pipe;
        let indices = self.edge_segs[self.segs[s].edge].clone();
        for idx in indices {
            if self.segs[idx].pipe == pipe {
                self.move_to_track(idx, t);
            }
        }
    }

    fn adjacent(&self, s: usize) -> Vec<usize> {
        let indices = &self.edge_segs[self.segs[s].edge];
        let Some(k) = indices.iter().position(|&i| i == s) else {
            // `indexOf` -1: the first index's neighbour only.
            return indices.first().copied().into_iter().collect();
        };
        let mut adj = Vec::with_capacity(2);
        if k > 0 {
            adj.push(indices[k - 1]);
        }
        if k + 1 < indices.len() {
            adj.push(indices[k + 1]);
        }
        adj
    }

    fn any_crossing(&self, a: usize, b: usize) -> bool {
        let (a, b) = (self.segs[a], self.segs[b]);
        if a.orient == b.orient {
            return false;
        }
        let (h, v) = if a.orient == Orient::H {
            (a, b)
        } else {
            (b, a)
        };
        let vc = self.pipes.arena[v.pipe].coord;
        let hc = self.pipes.arena[h.pipe].coord;
        vc > h.from && vc < h.to && hc > v.from && hc < v.to
    }

    fn available_track(&self, pipe: usize, s: usize) -> Option<usize> {
        let seg = self.segs[s];
        for t in self.pipes.arena[pipe].tracks.iter().flatten() {
            if !t
                .segments
                .iter()
                .any(|r| !Self::same_ref(r, &seg) && Self::overlap(r.from, r.to, seg.from, seg.to))
            {
                return Some(t.index);
            }
        }
        None
    }

    fn conflict(&self, s1: usize, s2: usize) -> bool {
        let (a, b) = (self.segs[s1], self.segs[s2]);
        if a.track == b.track {
            return Self::overlap(a.from, a.to, b.from, b.to);
        }
        let adj1 = self.adjacent(s1);
        let adj2 = self.adjacent(s2);
        adj1.iter()
            .any(|&x| adj2.iter().any(|&y| self.any_crossing(x, y)))
    }

    fn resolve(&mut self, s1: usize, s2: usize, chain: bool) {
        if self.try_swap(s1, s2) {
            return;
        }
        let pipe = self.segs[s1].pipe;
        let t = match self.available_track(pipe, s2) {
            Some(t) => t,
            None => self.create_track(pipe),
        };
        if chain {
            self.move_chain_to_track(s2, t);
        } else {
            self.move_to_track(s2, t);
        }
    }

    fn resolve_handles(&mut self, handles: &[usize]) -> usize {
        let mut crossings = 0;
        for i in 0..handles.len() {
            for j in i + 1..handles.len() {
                let (h1, h2) = (handles[i], handles[j]);
                if self.segs[h1].pipe != self.segs[h2].pipe {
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

    fn dest_info(&mut self, edge: usize) -> DestInfo {
        if let Some(&d) = self.dest_cache.get(&edge) {
            return d;
        }
        let indices = &self.edge_segs[edge];
        let info = if indices.is_empty() {
            DestInfo {
                dest: 0.0,
                deviation: 0.0,
                delta: 0.0,
            }
        } else {
            let base = self.pipes.arena[self.segs[indices[0]].pipe].coord;
            let mut dest = base;
            for &idx in &indices[1..] {
                let s = self.segs[idx];
                if s.orient == Orient::H {
                    dest = if (s.from - base).abs() > (s.to - base).abs() {
                        s.from
                    } else {
                        s.to
                    };
                    break;
                }
            }
            DestInfo {
                dest,
                deviation: (dest - base).abs(),
                delta: dest - base,
            }
        };
        self.dest_cache.insert(edge, info);
        info
    }

    fn edge_distance(&self, e: usize) -> f64 {
        let edge = &self.edges[e];
        if edge.start.is_empty() || edge.end.is_empty() {
            return 0.0;
        }
        let (Some(s), Some(d)) = (self.node(&edge.start), self.node(&edge.end)) else {
            return 0.0;
        };
        (d.x.unwrap_or(0.0) - s.x.unwrap_or(0.0)).abs()
            + (d.y.unwrap_or(0.0) - s.y.unwrap_or(0.0)).abs()
    }

    fn fix_source_handles(&mut self) -> usize {
        let mut groups: Vec<Vec<usize>> = Vec::new();
        let mut slot: HashMap<Rc<str>, usize> = HashMap::default();
        for i in 0..self.edges.len() {
            if self.edge_segs[i].is_empty() || self.edges[i].start.is_empty() {
                continue;
            }
            let k = *slot.entry(self.edges[i].start.clone()).or_insert_with(|| {
                groups.push(Vec::new());
                groups.len() - 1
            });
            groups[k].push(i);
        }
        let mut crossings = 0;
        for mut grp in groups {
            for &e in &grp {
                self.dest_info(e);
            }
            let infos: HashMap<usize, DestInfo> =
                grp.iter().map(|&e| (e, self.dest_cache[&e])).collect();
            js_sort(&mut grp, |&a, &b| {
                let (ia, ib) = (infos[&a], infos[&b]);
                if (ia.deviation - ib.deviation).abs() > 1.0 {
                    return ord(ia.deviation - ib.deviation);
                }
                if (ia.dest - ib.dest).abs() > 1.0 {
                    return ord(ia.dest - ib.dest);
                }
                let (da, db) = (self.edge_distance(a), self.edge_distance(b));
                if (da - db).abs() > 1.0 {
                    return ord(db - da);
                }
                let (la, lb) = (self.edge_segs[a].len(), self.edge_segs[b].len());
                if la != lb {
                    return la.cmp(&lb);
                }
                if la == 1 {
                    let (sa, sb) = (
                        self.segs[self.edge_segs[a][0]],
                        self.segs[self.edge_segs[b][0]],
                    );
                    let span_a = (sa.to - sa.from).abs();
                    let span_b = (sb.to - sb.from).abs();
                    if (span_a - span_b).abs() > 1.0 {
                        return ord(span_a - span_b);
                    }
                }
                std::cmp::Ordering::Equal
            });
            let handles: Vec<usize> = grp.iter().map(|&e| self.edge_segs[e][0]).collect();
            crossings += self.resolve_handles(&handles);
        }
        crossings
    }

    fn fix_target_handles(&mut self) -> usize {
        let mut groups: Vec<Vec<usize>> = Vec::new();
        let mut slot: HashMap<Rc<str>, usize> = HashMap::default();
        for i in 0..self.edges.len() {
            if self.edge_segs[i].is_empty() || self.edges[i].end.is_empty() {
                continue;
            }
            let k = *slot.entry(self.edges[i].end.clone()).or_insert_with(|| {
                groups.push(Vec::new());
                groups.len() - 1
            });
            groups[k].push(i);
        }
        let mut crossings = 0;
        for mut grp in groups {
            let dist = |e: usize| {
                let idx = &self.edge_segs[e];
                if idx.len() < 2 {
                    return 0.0;
                }
                let prev = self.segs[idx[idx.len() - 2]];
                (prev.to - prev.from).abs()
            };
            js_sort(&mut grp, |&a, &b| {
                let (sa, sb) = (dist(a), dist(b));
                if (sa - sb).abs() > 0.1 {
                    return ord(sa - sb);
                }
                a.cmp(&b)
            });
            let handles: Vec<usize> = grp
                .iter()
                .map(|&e| *self.edge_segs[e].last().expect("segments"))
                .collect();
            crossings += self.resolve_handles(&handles);
        }
        crossings
    }

    fn fix_pipes(&mut self) -> usize {
        let mut crossings = 0;
        for pi in 0..self.pipes.list.len() {
            let pipe = self.pipes.list[pi];
            let mut segs: Vec<usize> = Vec::new();
            for t in self.pipes.arena[pipe].tracks.iter().flatten() {
                for r in &t.segments {
                    if let Some(&idx) = self.edge_segs[r.edge]
                        .iter()
                        .find(|&&ix| self.segs[ix].seg == r.seg)
                    {
                        segs.push(idx);
                    }
                }
            }
            js_sort(&mut segs, |&a, &b| {
                let (a, b) = (self.segs[a], self.segs[b]);
                a.edge.cmp(&b.edge).then(a.seg.cmp(&b.seg))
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

/// `routeEdgesOrthogonal`: writes each edge's route into its `points` and drops the
/// layout-only edges.
pub(crate) fn route_edges_orthogonal(data: &mut Data, _direction: Dir) {
    let nodes = &data.nodes;
    let mut node_by_id: HashMap<&str, usize> =
        HashMap::with_capacity_and_hasher(nodes.len(), Default::default());
    for (i, n) in nodes.iter().enumerate() {
        node_by_id.insert(n.id.as_str(), i);
    }
    let edges: Vec<REdge> = data
        .edges
        .iter()
        .enumerate()
        .filter(|(_, e)| !e.is_layout_only)
        .map(|(i, e)| REdge {
            orig: i,
            start: Rc::from(e.start.as_str()),
            end: Rc::from(e.end.as_str()),
            has_label_node: e.label_node_id.as_deref().is_some_and(|l| !l.is_empty()),
            points: e.points.clone().filter(|_| true),
        })
        .collect();
    // laneByNodeId: each lane and everything under it.
    let model = LaneModel::new(nodes);
    let mut children: HashMap<&str, Vec<usize>> = HashMap::default();
    for (i, n) in nodes.iter().enumerate() {
        if let Some(p) = n.parent() {
            children.entry(p).or_default().push(i);
        }
    }
    let mut lane_by_node: HashMap<&str, &str> = HashMap::default();
    for g in nodes.iter().filter(|n| model.is_lane(&n.id)) {
        let mut stack: Vec<&str> = vec![g.id.as_str()];
        let mut seen: HashSet<&str> = HashSet::default();
        while let Some(id) = stack.pop() {
            if !seen.insert(id) {
                continue;
            }
            lane_by_node.insert(id, g.id.as_str());
            if let Some(kids) = children.get(id) {
                for &k in kids.iter().rev() {
                    stack.push(nodes[k].id.as_str());
                }
            }
        }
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
                node_id: Rc::from(n.id.as_str()),
                min_x: x - w / 2.0 - NODE_PADDING,
                max_x: x + w / 2.0 + NODE_PADDING,
                min_y: y - h / 2.0 - NODE_PADDING,
                max_y: y + h / 2.0 + NODE_PADDING,
            }
        })
        .collect();
    let edge_count = edges.len();
    let mut r = Router {
        nodes,
        edges,
        node_by_id,
        obstacles,
        pipes: Pipes {
            arena: Vec::new(),
            list: Vec::new(),
            by_coord: [Vec::new(), Vec::new()],
        },
        segs: Vec::new(),
        edge_segs: vec![Vec::new(); edge_count],
        dest_cache: HashMap::default(),
    };
    let mut lines = ObstacleLines::new();
    let mut grid_keys = PointKeys::new(1);
    let mut routed_index = RoutedSegmentIndex::new();
    let mut straight: HashSet<usize> = HashSet::default();

    // routingOrder
    let mut order: Vec<(usize, i32, f64)> = (0..edge_count)
        .map(|idx| {
            let e = &r.edges[idx];
            if e.start.is_empty() || e.end.is_empty() {
                return (idx, 0, 0.0);
            }
            let s = r.node(&e.start);
            let d = r.node(&e.end);
            let sl = lane_by_node.get(&*e.start);
            let dl = lane_by_node.get(&*e.end);
            let cross = i32::from(matches!((sl, dl), (Some(a), Some(b)) if a != b));
            let (dx, dy) = match (s, d) {
                (Some(s), Some(d)) => (
                    (d.x.unwrap_or(0.0) - s.x.unwrap_or(0.0)).abs(),
                    (d.y.unwrap_or(0.0) - s.y.unwrap_or(0.0)).abs(),
                ),
                _ => (0.0, 0.0),
            };
            (idx, cross, dx + dy)
        })
        .collect();
    js_sort(&mut order, |a, b| {
        if a.1 != b.1 {
            return b.1.cmp(&a.1);
        }
        if (a.2 - b.2).abs() > 1.0 {
            return ord(a.2 - b.2);
        }
        a.0.cmp(&b.0)
    });

    // Sides.
    let mut incident: HashMap<Rc<str>, usize> = HashMap::default();
    for e in &r.edges {
        if e.start.is_empty() || e.end.is_empty() || e.start == e.end {
            continue;
        }
        *incident.entry(e.start.clone()).or_insert(0) += 1;
        *incident.entry(e.end.clone()).or_insert(0) += 1;
    }
    let mut side_info: Vec<Option<SideInfo>> = vec![None; edge_count];
    for i in 0..edge_count {
        let e = &r.edges[i];
        if e.start.is_empty() || e.end.is_empty() || e.start == e.end {
            continue;
        }
        if e.points.as_ref().is_some_and(|p| !p.is_empty()) {
            continue;
        }
        let (Some(&si), Some(&di)) = (r.node_by_id.get(&*e.start), r.node_by_id.get(&*e.end))
        else {
            continue;
        };
        let (src, dst) = (&nodes[si], &nodes[di]);
        let sp = pt(src.x.unwrap_or(0.0), src.y.unwrap_or(0.0));
        let dp = pt(dst.x.unwrap_or(0.0), dst.y.unwrap_or(0.0));
        let dx = dp.x - sp.x;
        let dy = dp.y - sp.y;
        side_info[i] = Some(SideInfo {
            edge: i,
            src: si,
            dst: di,
            src_side: choose_side(src, dp, RSide::Bottom),
            dst_side: choose_side(dst, sp, RSide::Bottom),
            abs_dx: dx.abs(),
            abs_dy: dy.abs(),
            dx_sign: sign(dx),
            dy_sign: sign(dy),
        });
    }
    let infos: Vec<usize> = (0..edge_count)
        .filter(|&i| side_info[i].is_some())
        .collect();
    let preference = |info: &SideInfo| {
        if vertical_side(info.src_side) {
            if info.abs_dx == 0.0 {
                f64::INFINITY
            } else {
                info.abs_dy / info.abs_dx
            }
        } else if info.abs_dy == 0.0 {
            f64::INFINITY
        } else {
            info.abs_dx / info.abs_dy
        }
    };
    let secondary_sides = |info: &SideInfo| -> Vec<RSide> {
        if vertical_side(info.src_side) {
            if info.dx_sign == 0.0 {
                return vec![RSide::Right, RSide::Left];
            }
            return vec![if info.dx_sign > 0.0 {
                RSide::Right
            } else {
                RSide::Left
            }];
        }
        if info.dy_sign == 0.0 {
            return vec![RSide::Bottom, RSide::Top];
        }
        vec![if info.dy_sign > 0.0 {
            RSide::Bottom
        } else {
            RSide::Top
        }]
    };
    let mut source_groups: Vec<Vec<usize>> = Vec::new();
    {
        let mut slot: HashMap<(usize, RSide), usize> = HashMap::default();
        for &i in &infos {
            let info = side_info[i].expect("info");
            let k = *slot
                .entry((r.edge_key_start(i), info.src_side))
                .or_insert_with(|| {
                    source_groups.push(Vec::new());
                    source_groups.len() - 1
                });
            source_groups[k].push(i);
        }
    }
    // Loads keyed by node id and side.
    let mut load: HashMap<(Rc<str>, RSide), i64> = HashMap::default();
    let get_load = |load: &HashMap<(Rc<str>, RSide), i64>, id: &Rc<str>, s: RSide| {
        load.get(&(id.clone(), s)).copied().unwrap_or(0)
    };
    for &i in &infos {
        let info = side_info[i].expect("info");
        let (s, d) = (r.edges[i].start.clone(), r.edges[i].end.clone());
        *load.entry((s, info.src_side)).or_insert(0) += 1;
        *load.entry((d, info.dst_side)).or_insert(0) += 1;
    }
    for mut group in source_groups {
        if group.len() < 2 {
            continue;
        }
        js_sort(&mut group, |&a, &b| {
            let (ia, ib) = (side_info[a].expect("info"), side_info[b].expect("info"));
            let (sa, sb) = (preference(&ia), preference(&ib));
            if (sa - sb).abs() > 1e-9 {
                return ord(sb - sa);
            }
            ia.edge.cmp(&ib.edge)
        });
        for &i in &group[1..] {
            let info = side_info[i].expect("info");
            let src = r.edges[i].start.clone();
            let primary = get_load(&load, &src, info.src_side);
            let sides = secondary_sides(&info);
            let mut secondary = sides[0];
            for &s in &sides[1..] {
                if get_load(&load, &src, s) < get_load(&load, &src, secondary) {
                    secondary = s;
                }
            }
            let secondary_load = get_load(&load, &src, secondary);
            if secondary_load >= primary {
                continue;
            }
            load.insert((src.clone(), info.src_side), primary - 1);
            load.insert((src, secondary), secondary_load + 1);
            side_info[i].as_mut().expect("info").src_side = secondary;
        }
    }
    let mut in_sides: HashMap<Rc<str>, HashSet<RSide>> = HashMap::default();
    for &i in &infos {
        let info = side_info[i].expect("info");
        in_sides
            .entry(r.edges[i].end.clone())
            .or_default()
            .insert(info.dst_side);
    }
    for &i in &infos {
        let info = side_info[i].expect("info");
        if !is_diamond_shape(nodes[info.src].shape.as_deref()) {
            continue;
        }
        let src = r.edges[i].start.clone();
        let Some(ins) = in_sides.get(&src) else {
            continue;
        };
        if !ins.contains(&info.src_side) {
            continue;
        }
        let secondary = secondary_sides(&info)[0];
        if ins.contains(&secondary) || get_load(&load, &src, secondary) > 0 {
            continue;
        }
        let primary = get_load(&load, &src, info.src_side);
        load.insert((src.clone(), info.src_side), (primary - 1).max(0));
        load.insert((src, secondary), 1);
        side_info[i].as_mut().expect("info").src_side = secondary;
    }
    let mut out_sides: HashMap<Rc<str>, HashSet<RSide>> = HashMap::default();
    for &i in &infos {
        let info = side_info[i].expect("info");
        out_sides
            .entry(r.edges[i].start.clone())
            .or_default()
            .insert(info.src_side);
    }
    for &i in &infos {
        let info = side_info[i].expect("info");
        if !is_hexagon_shape(nodes[info.dst].shape.as_deref()) {
            continue;
        }
        let dst = r.edges[i].end.clone();
        let src = r.edges[i].start.clone();
        let Some(outs) = out_sides.get(&dst) else {
            continue;
        };
        if !outs.contains(&info.dst_side) {
            continue;
        }
        let secondary = if vertical_side(info.dst_side) {
            if info.dx_sign >= 0.0 {
                RSide::Left
            } else {
                RSide::Right
            }
        } else if info.dy_sign >= 0.0 {
            RSide::Top
        } else {
            RSide::Bottom
        };
        if outs.contains(&secondary) || get_load(&load, &dst, secondary) > 0 {
            continue;
        }
        let primary = get_load(&load, &dst, info.dst_side);
        load.insert((dst.clone(), info.dst_side), (primary - 1).max(0));
        load.insert((dst, secondary), 1);
        side_info[i].as_mut().expect("info").dst_side = secondary;
        let facing = if info.dy_sign >= 0.0 {
            RSide::Bottom
        } else {
            RSide::Top
        };
        let src_side = info.src_side;
        if vertical_side(secondary)
            && in_sides.get(&src).is_some_and(|s| s.contains(&src_side))
            && !in_sides.get(&src).is_some_and(|s| s.contains(&facing))
            && get_load(&load, &src, facing) == 0
        {
            let src_load = get_load(&load, &src, src_side);
            load.insert((src.clone(), src_side), (src_load - 1).max(0));
            load.insert((src, facing), 1);
            side_info[i].as_mut().expect("info").src_side = facing;
        }
    }
    // Port groups: (node id, side, is source) → (edge, opposite coord).
    let mut port_groups: Vec<((Rc<str>, RSide, bool), Vec<(usize, f64)>)> = Vec::new();
    let mut port_slot: HashMap<(Rc<str>, RSide, bool), usize> = HashMap::default();
    let mut add_port = |key: (Rc<str>, RSide, bool), v: (usize, f64)| {
        let k = *port_slot.entry(key.clone()).or_insert_with(|| {
            port_groups.push((key, Vec::new()));
            port_groups.len() - 1
        });
        port_groups[k].1.push(v);
    };
    for &i in &infos {
        let info = side_info[i].expect("info");
        let (src, dst) = (&nodes[info.src], &nodes[info.dst]);
        let dst_coord = if vertical_side(info.src_side) {
            dst.x.unwrap_or(0.0)
        } else {
            dst.y.unwrap_or(0.0)
        };
        add_port(
            (r.edges[i].start.clone(), info.src_side, true),
            (i, dst_coord),
        );
        let src_coord = if vertical_side(info.dst_side) {
            src.x.unwrap_or(0.0)
        } else {
            src.y.unwrap_or(0.0)
        };
        add_port(
            (r.edges[i].end.clone(), info.dst_side, false),
            (i, src_coord),
        );
    }
    let mut port_offsets: HashMap<(usize, bool), f64> = HashMap::default();
    for (key, group) in port_groups.iter_mut() {
        if group.len() < 2 {
            continue;
        }
        js_sort(group, |a, b| ord(a.1 - b.1));
        let Some(node) = r.node(&key.0) else { continue };
        let (w, h) = drawn_size(node, 10.0);
        let side_length = if key.1.horizontal() { h } else { w };
        let effective = if is_diamond_shape(node.shape.as_deref()) {
            side_length * 0.3
        } else {
            side_length
        };
        let n = group.len() as f64;
        let spacing = jmin(
            jmin(MAX_PORT_SPACING, effective / (n - 1.0)),
            jmax(MIN_PORT_SPACING, effective / (n + 1.0)),
        );
        let total = spacing * (n - 1.0);
        let start = -total / 2.0;
        for (j, &(edge, _)) in group.iter().enumerate() {
            port_offsets.insert((edge, key.2), start + j as f64 * spacing);
        }
    }
    let group_len = |id: &Rc<str>, side: RSide, src: bool| {
        port_slot
            .get(&(id.clone(), side, src))
            .map_or(0, |&k| port_groups[k].1.len())
    };
    let face_has_label = |r: &Router, id: &Rc<str>, side: RSide| {
        if id.is_empty() {
            return false;
        }
        [true, false].iter().any(|&src| {
            port_slot.get(&(id.clone(), side, src)).is_some_and(|&k| {
                port_groups[k]
                    .1
                    .iter()
                    .any(|&(e, _)| r.edges[e].has_label_node)
            })
        })
    };
    let ports_for_edge = |i: usize, src: &Node, dst: &Node| -> (Pt, Pt, RSide, RSide) {
        let info = side_info[i];
        let src_target = pt(dst.x.unwrap_or(0.0), dst.y.unwrap_or(0.0));
        let dst_target = pt(src.x.unwrap_or(0.0), src.y.unwrap_or(0.0));
        let src_side = info.map_or_else(
            || choose_side(src, src_target, RSide::Bottom),
            |s| s.src_side,
        );
        let dst_side = info.map_or_else(
            || choose_side(dst, dst_target, RSide::Bottom),
            |s| s.dst_side,
        );
        let mut ps = match info {
            Some(s) => port_for_side(src, s.src_side),
            None => port_for_side(src, choose_side(src, src_target, RSide::Bottom)),
        };
        let mut pd = match info {
            Some(s) => port_for_side(dst, s.dst_side),
            None => port_for_side(dst, choose_side(dst, dst_target, RSide::Top)),
        };
        let apply = |p: Pt, side: RSide, off: f64| {
            if vertical_side(side) {
                pt(p.x + off, p.y)
            } else {
                pt(p.x, p.y + off)
            }
        };
        if let Some(&o) = port_offsets.get(&(i, true)) {
            ps = apply(ps, src_side, o);
        }
        if let Some(&o) = port_offsets.get(&(i, false)) {
            pd = apply(pd, dst_side, o);
        }
        (ps, pd, src_side, dst_side)
    };

    // Routing.
    for &i in &order.iter().map(|o| o.0).collect::<Vec<_>>() {
        r.edge_segs[i] = Vec::new();
        let (start, end) = (r.edges[i].start.clone(), r.edges[i].end.clone());
        if start.is_empty() || end.is_empty() {
            continue;
        }
        if r.edges[i].points.as_ref().is_some_and(|p| !p.is_empty()) {
            continue;
        }
        if start == end {
            continue;
        }
        let (Some(&si), Some(&di)) = (r.node_by_id.get(&*start), r.node_by_id.get(&*end)) else {
            continue;
        };
        let (src, dst) = (&nodes[si], &nodes[di]);
        let (p_src_port, p_dst_port, src_side, dst_side) = ports_for_edge(i, src, dst);
        let mut src_anchor = p_src_port;
        let mut dst_anchor = p_dst_port;
        let src_vertical = vertical_side(src_side);
        let dst_vertical = vertical_side(dst_side);
        if src_vertical {
            src_anchor.y = if p_src_port.y > src.y.unwrap_or(0.0) {
                p_src_port.y + ANCHOR_OFFSET
            } else {
                p_src_port.y - ANCHOR_OFFSET
            };
        } else {
            src_anchor.x = if p_src_port.x > src.x.unwrap_or(0.0) {
                p_src_port.x + ANCHOR_OFFSET
            } else {
                p_src_port.x - ANCHOR_OFFSET
            };
        }
        if dst_vertical {
            dst_anchor.y = if p_dst_port.y > dst.y.unwrap_or(0.0) {
                p_dst_port.y + ANCHOR_OFFSET
            } else {
                p_dst_port.y - ANCHOR_OFFSET
            };
        } else {
            dst_anchor.x = if p_dst_port.x > dst.x.unwrap_or(0.0) {
                p_dst_port.x + ANCHOR_OFFSET
            } else {
                p_dst_port.x - ANCHOR_OFFSET
            };
        }
        let inside_obstacle = |r: &Router, p: Pt| -> Option<usize> {
            r.obstacles.iter().position(|o| {
                *o.node_id != *start
                    && *o.node_id != *end
                    && p.x > o.min_x
                    && p.x < o.max_x
                    && p.y > o.min_y
                    && p.y < o.max_y
            })
        };
        // obstacleDetour: (x, y, leaves positive side).
        let detour = |port: Pt,
                      node: &Node,
                      opposite: &Node,
                      o: &Obstacle,
                      vertical: bool|
         -> (f64, f64, bool) {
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
        let mut src_handle: Vec<Pt> = Vec::new();
        if let Some(oi) = inside_obstacle(&r, src_anchor) {
            let o = r.obstacles[oi].clone();
            if src_vertical {
                let (dx, dy, pos) = detour(p_src_port, src, dst, &o, true);
                src_anchor = pt(dx, dy);
                let gap_y = if pos {
                    jmin(o.min_y - 2.0, p_src_port.y + ANCHOR_OFFSET)
                } else {
                    jmax(o.max_y + 2.0, p_src_port.y - ANCHOR_OFFSET)
                };
                src_handle = vec![pt(p_src_port.x, gap_y), pt(dx, gap_y), pt(dx, dy)];
            } else {
                let (dx, dy, pos) = detour(p_src_port, src, dst, &o, false);
                let gap_x = if pos {
                    jmin(o.min_x - 2.0, p_src_port.x + ANCHOR_OFFSET)
                } else {
                    jmax(o.max_x + 2.0, p_src_port.x - ANCHOR_OFFSET)
                };
                src_anchor = pt(dx, dy);
                src_handle = vec![pt(gap_x, p_src_port.y), pt(gap_x, dy), pt(dx, dy)];
            }
        }
        let mut dst_handle: Vec<Pt> = Vec::new();
        if let Some(oi) = inside_obstacle(&r, dst_anchor) {
            let o = r.obstacles[oi].clone();
            if dst_vertical {
                let (dx, dy, _) = detour(p_dst_port, dst, src, &o, true);
                dst_anchor = pt(dx, dy);
                dst_handle = vec![pt(dx, dy), pt(p_dst_port.x, dy)];
            } else {
                let (dx, dy, _) = detour(p_dst_port, dst, src, &o, false);
                dst_anchor = pt(dx, dy);
                dst_handle = vec![pt(dx, dy), pt(dx, p_dst_port.y)];
            }
        }
        if src_handle.is_empty() && dst_handle.is_empty() {
            let same_x = (src_anchor.x - dst_anchor.x).abs() < HORIZONTAL_PIPE_MARGIN;
            let same_y = (src_anchor.y - dst_anchor.y).abs() < HORIZONTAL_PIPE_MARGIN;
            let has_offset =
                port_offsets.contains_key(&(i, true)) || port_offsets.contains_key(&(i, false));
            let src_face = group_len(&start, src_side, true) + group_len(&start, src_side, false);
            let dst_face = group_len(&end, dst_side, true) + group_len(&end, dst_side, false);
            let contested = src_face > 1 || dst_face > 1;
            let src_incident = incident.get(&start).copied().unwrap_or(0);
            let dst_incident = incident.get(&end).copied().unwrap_or(0);
            let label_on_face = (src_face > 1 && face_has_label(&r, &start, src_side))
                || (dst_face > 1 && face_has_label(&r, &end, dst_side));
            let keep_straight = contested
                && !label_on_face
                && (src_face <= 1 || src_incident <= 2)
                && (dst_face <= 1 || dst_incident <= 2);
            if (same_x || same_y)
                && !has_offset
                && (!contested || keep_straight)
                && !r.segment_blocked(p_src_port, p_dst_port, &start, &end)
            {
                r.edges[i].points = Some(vec![p_src_port, src_anchor, dst_anchor, p_dst_port]);
                straight.insert(i);
                let orient = if same_y { Orient::H } else { Orient::V };
                let coord = if same_y { p_src_port.y } else { p_src_port.x };
                let (from, to) = if same_y {
                    (
                        jmin(p_src_port.x, p_dst_port.x),
                        jmax(p_src_port.x, p_dst_port.x),
                    )
                } else {
                    (
                        jmin(p_src_port.y, p_dst_port.y),
                        jmax(p_src_port.y, p_dst_port.y),
                    )
                };
                let pipe = r.pipes.arena.len();
                r.pipes.arena.push(Pipe {
                    orient,
                    coord,
                    span_min: from,
                    span_max: to,
                    tracks: Vec::new(),
                });
                routed_index.add(orient == Orient::V, coord, i, from, to);
                r.segs.push(Seg {
                    edge: i,
                    seg: 0,
                    orient,
                    pipe,
                    track: 0,
                    from,
                    to,
                });
                continue;
            }
        }
        let sp = r
            .pipes
            .get_or_add(Orient::V, src_anchor.x, src_anchor.y, src_anchor.y);
        src_anchor.x = r.pipes.arena[sp].coord;
        let dp = r
            .pipes
            .get_or_add(Orient::V, dst_anchor.x, dst_anchor.y, dst_anchor.y);
        dst_anchor.x = r.pipes.arena[dp].coord;
        let mut bb_min_x = jmin(src_anchor.x, dst_anchor.x) - 50.0;
        let mut bb_max_x = jmax(src_anchor.x, dst_anchor.x) + 50.0;
        let mut bb_min_y = jmin(src_anchor.y, dst_anchor.y) - 50.0;
        let mut bb_max_y = jmax(src_anchor.y, dst_anchor.y) + 50.0;
        let path_min_x = jmin(src_anchor.x, dst_anchor.x);
        let path_max_x = jmax(src_anchor.x, dst_anchor.x);
        let path_min_y = jmin(src_anchor.y, dst_anchor.y);
        let path_max_y = jmax(src_anchor.y, dst_anchor.y);
        for o in &r.obstacles {
            if o.min_x < path_max_x
                && o.max_x > path_min_x
                && o.min_y < path_max_y
                && o.max_y > path_min_y
            {
                bb_min_x = jmin(bb_min_x, o.min_x - ROUTING_MARGIN);
                bb_max_x = jmax(bb_max_x, o.max_x + ROUTING_MARGIN);
                bb_min_y = jmin(bb_min_y, o.min_y - ROUTING_MARGIN);
                bb_max_y = jmax(bb_max_y, o.max_y + ROUTING_MARGIN);
            }
        }
        for oi in 0..r.obstacles.len() {
            let o = &r.obstacles[oi];
            if o.max_x < bb_min_x || o.min_x > bb_max_x || o.max_y < bb_min_y || o.min_y > bb_max_y
            {
                continue;
            }
            let (min_x, max_x, min_y, max_y) = (o.min_x, o.max_x, o.min_y, o.max_y);
            r.pipes.get_or_add(
                Orient::H,
                min_y - HORIZONTAL_PIPE_MARGIN,
                bb_min_x,
                bb_max_x,
            );
            r.pipes.get_or_add(
                Orient::H,
                max_y + HORIZONTAL_PIPE_MARGIN,
                bb_min_x,
                bb_max_x,
            );
            r.pipes
                .get_or_add(Orient::V, min_x - VERTICAL_PIPE_MARGIN, bb_min_y, bb_max_y);
            r.pipes
                .get_or_add(Orient::V, max_x + VERTICAL_PIPE_MARGIN, bb_min_y, bb_max_y);
        }
        r.pipes
            .get_or_add(Orient::H, src_anchor.y, bb_min_x, bb_max_x);
        r.pipes
            .get_or_add(Orient::H, dst_anchor.y, bb_min_x, bb_max_x);
        let h_pipes = r.pipes.within(Orient::H, bb_min_y, bb_max_y);
        let v_pipes = r.pipes.within(Orient::V, bb_min_x, bb_max_x);
        let blocked = |r: &Router, a: Pt, b: Pt| r.segment_blocked(a, b, &start, &end);
        let mut found: Vec<Pt> = Vec::new();
        let corner_hv = pt(dst_anchor.x, src_anchor.y);
        let corner_vh = pt(src_anchor.x, dst_anchor.y);
        let hv_blocked = blocked(&r, src_anchor, corner_hv) || blocked(&r, corner_hv, dst_anchor);
        let vh_blocked = blocked(&r, src_anchor, corner_vh) || blocked(&r, corner_vh, dst_anchor);
        if !hv_blocked {
            if (src_anchor.y - dst_anchor.y).abs() < EPS
                || (src_anchor.x - dst_anchor.x).abs() < EPS
            {
                found = vec![src_anchor, dst_anchor];
            } else {
                found = vec![src_anchor, corner_hv, dst_anchor];
            }
        } else if !vh_blocked {
            if (src_anchor.x - dst_anchor.x).abs() < EPS {
                found = vec![src_anchor, dst_anchor];
            } else {
                found = vec![src_anchor, corner_vh, dst_anchor];
            }
        }
        if found.is_empty() {
            found = a_star(
                &r,
                &mut lines,
                &mut grid_keys,
                &routed_index,
                i,
                src_anchor,
                dst_anchor,
                &v_pipes,
                &h_pipes,
                &start,
                &end,
            );
        }
        if found.is_empty() {
            found = vec![src_anchor, pt(src_anchor.x, dst_anchor.y), dst_anchor];
        }
        if found.len() > 4 {
            let s0 = found[0];
            let s1 = found[found.len() - 1];
            let mut min_x = jmin(s0.x, s1.x);
            let mut max_x = jmax(s0.x, s1.x);
            for p in &found {
                min_x = jmin(min_x, p.x);
                max_x = jmax(max_x, p.x);
            }
            let went_right = max_x > jmax(s0.x, s1.x);
            let went_left = min_x < jmin(s0.x, s1.x);
            let best_return_y = |r: &Router| -> f64 {
                let going_down = s1.y > s0.y;
                let relevant: Vec<&Obstacle> = r
                    .obstacles
                    .iter()
                    .filter(|o| {
                        jmin(s0.x, s1.x) < o.max_x
                            && jmax(s0.x, s1.x) > o.min_x
                            && jmin(s0.y, s1.y) < o.max_y
                            && jmax(s0.y, s1.y) > o.min_y
                    })
                    .collect();
                if relevant.is_empty() {
                    return s1.y;
                }
                if going_down {
                    let best = relevant
                        .iter()
                        .fold(f64::NEG_INFINITY, |m, o| jmax(m, o.max_y))
                        + HORIZONTAL_PIPE_MARGIN;
                    if best < s1.y - EPS {
                        return best;
                    }
                } else {
                    let best = relevant.iter().fold(f64::INFINITY, |m, o| jmin(m, o.min_y))
                        - HORIZONTAL_PIPE_MARGIN;
                    if best > s1.y + EPS {
                        return best;
                    }
                }
                s1.y
            };
            let try_detour = |r: &Router, detour_x: f64| -> Option<Vec<Pt>> {
                let best_y = best_return_y(r);
                let c1 = pt(detour_x, s0.y);
                let c2 = pt(detour_x, best_y);
                let c3 = pt(s1.x, best_y);
                let b4 = best_y != s1.y && blocked(r, c3, s1);
                if !blocked(r, s0, c1) && !blocked(r, c1, c2) && !blocked(r, c2, c3) && !b4 {
                    if (best_y - s1.y).abs() < EPS {
                        return Some(vec![s0, c1, c2, s1]);
                    }
                    return Some(vec![s0, c1, c2, c3, s1]);
                }
                None
            };
            let simplified = if went_right && !went_left {
                try_detour(&r, max_x)
            } else if went_left && !went_right {
                try_detour(&r, min_x)
            } else {
                None
            };
            if let Some(s) = simplified {
                found = s;
            }
        }
        let mut full: Vec<Pt> = Vec::with_capacity(found.len() + 6);
        full.push(p_src_port);
        full.extend_from_slice(&src_handle);
        full.extend_from_slice(&found);
        full.extend(dst_handle.iter().rev().copied());
        full.push(p_dst_port);
        if full.len() >= 3 {
            let n = full.len();
            let (a, b, c) = (full[n - 3], full[n - 2], full[n - 1]);
            let horiz = (a.y - b.y).abs() < EPS && (b.y - c.y).abs() < EPS;
            let vert = (a.x - b.x).abs() < EPS && (b.x - c.x).abs() < EPS;
            if horiz {
                let (ab, ac) = (sign(b.x - a.x), sign(c.x - a.x));
                if ab != 0.0 && ab == ac && (b.x - a.x).abs() > (c.x - a.x).abs() {
                    full.remove(n - 2);
                }
            } else if vert {
                let (ab, ac) = (sign(b.y - a.y), sign(c.y - a.y));
                if ab != 0.0 && ab == ac && (b.y - a.y).abs() > (c.y - a.y).abs() {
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
            let prev = simplified[simplified.len() - 1];
            let (curr, next) = (full[k], full[k + 1]);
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
        simplified.push(full[full.len() - 1]);
        for k in 0..simplified.len() - 1 {
            let (p1, p2) = (simplified[k], simplified[k + 1]);
            let orient = if (p1.x - p2.x).abs() < EPS {
                Orient::V
            } else {
                Orient::H
            };
            let (coord, from, to) = match orient {
                Orient::V => (p1.x, jmin(p1.y, p2.y), jmax(p1.y, p2.y)),
                Orient::H => (p1.y, jmin(p1.x, p2.x), jmax(p1.x, p2.x)),
            };
            let pipe = r.pipes.get_or_add(orient, coord, from, to);
            let pc = r.pipes.arena[pipe].coord;
            routed_index.add(orient == Orient::V, pc, i, from, to);
            r.segs.push(Seg {
                edge: i,
                seg: k,
                orient,
                pipe,
                track: 0,
                from,
                to,
            });
            r.edge_segs[i].push(r.segs.len() - 1);
            let tracks = &mut r.pipes.arena[pipe].tracks;
            if tracks.is_empty() {
                tracks.push(None);
            }
            tracks[0]
                .get_or_insert_with(|| Track {
                    index: 0,
                    segments: Vec::new(),
                })
                .segments
                .push(TrackRef {
                    edge: i,
                    seg: k,
                    from,
                    to,
                });
        }
    }

    // Track assignment.
    for _ in 0..10 {
        let mut changed = r.fix_source_handles();
        changed += r.fix_target_handles();
        changed += r.fix_pipes();
        if changed == 0 {
            break;
        }
    }
    let mut seg_coords: HashMap<(usize, usize), f64> = HashMap::default();
    for pi in 0..r.pipes.list.len() {
        let pipe = r.pipes.list[pi];
        let pipe_coord = r.pipes.arena[pipe].coord;
        let vertical = r.pipes.arena[pipe].orient == Orient::V;
        let mut segments: Vec<(usize, usize, usize, f64, f64)> = Vec::new();
        for t in r.pipes.arena[pipe].tracks.iter().flatten() {
            for s in &t.segments {
                segments.push((s.edge, s.seg, t.index, s.from, s.to));
            }
        }
        js_sort(&mut segments, |a, b| ord(a.3 - b.3));
        let mut clusters: Vec<Vec<(usize, usize, usize, f64, f64)>> = Vec::new();
        if !segments.is_empty() {
            let mut current = vec![segments[0]];
            let mut cluster_end = segments[0].4;
            for &s in &segments[1..] {
                if s.3 < cluster_end {
                    current.push(s);
                    cluster_end = jmax(cluster_end, s.4);
                } else {
                    clusters.push(std::mem::take(&mut current));
                    current.push(s);
                    cluster_end = s.4;
                }
            }
            clusters.push(current);
        }
        let clear_track_coord =
            |r: &Router, s: &(usize, usize, usize, f64, f64), coord: f64| -> f64 {
                let edge = &r.edges[s.0];
                let inside = |a: Pt, b: Pt| {
                    r.obstacles.iter().any(|o| {
                        (*o.node_id == *edge.start || *o.node_id == *edge.end)
                            && jmax(a.x, b.x) > o.min_x + NODE_PADDING + 1.0
                            && jmin(a.x, b.x) < o.max_x - NODE_PADDING - 1.0
                            && jmax(a.y, b.y) > o.min_y + NODE_PADDING + 1.0
                            && jmin(a.y, b.y) < o.max_y - NODE_PADDING - 1.0
                    })
                };
                let is_blocked = |c: f64| {
                    let (a, b) = if vertical {
                        (pt(c, s.3), pt(c, s.4))
                    } else {
                        (pt(s.3, c), pt(s.4, c))
                    };
                    r.segment_blocked(a, b, &edge.start, &edge.end) || inside(a, b)
                };
                if !is_blocked(coord) {
                    return coord;
                }
                let mirrored = 2.0 * pipe_coord - coord;
                if is_blocked(mirrored) {
                    pipe_coord
                } else {
                    mirrored
                }
            };
        for cluster in &clusters {
            let mut used: Vec<usize> = Vec::new();
            for s in cluster {
                if !used.contains(&s.2) {
                    used.push(s.2);
                }
            }
            let mut scores: HashMap<usize, f64> = HashMap::default();
            for s in cluster {
                let d = r.dest_info(s.0).delta;
                *scores.entry(s.2).or_insert(0.0) += d;
            }
            let score = |t: &usize| scores.get(t).copied().unwrap_or(0.0);
            let mut left: Vec<usize> = used.iter().copied().filter(|t| score(t) < -1.0).collect();
            let mut right: Vec<usize> = used.iter().copied().filter(|t| score(t) > 1.0).collect();
            let mut neutral: Vec<usize> = used
                .iter()
                .copied()
                .filter(|t| score(t).abs() <= 1.0)
                .collect();
            js_sort(&mut left, |a, b| ord(score(b) - score(a)));
            js_sort(&mut right, |a, b| ord(score(a) - score(b)));
            let mut assign = |r: &Router, track: usize, coord: f64| {
                for s in cluster.iter().filter(|s| s.2 == track) {
                    let c = if straight.contains(&s.0) {
                        pipe_coord
                    } else {
                        clear_track_coord(r, s, coord)
                    };
                    seg_coords.insert((s.0, s.1), c);
                }
            };
            let mut left_count = 0.0;
            for &t in &left {
                left_count += 1.0;
                assign(&r, t, pipe_coord - left_count * TRACK_SPACING);
            }
            if neutral.is_empty() && !used.is_empty() {
                let mut by_abs = used.clone();
                js_sort(&mut by_abs, |a, b| ord(score(a).abs() - score(b).abs()));
                let best = by_abs[0];
                if let Some(k) = left.iter().position(|&t| t == best) {
                    left.remove(k);
                }
                if let Some(k) = right.iter().position(|&t| t == best) {
                    right.remove(k);
                }
                neutral.push(best);
            }
            for (n, &t) in neutral.iter().enumerate() {
                if n == 0 {
                    assign(&r, t, pipe_coord);
                } else {
                    let dir = if n % 2 == 1 { 1.0 } else { -1.0 };
                    let magnitude = (n as f64 / 2.0).ceil();
                    assign(&r, t, pipe_coord + dir * magnitude * TRACK_SPACING * 0.5);
                }
            }
            let mut right_count = 0.0;
            for &t in &right {
                right_count += 1.0;
                assign(&r, t, pipe_coord + right_count * TRACK_SPACING);
            }
        }
    }

    // Points from the tracks.
    for i in 0..edge_count {
        if r.edge_segs[i].is_empty() {
            continue;
        }
        let (Some(&si), Some(&di)) = (
            r.node_by_id.get(&*r.edges[i].start),
            r.node_by_id.get(&*r.edges[i].end),
        ) else {
            continue;
        };
        let (p_src_port, p_dst_port, _, _) = ports_for_edge(i, &nodes[si], &nodes[di]);
        struct Line {
            vertical: bool,
            coord: f64,
            from: f64,
            to: f64,
        }
        let lines_: Vec<Line> = r.edge_segs[i]
            .iter()
            .map(|&idx| {
                let s = r.segs[idx];
                Line {
                    vertical: s.orient == Orient::V,
                    coord: seg_coords
                        .get(&(s.edge, s.seg))
                        .copied()
                        .unwrap_or(r.pipes.arena[s.pipe].coord),
                    from: s.from,
                    to: s.to,
                }
            })
            .collect();
        let on = |l: &Line, along: f64| {
            if l.vertical {
                pt(l.coord, along)
            } else {
                pt(along, l.coord)
            }
        };
        let shared = |l: &Line, n: &Line| {
            if (l.to - n.from).abs() < EPS || (l.to - n.to).abs() < EPS {
                l.to
            } else {
                l.from
            }
        };
        let mut np: Vec<Pt> = vec![p_src_port];
        for k in 0..lines_.len() {
            let line = &lines_[k];
            let prev = np[np.len() - 1];
            let prev_along = if line.vertical { prev.y } else { prev.x };
            let prev_track = if line.vertical { prev.x } else { prev.y };
            if (prev_track - line.coord).abs() > EPS {
                np.push(on(line, prev_along));
            }
            if k + 1 < lines_.len() {
                let next = &lines_[k + 1];
                if next.vertical == line.vertical {
                    if (line.coord - next.coord).abs() > EPS {
                        let junction = if line.vertical {
                            (prev_along + next.from) / 2.0
                        } else {
                            shared(line, next)
                        };
                        np.push(on(line, junction));
                        np.push(on(next, junction));
                    } else if k == 0 || k == lines_.len() - 2 {
                        np.push(on(line, shared(line, next)));
                    }
                } else {
                    np.push(on(line, next.coord));
                }
            } else {
                let end_along = if (line.from - prev_along).abs() < (line.to - prev_along).abs() {
                    line.to
                } else {
                    line.from
                };
                np.push(on(line, end_along));
            }
        }
        let last = np[np.len() - 1];
        if (last.x - p_dst_port.x).abs() > EPS || (last.y - p_dst_port.y).abs() > EPS {
            np.push(p_dst_port);
        }
        let first = np[0];
        if (first.x - p_src_port.x).abs() > EPS || (first.y - p_src_port.y).abs() > EPS {
            np.insert(0, p_src_port);
        }
        let mut filtered: Vec<Pt> = vec![np[0]];
        for &p in &np[1..] {
            let prev = filtered[filtered.len() - 1];
            if (p.x - prev.x).abs() > EPS || (p.y - prev.y).abs() > EPS {
                filtered.push(p);
            }
        }
        r.edges[i].points = Some(filtered);
    }
    let results: Vec<(usize, Option<Vec<Pt>>)> =
        r.edges.into_iter().map(|e| (e.orig, e.points)).collect();
    for (orig, points) in results {
        if points.is_some() {
            data.edges[orig].points = points;
        }
    }
    data.edges.retain(|e| !e.is_layout_only);
    // nodeBoundaryClamp
    let mut by_id: HashMap<&str, usize> = HashMap::default();
    for (i, n) in data.nodes.iter().enumerate() {
        by_id.insert(n.id.as_str(), i);
    }
    let clamp = |p: Pt, node: &Node| -> Pt {
        let (cx, cy) = (node.x.unwrap_or(0.0), node.y.unwrap_or(0.0));
        let (w, h) = drawn_size(node, 0.0);
        if w <= 0.0 || h <= 0.0 || w.is_nan() || h.is_nan() {
            return p;
        }
        let (left, right, top, bottom) = (cx - w / 2.0, cx + w / 2.0, cy - h / 2.0, cy + h / 2.0);
        if p.x < left || p.x > right || p.y < top || p.y > bottom {
            return p;
        }
        let (dl, dr, dt, db) = (p.x - left, right - p.x, p.y - top, bottom - p.y);
        let m = jmin(jmin(dl, dr), jmin(dt, db));
        if m == dl {
            pt(left, p.y)
        } else if m == dr {
            pt(right, p.y)
        } else if m == dt {
            pt(p.x, top)
        } else {
            pt(p.x, bottom)
        }
    };
    let nodes = &data.nodes;
    for edge in data.edges.iter_mut() {
        let Some(pts) = edge.points.as_mut() else {
            continue;
        };
        if pts.len() < 2 {
            continue;
        }
        if let Some(&s) = by_id
            .get(edge.start.as_str())
            .filter(|_| !edge.start.is_empty())
        {
            pts[0] = clamp(pts[0], &nodes[s]);
        }
        if let Some(&d) = by_id
            .get(edge.end.as_str())
            .filter(|_| !edge.end.is_empty())
        {
            let n = pts.len();
            pts[n - 1] = clamp(pts[n - 1], &nodes[d]);
        }
    }
}

impl Router<'_> {
    fn edge_key_start(&self, i: usize) -> usize {
        // Source-side groups key on the source id; edges are grouped by the node index.
        self.node_by_id[&*self.edges[i].start]
    }
}

/// The A* search over the pipe grid (the loop of `routeEdgesOrthogonal`).
fn a_star(
    r: &Router,
    lines: &mut ObstacleLines,
    keys: &mut PointKeys,
    routed: &RoutedSegmentIndex,
    edge: usize,
    src: Pt,
    dst: Pt,
    v_pipes: &[f64],
    h_pipes: &[f64],
    start: &str,
    end: &str,
) -> Vec<Pt> {
    let start_key = keys.key(src.x, src.y);
    let end_key = keys.key(dst.x, dst.y);
    let mut g_score: HashMap<Rc<str>, f64> = HashMap::default();
    let mut came_from: HashMap<Rc<str>, Pt> = HashMap::default();
    let mut arrival: HashMap<Rc<str>, u8> = HashMap::default();
    let mut open_set: HashSet<Rc<str>> = HashSet::default();
    let mut open = OpenList::new();
    g_score.insert(start_key.clone(), 0.0);
    arrival.insert(start_key.clone(), b'n');
    open.push(OpenEntry {
        key: start_key.clone(),
        f: hypot(dst.x - src.x, dst.y - src.y),
        pt: src,
    });
    open_set.insert(start_key);
    let crossing_penalty = |from: Pt, to: Pt| -> f64 {
        let horizontal = (from.y - to.y).abs() < EPS;
        let vertical = (from.x - to.x).abs() < EPS;
        if !horizontal && !vertical {
            return 0.0;
        }
        let (low, high, through) = if horizontal {
            (jmin(from.x, to.x) - EPS, jmax(from.x, to.x) + EPS, from.y)
        } else {
            (jmin(from.y, to.y) - EPS, jmax(from.y, to.y) + EPS, from.x)
        };
        if high <= low {
            return 0.0;
        }
        CROSSING_PENALTY * routed.count_across(horizontal, edge, low, high, through, EPS) as f64
    };
    let any_routed = !r.segs.is_empty();
    while open.len() > 0 {
        let Some(current) = open.shift() else { break };
        open_set.remove(&current.key);
        if current.key == end_key {
            let mut path = vec![dst];
            let mut key = end_key.clone();
            let mut guard = 0usize;
            while let Some(&prev) = came_from.get(&key) {
                path.push(prev);
                key = keys.key(prev.x, prev.y);
                guard += 1;
                if guard > came_from.len() + 1 {
                    break;
                }
            }
            path.reverse();
            return path;
        }
        let (cx, cy) = (current.pt.x, current.pt.y);
        let v_idx = first_pipe_near(v_pipes, cx);
        let h_idx = first_pipe_near(h_pipes, cy);
        let mut neighbors: Vec<Pt> = Vec::with_capacity(4);
        if v_idx > 0 {
            neighbors.push(pt(v_pipes[v_idx as usize - 1], cy));
        }
        if v_idx >= 0 && (v_idx as usize) + 1 < v_pipes.len() {
            neighbors.push(pt(v_pipes[v_idx as usize + 1], cy));
        }
        if h_idx > 0 {
            neighbors.push(pt(cx, h_pipes[h_idx as usize - 1]));
        }
        if h_idx >= 0 && (h_idx as usize) + 1 < h_pipes.len() {
            neighbors.push(pt(cx, h_pipes[h_idx as usize + 1]));
        }
        let current_g = g_score.get(&current.key).copied().unwrap_or(f64::INFINITY);
        let current_dir = arrival.get(&current.key).copied().unwrap_or(b'n');
        for n in neighbors {
            let span = [jmin(cx, n.x), jmax(cx, n.x), jmin(cy, n.y), jmax(cy, n.y)];
            if lines.blocks_step(&r.obstacles, cx, cy, span, start, end) {
                continue;
            }
            let n_key = keys.key(n.x, n.y);
            let dist = (n.x - cx).abs() + (n.y - cy).abs();
            let penalty = if any_routed {
                crossing_penalty(current.pt, n)
            } else {
                0.0
            };
            let (dest_dx, dest_dy) = (dst.x - src.x, dst.y - src.y);
            let (move_dx, move_dy) = (n.x - cx, n.y - cy);
            let mut dir_penalty = 0.0;
            if (dest_dy > 10.0 && move_dy < -5.0) || (dest_dy < -10.0 && move_dy > 5.0) {
                dir_penalty = move_dy.abs() * 100.0;
            }
            if (dest_dx > 10.0 && move_dx < -5.0) || (dest_dx < -10.0 && move_dx > 5.0) {
                dir_penalty += move_dx.abs() * 50.0;
            }
            let move_dir = if move_dx.abs() > EPS { b'h' } else { b'v' };
            let bend = if current_dir != b'n' && current_dir != move_dir {
                50.0
            } else {
                0.0
            };
            let tentative = current_g + (dist + penalty + dir_penalty + bend);
            let h = (dst.x - n.x).abs() + (dst.y - n.y).abs();
            if tentative < g_score.get(&n_key).copied().unwrap_or(f64::INFINITY) {
                came_from.insert(n_key.clone(), current.pt);
                g_score.insert(n_key.clone(), tentative);
                arrival.insert(n_key.clone(), move_dir);
                if !open_set.contains(&n_key) {
                    open.push(OpenEntry {
                        key: n_key.clone(),
                        f: tentative + h,
                        pt: n,
                    });
                    open_set.insert(n_key);
                } else {
                    open.set_f(&n_key, tentative + h);
                }
            }
        }
    }
    Vec::new()
}
