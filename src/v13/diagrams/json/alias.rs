//! The routes of a YAML diagram's alias edges: `packages/diagram-json/src/layout/`
//! (`alias-ports.ts`, `alias-route.ts`). An edge the engine routed well is kept; a loop, an
//! edge back or one that meets a box or a solid edge is routed again around the boxes, over a
//! grid of lanes, with Dijkstra's algorithm.
//!
//! The TypeScript checks each step of the search against every box and every wall. Here the
//! grid's steps are marked first, box by box and wall by wall, so a step reads its cost: the
//! same routes for much less work. Past [`MAX_WORK`] the remaining edges are drawn as Mermaid
//! draws one it finds no way for.

use std::collections::{HashMap, HashSet};

use crate::v13::core::layout::types::{
    Dir, LayoutModel, LayoutModelEdge, LayoutModelNode, Point, RoutePoint, Side,
};

const EPS: f64 = 1e-4;
const LANE_CLEAR: f64 = 4.0;
const PORT_GAP: f64 = 8.0;
const PORT_MARGIN: f64 = 8.0;
const DEFAULT_STUB: f64 = 16.0;
const LANE_STEP: f64 = 8.0;
const TURN_COST: f64 = 25.0;
const OVERLAP_COST: f64 = 400.0;
const SOLID_OVERLAP_COST: f64 = 10000.0;
const CROSS_COST: f64 = 60.0;

/// The most points all the searches of a diagram may leave, about; reading a grid counts for
/// a few.
const MAX_WORK: usize = 10_000_000;
/// The largest grid a search takes: its costs are kept in memory.
const MAX_GRID: usize = 3_000_000;

/// `AliasEdgeSpec`.
pub(super) struct AliasEdge<'a> {
    pub id: String,
    pub source: &'a str,
    pub target: &'a str,
    pub source_offset: f64,
    pub target_side: Side,
    pub target_offset: f64,
    /// The boxes the row's edges lead to.
    pub row_targets: &'a [&'a str],
    /// Every edge of the source box leads to one box.
    pub single_target: bool,
}

/// `WallSeg`: a horizontal (`flat`) or vertical stretch of an edge, at `a` from `b0` to `b1`.
#[derive(Clone, Copy)]
struct Seg {
    flat: bool,
    a: f64,
    b0: f64,
    b1: f64,
}

/// `WallSet`.
#[derive(Default)]
struct Walls {
    solid: Vec<Seg>,
    alias: Vec<Seg>,
}

fn is_horizontal(side: Side) -> bool {
    matches!(side, Side::Left | Side::Right)
}

/// `OUTWARD`.
fn outward(side: Side) -> (f64, f64) {
    match side {
        Side::Left => (-1.0, 0.0),
        Side::Right => (1.0, 0.0),
        Side::Top => (0.0, -1.0),
        Side::Bottom => (0.0, 1.0),
    }
}

/// `segmentSpan`.
fn span(u: Point, v: Point) -> Seg {
    if (u.y - v.y).abs() < EPS {
        Seg {
            flat: true,
            a: u.y,
            b0: u.x.min(v.x),
            b1: u.x.max(v.x),
        }
    } else {
        Seg {
            flat: false,
            a: u.x,
            b0: u.y.min(v.y),
            b1: u.y.max(v.y),
        }
    }
}

fn pt(p: &RoutePoint) -> Point {
    Point { x: p.x, y: p.y }
}

/// `addWalls`.
fn add_walls(points: &[RoutePoint], walls: &mut Vec<Seg>) {
    for w in points.windows(2) {
        let (u, v) = (pt(&w[0]), pt(&w[1]));
        if (u.y - v.y).abs() < EPS || (u.x - v.x).abs() < EPS {
            walls.push(span(u, v));
        }
    }
}

/// `wallOverlaps`.
fn overlaps(seg: &Seg, w: &Seg) -> bool {
    w.flat == seg.flat
        && (seg.a - w.a).abs() < LANE_CLEAR
        && seg.b1.min(w.b1) - seg.b0.max(w.b0) > EPS
}

/// `hasWallOverlap`.
fn has_wall_overlap(points: &[RoutePoint], walls: &[Seg]) -> bool {
    points.windows(2).any(|p| {
        let seg = span(pt(&p[0]), pt(&p[1]));
        seg.b1 - seg.b0 >= EPS && walls.iter().any(|w| overlaps(&seg, w))
    })
}

// ---- alias-ports.ts ----------------------------------------------------------------------

/// `SolidPort`.
struct SolidPort {
    offset: f64,
    approach: f64,
}

/// `solidPortOffset`: where on the side `side` of `n` an edge ends, if it ends there.
fn solid_port_offset(n: &LayoutModelNode, side: Side, end: Point) -> Option<f64> {
    let (l, t) = (n.x - n.width / 2.0, n.y - n.height / 2.0);
    let (border, along, perp, start, len) = match side {
        Side::Top => (t, end.x, end.y, l, n.width),
        Side::Bottom => (n.y + n.height / 2.0, end.x, end.y, l, n.width),
        Side::Left => (l, end.y, end.x, t, n.height),
        Side::Right => (n.x + n.width / 2.0, end.y, end.x, t, n.height),
    };
    let on_side =
        (perp - border).abs() <= 0.5 && along >= start - 0.5 && along <= start + len + 0.5;
    on_side.then_some(along - start)
}

/// `collectSolidTargetPorts`.
fn solid_target_ports<'m>(
    model: &'m LayoutModel,
    alias_ids: &HashSet<&str>,
) -> HashMap<(&'m str, Side), Vec<SolidPort>> {
    let mut ports: HashMap<(&str, Side), Vec<SolidPort>> = HashMap::new();
    for (id, e) in model.edges.iter() {
        if alias_ids.contains(id) || e.points.len() < 2 {
            continue;
        }
        let (first, end) = (&e.points[0], pt(&e.points[e.points.len() - 1]));
        let side = e.ports.1;
        let hit = model
            .nodes
            .iter()
            .find_map(|(id, n)| solid_port_offset(n, side, end).map(|o| (id, o)));
        if let Some((node, offset)) = hit {
            let approach = if is_horizontal(side) {
                first.y
            } else {
                first.x
            };
            ports
                .entry((node, side))
                .or_default()
                .push(SolidPort { offset, approach });
        }
    }
    ports
}

/// `PreparedSpec`.
struct Prepared<'e, 'a> {
    spec: &'e AliasEdge<'a>,
    node: LayoutModelNode,
    side: Side,
    from: Point,
    cross: f64,
}

/// `SlotParams`.
struct Slots {
    base: f64,
    margin: f64,
    max: f64,
    step: f64,
    min_gap: f64,
}

/// `largestGapMidpoint`.
fn largest_gap_midpoint(taken: &[f64], margin: f64, max: f64) -> f64 {
    let mut stops = vec![margin];
    stops.extend_from_slice(taken);
    stops[1..].sort_by(f64::total_cmp);
    stops.push(max);
    let mut best = (margin + max) / 2.0;
    let mut best_gap = -1.0;
    for w in stops.windows(2) {
        let gap = w[1] - w[0];
        if gap > best_gap {
            best_gap = gap;
            best = (w[0] + w[1]) / 2.0;
        }
    }
    best
}

/// `pickFreeOffset`.
fn pick_free_offset(taken: &[f64], p: &Slots, prefer: f64) -> f64 {
    for sign in [prefer, -prefer] {
        let mut k = 1.0;
        loop {
            let c = p.base + sign * k * p.step;
            // A NaN offset ends the search too.
            if !(c >= p.margin - EPS && c <= p.max + EPS) {
                break;
            }
            if taken.iter().all(|t| (t - c).abs() >= p.min_gap) {
                return c;
            }
            k += 1.0;
        }
    }
    largest_gap_midpoint(taken, p.margin, p.max)
}

/// The order of JavaScript's `<` on strings: by UTF-16 unit.
fn by_code_unit(a: &str, b: &str) -> std::cmp::Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

/// `assignGroupTargetOffsets`: where each edge of `group`, all to one side of one box, enters.
fn group_target_offsets<'e>(
    group: &[&Prepared<'e, '_>],
    solid: &[SolidPort],
    out: &mut HashMap<&'e str, f64>,
) {
    let first = group[0];
    if solid.is_empty() && group.len() == 1 {
        out.insert(&first.spec.id, first.spec.target_offset);
        return;
    }
    let len = if is_horizontal(first.spec.target_side) {
        first.node.height
    } else {
        first.node.width
    };
    let total = (solid.len() + group.len()) as f64;
    let margin = PORT_MARGIN.min((len / (2.0 * total + 2.0)).max(2.0));
    let avail = (len - 2.0 * margin).max(1.0);
    let step = PORT_GAP.min(avail / (total - 1.0).max(1.0));
    let up = |a: &&Prepared<'_, '_>, b: &&Prepared<'_, '_>| {
        a.cross
            .total_cmp(&b.cross)
            .then_with(|| by_code_unit(&a.spec.id, &b.spec.id))
    };
    if solid.is_empty() {
        let mut sorted = group.to_vec();
        sorted.sort_by(up);
        let span = (sorted.len() - 1) as f64 * step;
        let start = margin.max((len - margin - span).min(first.spec.target_offset - span / 2.0));
        for (i, p) in sorted.iter().enumerate() {
            out.insert(&p.spec.id, start + i as f64 * step);
        }
        return;
    }
    let mut taken: Vec<f64> = solid.iter().map(|s| s.offset).collect();
    let slots = Slots {
        base: solid[0].offset,
        margin,
        max: len - margin,
        step,
        min_gap: (step * 0.85).max(3.05),
    };
    let pivot = solid[0].approach;
    let (mut minus, mut plus): (Vec<_>, Vec<_>) =
        group.iter().copied().partition(|p| p.cross < pivot);
    minus.sort_by(|a, b| {
        b.cross
            .total_cmp(&a.cross)
            .then_with(|| by_code_unit(&a.spec.id, &b.spec.id))
    });
    plus.sort_by(up);
    for (list, prefer) in [(minus, -1.0), (plus, 1.0)] {
        for p in list {
            let offset = pick_free_offset(&taken, &slots, prefer);
            taken.push(offset);
            out.insert(&p.spec.id, offset);
        }
    }
}

/// `assignTargetOffsets`.
fn target_offsets<'e>(
    prepared: &[Prepared<'e, '_>],
    model: &LayoutModel,
    alias_ids: &HashSet<&str>,
) -> HashMap<&'e str, f64> {
    let solid = solid_target_ports(model, alias_ids);
    let mut groups: Vec<((&str, Side), Vec<&Prepared<'e, '_>>)> = Vec::new();
    let mut index: HashMap<(&str, Side), usize> = HashMap::new();
    for p in prepared {
        let key = (p.spec.target, p.spec.target_side);
        let i = *index.entry(key).or_insert_with(|| {
            groups.push((key, Vec::new()));
            groups.len() - 1
        });
        groups[i].1.push(p);
    }
    let mut out = HashMap::new();
    for (key, group) in &groups {
        let ports = solid.get(key).map_or(&[][..], Vec::as_slice);
        group_target_offsets(group, ports, &mut out);
    }
    out
}

// ---- alias-route.ts ----------------------------------------------------------------------

/// `BoxRect`.
struct Rect<'a> {
    id: &'a str,
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

/// `portPoint`.
fn port_point(b: &LayoutModelNode, side: Side, offset: f64) -> Point {
    let l = b.x - b.width / 2.0;
    let t = b.y - b.height / 2.0;
    let (x, y) = match side {
        Side::Left => (l, t + offset),
        Side::Right => (l + b.width, t + offset),
        Side::Top => (l + offset, t),
        Side::Bottom => (l + offset, t + b.height),
    };
    Point { x, y }
}

/// `facingSide`: the side of its box a row's alias edges leave by.
fn facing_side(spec: &AliasEdge<'_>, model: &LayoutModel, source: &LayoutModelNode) -> Side {
    let (mut sum, mut n) = (0.0, 0.0);
    for id in spec.row_targets {
        if let Some(t) = model.nodes.get(id) {
            sum += t.x;
            n += 1.0;
        }
    }
    let mid = if n > 0.0 { sum / n } else { source.x };
    let right = match model.direction {
        Dir::TB | Dir::BT => spec.single_target || mid >= source.x,
        _ if mid > source.x + EPS => true,
        _ if mid < source.x - EPS => false,
        dir => dir != Dir::RL,
    };
    if right {
        Side::Right
    } else {
        Side::Left
    }
}

/// `segHitsRect`.
fn hits_rect(u: Point, v: Point, r: &Rect<'_>, pad: f64) -> bool {
    u.x.min(v.x) < r.x1 + pad
        && u.x.max(v.x) > r.x0 - pad
        && u.y.min(v.y) < r.y1 + pad
        && u.y.max(v.y) > r.y0 - pad
}

/// `segmentDir`: the signs of the way from `u` to `v`, `None` for one point.
fn direction(u: Point, v: Point) -> Option<(f64, f64)> {
    let sign = |d: f64| if d.abs() < EPS { 0.0 } else { d.signum() };
    let dir = (sign(v.x - u.x), sign(v.y - u.y));
    (dir != (0.0, 0.0)).then_some(dir)
}

/// The ports a route must join.
struct Ports {
    source: Side,
    from: Point,
    target: Side,
    to: Point,
}

/// `endpointsMatch`.
fn endpoints_match(points: &[RoutePoint], ports: &Ports) -> bool {
    let (first, last) = (pt(&points[0]), pt(&points[points.len() - 1]));
    let near = |a: Point, b: Point| (a.x - b.x).hypot(a.y - b.y) <= 0.5;
    if !near(first, ports.from) || !near(last, ports.to) {
        return false;
    }
    let leaves = points[1..].iter().find_map(|p| direction(first, pt(p)));
    let enters = points[..points.len() - 1]
        .iter()
        .rev()
        .find_map(|p| direction(pt(p), last));
    let inward = outward(ports.target);
    leaves == Some(outward(ports.source)) && enters == Some((-inward.0, -inward.1))
}

/// `segmentsClear`.
fn segments_clear(points: &[RoutePoint], spec: &AliasEdge<'_>, rects: &[Rect<'_>]) -> bool {
    let mut prev: Option<(f64, f64)> = None;
    let last = points.len() - 2;
    for (i, w) in points.windows(2).enumerate() {
        let (u, v) = (pt(&w[0]), pt(&w[1]));
        if (u.x - v.x).abs() >= 0.01 && (u.y - v.y).abs() >= 0.01 {
            return false;
        }
        let dir = direction(u, v);
        if let (Some(d), Some(p)) = (dir, prev) {
            if d.0 * p.0 + d.1 * p.1 < 0.0 {
                return false;
            }
        }
        prev = dir.or(prev);
        let hit = rects.iter().any(|r| {
            let own = (i == 0 && r.id == spec.source) || (i == last && r.id == spec.target);
            hits_rect(u, v, r, if own { -0.5 } else { 0.5 })
        });
        if hit {
            return false;
        }
    }
    true
}

/// `isValidExisting`.
fn is_valid(
    route: Option<&LayoutModelEdge>,
    spec: &AliasEdge<'_>,
    ports: &Ports,
    rects: &[Rect<'_>],
    walls: &Walls,
) -> bool {
    route.is_some_and(|route| {
        spec.source != spec.target
            && route.points.len() >= 2
            && route.ports == (ports.source, ports.target)
            && endpoints_match(&route.points, ports)
            && !has_wall_overlap(&route.points, &walls.solid)
            && !has_wall_overlap(&route.points, &walls.alias)
            && segments_clear(&route.points, spec, rects)
    })
}

/// `safeStub`: how far the edge goes straight out of its port at `p`.
fn safe_stub(
    p: Point,
    side: Side,
    own: &str,
    desired: f64,
    rects: &[Rect<'_>],
    solid: &[Seg],
) -> f64 {
    let flat = is_horizontal(side);
    let (dx, dy) = outward(side);
    let sign = dx + dy;
    let (cross, main) = if flat { (p.y, p.x) } else { (p.x, p.y) };
    let mut limit = f64::INFINITY;
    // `clearanceAhead`.
    for r in rects.iter().filter(|r| r.id != own) {
        let (c0, c1, b0, b1) = if flat {
            (r.y0, r.y1, r.x0, r.x1)
        } else {
            (r.x0, r.x1, r.y0, r.y1)
        };
        if cross < c0 - 2.0 || cross > c1 + 2.0 {
            continue;
        }
        let d = if sign > 0.0 { b0 - main } else { main - b1 };
        if d >= 0.0 {
            limit = limit.min(d - 3.0);
        }
    }
    // `parallelWallAhead`.
    for w in solid {
        if w.flat != flat || (cross - w.a).abs() >= LANE_CLEAR {
            continue;
        }
        let d = if sign > 0.0 { w.b0 - main } else { main - w.b1 };
        if d >= 2.0 {
            limit = limit.min(d - 2.0);
        }
    }
    desired.min(limit).max(2.0)
}

fn step_out(p: Point, side: Side, dist: f64) -> Point {
    let (dx, dy) = outward(side);
    Point {
        x: p.x + dx * dist,
        y: p.y + dy * dist,
    }
}

/// `dedupeCoords` with `keepCoord`.
fn dedupe(mut values: Vec<f64>, a: f64, b: f64) -> Vec<f64> {
    values.sort_by(f64::total_cmp);
    let mut out: Vec<f64> = Vec::with_capacity(values.len());
    for v in values {
        let keep = match out.last() {
            None => true,
            Some(prev) => {
                (v - prev).abs() >= EPS
                    && (v - prev >= 0.5 || (v - a).abs() < EPS || (v - b).abs() < EPS)
            }
        };
        if keep {
            out.push(v);
        }
    }
    out
}

/// `buildCoords` for one axis: the lanes of `spans` (each box from its start to its end),
/// `walls` (where the edges across the axis run) and the two stubs' tips.
fn coords(a: f64, b: f64, spans: &[(f64, f64)], walls: &[f64]) -> Vec<f64> {
    let mut out = vec![a, b];
    for d in [LANE_STEP, 12.0] {
        out.extend([a - d, a + d, b - d, b + d]);
    }
    let mut min = a.min(b);
    let mut max = a.max(b);
    for &(s, e) in spans {
        min = min.min(s);
        max = max.max(e);
        out.extend([s - 12.0, e + 12.0, s - 20.0, e + 20.0]);
    }
    for w in walls {
        out.extend([w - LANE_STEP, w + LANE_STEP]);
    }
    out.extend([min - 28.0, max + 28.0]);
    // `addGapMids`.
    let mut starts: Vec<f64> = spans.iter().map(|s| s.0).collect();
    starts.sort_by(f64::total_cmp);
    for &(_, e) in spans {
        let next = starts.partition_point(|&s| s <= e + 4.0);
        if let Some(s) = starts.get(next) {
            out.push((e + s) / 2.0);
        }
    }
    dedupe(out, a, b)
}

/// `StubSeg`: the straight way out of a port, which the rest of the route may not meet but at
/// its tip.
struct Stub {
    flat: bool,
    fixed: f64,
    lo: f64,
    hi: f64,
    tip: f64,
}

impl Stub {
    fn new(port: Point, tip: Point) -> Self {
        let flat = (port.y - tip.y).abs() < EPS;
        let (a, t, fixed) = if flat {
            (port.x, tip.x, tip.y)
        } else {
            (port.y, tip.y, tip.x)
        };
        Stub {
            flat,
            fixed,
            lo: a.min(t),
            hi: a.max(t),
            tip: t,
        }
    }

    /// `stepHitsStub`.
    fn hit(&self, seg: &Seg) -> bool {
        if seg.flat == self.flat {
            return (seg.a - self.fixed).abs() < 0.5
                && seg.b1.min(self.hi) - seg.b0.max(self.lo) > EPS;
        }
        let c = seg.a;
        if c < self.lo - EPS
            || c > self.hi + EPS
            || seg.b0 > self.fixed + EPS
            || seg.b1 < self.fixed - EPS
        {
            return false;
        }
        let through = seg.b0 < self.fixed - EPS && seg.b1 > self.fixed + EPS;
        !((c - self.tip).abs() < EPS && !through)
    }
}

/// The steps along one axis: step `i` of lane `j` goes from `along[i]` to `along[i + 1]` at
/// `lanes[j]`. What it meets is marked by ranges of steps, so each box and wall is read once.
struct Steps<'g> {
    flat: bool,
    along: &'g [f64],
    lanes: &'g [f64],
    /// What each step costs over its length, by lane then step.
    cost: Vec<f32>,
    /// What closes each step: a box ([`BOX`] or [`BOX_NEAR`]), a stub or a solid wall.
    closed: Vec<u8>,
}

/// A box within 0.5 px, or a stub.
const BOX: u8 = 1;
/// A box within 2 px.
const BOX_NEAR: u8 = 2;
/// A solid wall in the same lane.
const WALL: u8 = 4;

impl<'g> Steps<'g> {
    fn new(flat: bool, along: &'g [f64], lanes: &'g [f64]) -> Self {
        let n = along.len() * lanes.len();
        Steps {
            flat,
            along,
            lanes,
            cost: vec![0.0; n],
            closed: vec![0; n],
        }
    }

    fn seg(&self, lane: usize, i: usize) -> Seg {
        Seg {
            flat: self.flat,
            a: self.lanes[lane],
            b0: self.along[i],
            b1: self.along[i + 1],
        }
    }

    /// The steps whose end is past `from` and whose start is before `to`.
    fn between(&self, from: f64, to: f64) -> std::ops::Range<usize> {
        let steps = self.along.len() - 1;
        let first = self.along[1..].partition_point(|&e| e <= from);
        let end = self.along[..steps].partition_point(|&s| s < to);
        first..end.max(first)
    }

    /// The lanes in `lo..=hi`, a little more than asked: the caller checks each.
    fn lanes_near(&self, lo: f64, hi: f64) -> std::ops::Range<usize> {
        let first = self.lanes.partition_point(|&l| l < lo);
        first..self.lanes.partition_point(|&l| l <= hi).max(first)
    }

    fn add_box(&mut self, r: &Rect<'_>) {
        let (m0, m1, c0, c1) = if self.flat {
            (r.x0, r.x1, r.y0, r.y1)
        } else {
            (r.y0, r.y1, r.x0, r.x1)
        };
        for (pad, bit) in [(0.5, BOX), (2.0, BOX_NEAR)] {
            let steps = self.between(m0 - pad, m1 + pad);
            for lane in self.lanes_near(c0 - pad, c1 + pad) {
                let a = self.lanes[lane];
                if a < c1 + pad && a > c0 - pad {
                    let row = lane * self.along.len();
                    for c in &mut self.closed[row + steps.start..row + steps.end] {
                        *c |= bit;
                    }
                }
            }
        }
    }

    fn add_stub(&mut self, s: &Stub) {
        let (lanes, steps) = if s.flat == self.flat {
            (
                self.lanes_near(s.fixed - 0.5, s.fixed + 0.5),
                self.between(s.lo, s.hi),
            )
        } else {
            (
                self.lanes_near(s.lo - EPS, s.hi + EPS),
                self.between(s.fixed - 1.0, s.fixed + 1.0),
            )
        };
        for lane in lanes {
            for i in steps.clone() {
                if s.hit(&self.seg(lane, i)) {
                    self.closed[lane * self.along.len() + i] |= BOX | BOX_NEAR;
                }
            }
        }
    }

    /// `wallPenalty` and `solidWallPenalty`.
    fn add_wall(&mut self, w: &Seg, solid: bool) {
        let n = self.along.len();
        if w.flat != self.flat {
            for lane in self.lanes_near(w.b0, w.b1) {
                let a = self.lanes[lane];
                if a > w.b0 && a < w.b1 {
                    for i in self.between(w.a, w.a) {
                        self.cost[lane * n + i] += CROSS_COST as f32;
                    }
                }
            }
            return;
        }
        let steps = self.between(w.b0 - 2.0, w.b1 + 2.0);
        for lane in self.lanes_near(w.a - LANE_CLEAR, w.a + LANE_CLEAR) {
            if (self.lanes[lane] - w.a).abs() >= LANE_CLEAR {
                continue;
            }
            for i in steps.clone() {
                if !solid {
                    self.cost[lane * n + i] += OVERLAP_COST as f32;
                } else if overlaps(&self.seg(lane, i), w) {
                    self.cost[lane * n + i] += SOLID_OVERLAP_COST as f32;
                    self.closed[lane * n + i] |= WALL;
                }
            }
        }
    }
}

/// `heapPush`: a heap of states by their costs, which may change while a state is in it.
fn heap_push(heap: &mut Vec<u32>, costs: &[f64], state: u32) {
    let mut i = heap.len();
    heap.push(state);
    while i > 0 {
        let p = (i - 1) >> 1;
        if costs[heap[p] as usize] <= costs[state as usize] {
            break;
        }
        heap[i] = heap[p];
        i = p;
    }
    heap[i] = state;
}

/// `heapPop`.
fn heap_pop(heap: &mut Vec<u32>, costs: &[f64]) -> Option<u32> {
    let last = heap.pop()?;
    let Some(&top) = heap.first() else {
        return Some(last);
    };
    let cost = |s: u32| costs[s as usize];
    let n = heap.len();
    let mut i = 0;
    let mut l = 1;
    while l < n {
        let r = l + 1;
        let best = if r < n && cost(heap[r]) < cost(heap[l]) {
            r
        } else {
            l
        };
        if cost(last) <= cost(heap[best]) {
            break;
        }
        heap[i] = heap[best];
        i = best;
        l = 2 * i + 1;
    }
    heap[i] = last;
    Some(top)
}

/// The grid of one edge's search.
struct Grid<'g> {
    xs: &'g [f64],
    ys: &'g [f64],
    h: Steps<'g>,
    v: Steps<'g>,
    from: (usize, usize),
    to: (usize, usize),
    source: Side,
    target: Side,
}

const DIR_H: usize = 0;
const DIR_V: usize = 1;
const DIR_NONE: usize = 2;
const DIRS: usize = 3;

impl Grid<'_> {
    /// `dijkstraPath`: the cheapest way over the steps that `closed` leaves open.
    fn path(&self, closed: u8, work: &mut usize) -> Option<Vec<Point>> {
        let (w, h) = (self.xs.len(), self.ys.len());
        let mut dist = vec![f64::INFINITY; w * h * DIRS];
        let mut prev = vec![u32::MAX; w * h * DIRS];
        let mut heap: Vec<u32> = Vec::new();
        let start = (self.from.1 * w + self.from.0) * DIRS + DIR_NONE;
        dist[start] = 0.0;
        heap_push(&mut heap, &dist, start as u32);
        let back = outward(self.source);
        let bad_end = outward(self.target);
        while let Some(cur) = heap_pop(&mut heap, &dist) {
            let cur = cur as usize;
            let d = cur % DIRS;
            let cell = cur / DIRS;
            let (xi, yi) = (cell % w, cell / w);
            if (xi, yi) == self.to {
                return Some(self.trace(&prev, cur));
            }
            if *work >= MAX_WORK {
                return None;
            }
            *work += 1;
            for (dx, dy, nd) in [(1, 0, DIR_H), (-1, 0, DIR_H), (0, 1, DIR_V), (0, -1, DIR_V)] {
                let way = (f64::from(dx), f64::from(dy));
                if d == DIR_NONE && way == (-back.0, -back.1) {
                    continue;
                }
                let nx = xi.wrapping_add_signed(dx as isize);
                let ny = yi.wrapping_add_signed(dy as isize);
                if nx >= w || ny >= h || ((nx, ny) == self.to && way == bad_end) {
                    continue;
                }
                let (steps, step, len) = if nd == DIR_H {
                    let i = xi.min(nx);
                    (&self.h, yi * w + i, self.xs[i + 1] - self.xs[i])
                } else {
                    let i = yi.min(ny);
                    (&self.v, xi * h + i, self.ys[i + 1] - self.ys[i])
                };
                if steps.closed[step] & closed != 0 {
                    continue;
                }
                let turn = if d != DIR_NONE && d != nd {
                    TURN_COST
                } else {
                    0.0
                };
                let cost = dist[cur] + (len + turn + f64::from(steps.cost[step]));
                let next = (ny * w + nx) * DIRS + nd;
                if cost >= dist[next] {
                    continue;
                }
                dist[next] = cost;
                prev[next] = cur as u32;
                heap_push(&mut heap, &dist, next as u32);
            }
        }
        None
    }

    /// `tracePath`.
    fn trace(&self, prev: &[u32], goal: usize) -> Vec<Point> {
        let mut out = Vec::new();
        let mut s = goal as u32;
        while s != u32::MAX {
            let cell = s as usize / DIRS;
            out.push(Point {
                x: self.xs[cell % self.xs.len()],
                y: self.ys[cell / self.xs.len()],
            });
            s = prev[s as usize];
        }
        out.reverse();
        out
    }
}

/// `simplify`.
fn simplify(points: impl Iterator<Item = Point>, source: Side) -> Vec<RoutePoint> {
    let mut out: Vec<Point> = Vec::new();
    let collinear = |a: Point, b: Point, c: Point| {
        ((a.x - b.x).abs() < EPS && (b.x - c.x).abs() < EPS)
            || ((a.y - b.y).abs() < EPS && (b.y - c.y).abs() < EPS)
    };
    for p in points {
        if let Some(&prev) = out.last() {
            if (p.x - prev.x).hypot(p.y - prev.y) < EPS {
                continue;
            }
            if out.len() > 1 && collinear(out[out.len() - 2], prev, p) {
                out.pop();
            }
        }
        out.push(p);
    }
    (0..out.len())
        .map(|i| RoutePoint {
            x: out[i].x,
            y: out[i].y,
            h: if i == 0 {
                is_horizontal(source)
            } else {
                (out[i].y - out[i - 1].y).abs() < EPS
            },
        })
        .collect()
}

/// `PendingRoute`.
struct Pending<'e, 'a> {
    spec: &'e AliasEdge<'a>,
    ports: Ports,
}

/// `routeOne`.
fn route_one(
    item: &Pending<'_, '_>,
    lanes: (usize, usize),
    rects: &[Rect<'_>],
    walls: &Walls,
    work: &mut usize,
) -> Vec<RoutePoint> {
    let Ports {
        source,
        from,
        target,
        to,
    } = item.ports;
    let tip = |p: Point, side: Side, own: &str, lane: usize| {
        let desired = DEFAULT_STUB + lane as f64 * LANE_STEP;
        step_out(
            p,
            side,
            safe_stub(p, side, own, desired, rects, &walls.solid),
        )
    };
    let qs = tip(from, source, item.spec.source, lanes.0);
    let qt = tip(to, target, item.spec.target, lanes.1);
    let all = || walls.solid.iter().chain(&walls.alias);
    let lanes_at =
        |flat: bool| -> Vec<f64> { all().filter(|w| w.flat == flat).map(|w| w.a).collect() };
    let spans_x: Vec<_> = rects.iter().map(|r| (r.x0, r.x1)).collect();
    let spans_y: Vec<_> = rects.iter().map(|r| (r.y0, r.y1)).collect();
    let xs = coords(qs.x, qt.x, &spans_x, &lanes_at(false));
    let ys = coords(qs.y, qt.y, &spans_y, &lanes_at(true));
    let find = |list: &[f64], v: f64| list.iter().position(|x| (x - v).abs() < EPS);
    let ends = (
        find(&xs, qs.x).zip(find(&ys, qs.y)),
        find(&xs, qt.x).zip(find(&ys, qt.y)),
    );
    let cells = xs.len() * ys.len();
    let lanes = all().count() * (xs.len() + ys.len());
    let mut path = None;
    if let ((Some(s), Some(t)), true) = (ends, cells <= MAX_GRID && *work < MAX_WORK) {
        *work += (cells + lanes) / 8;
        let mut grid = Grid {
            h: Steps::new(true, &xs, &ys),
            v: Steps::new(false, &ys, &xs),
            xs: &xs,
            ys: &ys,
            from: s,
            to: t,
            source,
            target,
        };
        for steps in [&mut grid.h, &mut grid.v] {
            for r in rects {
                steps.add_box(r);
            }
            for w in &walls.alias {
                steps.add_wall(w, false);
            }
            for w in &walls.solid {
                steps.add_wall(w, true);
            }
            steps.add_stub(&Stub::new(from, qs));
            steps.add_stub(&Stub::new(to, qt));
        }
        path = [BOX_NEAR | WALL, BOX | WALL, BOX]
            .iter()
            .find_map(|&closed| grid.path(closed, work));
    }
    let path = path.unwrap_or_else(|| vec![qs, qt]);
    simplify(std::iter::once(from).chain(path).chain([to]), source)
}

/// `laneOrder`: how many lanes out of its box each edge starts, by the index in `items`.
fn lane_order(items: &[Pending<'_, '_>]) -> Vec<usize> {
    let mut by_side: Vec<Vec<usize>> = Vec::new();
    let mut index: HashMap<(&str, Side), usize> = HashMap::new();
    for (i, item) in items.iter().enumerate() {
        let list = *index
            .entry((item.spec.source, item.ports.source))
            .or_insert_with(|| {
                by_side.push(Vec::new());
                by_side.len() - 1
            });
        by_side[list].push(i);
    }
    let mut lanes = vec![0; items.len()];
    for list in by_side {
        // An alias edge leaves by the left or the right side.
        let y = |i: &usize| items[*i].ports.from.y;
        let (mut up, mut down): (Vec<usize>, Vec<usize>) =
            list.iter().partition(|&&i| items[i].ports.to.y < y(&i));
        up.sort_by(|a, b| y(a).total_cmp(&y(b)));
        down.sort_by(|a, b| y(b).total_cmp(&y(a)));
        for (lane, i) in up.into_iter().chain(down).enumerate() {
            lanes[i] = lane;
        }
    }
    lanes
}

/// `growBounds`: the drawing moved and widened to hold every route.
fn grow_bounds(model: &mut LayoutModel, padding: f64) {
    let (mut min_x, mut min_y) = (f64::INFINITY, f64::INFINITY);
    let (mut max_x, mut max_y) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
    let mut expand = |x: f64, y: f64| {
        min_x = min_x.min(x);
        max_x = max_x.max(x);
        min_y = min_y.min(y);
        max_y = max_y.max(y);
    };
    for (_, n) in model.nodes.iter() {
        expand(n.x - n.width / 2.0, n.y - n.height / 2.0);
        expand(n.x + n.width / 2.0, n.y + n.height / 2.0);
    }
    for (_, e) in model.edges.iter() {
        for p in &e.points {
            expand(p.x, p.y);
        }
    }
    if !min_x.is_finite() {
        return;
    }
    let dx = (padding - min_x).max(0.0);
    let dy = (padding - min_y).max(0.0);
    model.width = (model.width + dx).max(max_x + dx + padding);
    model.height = (model.height + dy).max(max_y + dy + padding);
    if dx == 0.0 && dy == 0.0 {
        return;
    }
    for n in model.nodes.values_mut() {
        n.x += dx;
        n.y += dy;
    }
    for e in model.edges.values_mut() {
        for p in &mut e.points {
            p.x += dx;
            p.y += dy;
        }
    }
}

/// `routeAliases`: each alias edge joins its row's port to a port of its own on its box, clear
/// of every box and of the lanes of the solid edges.
pub(super) fn route_aliases(
    mut model: LayoutModel,
    specs: &[AliasEdge<'_>],
    padding: f64,
) -> LayoutModel {
    if specs.is_empty() {
        return model;
    }
    let alias_ids: HashSet<&str> = specs.iter().map(|s| s.id.as_str()).collect();
    let mut walls = Walls::default();
    for (id, e) in model.edges.iter() {
        if !alias_ids.contains(id) {
            add_walls(&e.points, &mut walls.solid);
        }
    }
    let ids: Vec<(String, LayoutModelNode)> = model
        .nodes
        .iter()
        .map(|(id, n)| (id.to_string(), *n))
        .collect();
    let rects: Vec<Rect<'_>> = ids
        .iter()
        .map(|(id, n)| Rect {
            id,
            x0: n.x - n.width / 2.0,
            y0: n.y - n.height / 2.0,
            x1: n.x + n.width / 2.0,
            y1: n.y + n.height / 2.0,
        })
        .collect();
    // `prepareSpecs`.
    let prepared: Vec<Prepared<'_, '_>> = specs
        .iter()
        .filter_map(|spec| {
            let source = model.nodes.get(spec.source)?;
            let node = *model.nodes.get(spec.target)?;
            let side = facing_side(spec, &model, source);
            let from = port_point(source, side, spec.source_offset);
            let cross = if is_horizontal(spec.target_side) {
                from.y
            } else {
                from.x
            };
            Some(Prepared {
                spec,
                node,
                side,
                from,
                cross,
            })
        })
        .collect();
    let offsets = target_offsets(&prepared, &model, &alias_ids);
    let mut to_route: Vec<Pending<'_, '_>> = Vec::new();
    for p in &prepared {
        let spec = p.spec;
        let offset = offsets
            .get(spec.id.as_str())
            .copied()
            .unwrap_or(spec.target_offset);
        let ports = Ports {
            source: p.side,
            from: p.from,
            target: spec.target_side,
            to: port_point(&p.node, spec.target_side, offset),
        };
        let placed = model.edges.get(&spec.id);
        if is_valid(placed, spec, &ports, &rects, &walls) {
            if let Some(e) = placed {
                add_walls(&e.points, &mut walls.alias);
            }
            continue;
        }
        to_route.push(Pending { spec, ports });
    }
    // `routePending`.
    let lanes = lane_order(&to_route);
    let mut entered: HashMap<(&str, Side), usize> = HashMap::new();
    let mut work = 0;
    for (item, lane) in to_route.iter().zip(lanes) {
        let n = entered
            .entry((item.spec.target, item.spec.target_side))
            .or_insert(0);
        let points = route_one(item, (lane, *n), &rects, &walls, &mut work);
        *n += 1;
        add_walls(&points, &mut walls.alias);
        model.edges.set(
            &item.spec.id,
            LayoutModelEdge {
                points,
                label: None,
                start_label: None,
                end_label: None,
                ports: (item.ports.source, item.ports.target),
                curve: None,
                radius: None,
            },
        );
    }
    grow_bounds(&mut model, padding);
    model
}
