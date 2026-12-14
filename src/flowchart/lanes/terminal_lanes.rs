//! `separateSharedRenderedTerminalLanes` (`direction/materializedGeometry.ts`):
//! two links whose first or last stretch runs along the same track into the
//! same node face are pulled apart onto parallel tracks.

use super::endpoints::node_rect;
use super::geometry::{dedupe, same_point, same_x, same_y, EPS};
use super::{pt, Bounds, LNode, Layout, Pt};
use std::collections::HashMap;

const MIN_SHARED: f64 = 8.0;
const MIN_FACE_CLEARANCE: f64 = 16.0;
const TRACK_SHIFT: f64 = 7.0;
const FACE_CORNER_INSET: f64 = 8.0;
const SHIFTS: [f64; 6] = [
    -TRACK_SHIFT,
    TRACK_SHIFT,
    -2.0 * TRACK_SHIFT,
    2.0 * TRACK_SHIFT,
    -3.0 * TRACK_SHIFT,
    3.0 * TRACK_SHIFT,
];

fn usable_face(low: f64, high: f64) -> (f64, f64) {
    let inset = FACE_CORNER_INSET.min((high - low) / 4.0);
    (low + inset, high - inset)
}

fn aligned(a: Pt, b: Pt) -> bool {
    same_x(a, b, EPS) || same_y(a, b, EPS)
}

/// `Math.sign`, with both zeros as 0.
fn sign(v: f64) -> f64 {
    if v > 0.0 {
        1.0
    } else if v < 0.0 {
        -1.0
    } else {
        0.0
    }
}

#[derive(Clone, Copy)]
struct Lane {
    edge: usize,
    node: usize,
    at_start: bool,
    vertical: bool,
    coord: f64,
    min: f64,
    max: f64,
    boundary: Pt,
    rail_end: Pt,
    rect: Bounds,
}

fn rect_intersect(node: &LNode, point: Pt) -> Pt {
    let x = node.x.unwrap_or(0.0);
    let y = node.y.unwrap_or(0.0);
    let dx = point.x - x;
    let dy = point.y - y;
    let mut w = node.width.unwrap_or(0.0) / 2.0;
    let mut h = node.height.unwrap_or(0.0) / 2.0;
    if dy.abs() * w > dx.abs() * h {
        if dy < 0.0 {
            h = -h;
        }
        return pt(x + if dy == 0.0 { 0.0 } else { h * dx / dy }, y + h);
    }
    if dx < 0.0 {
        w = -w;
    }
    pt(x + w, y + if dx == 0.0 { 0.0 } else { w * dy / dx })
}

struct Ctx<'a> {
    layout: &'a Layout,
    index: HashMap<String, usize>,
}

impl Ctx<'_> {
    fn node(&self, id: &str) -> Option<usize> {
        self.index.get(id).copied()
    }

    fn lane_for(&self, edge: usize, points: &[Pt], at_start: bool) -> Option<Lane> {
        let points = dedupe(points, EPS);
        if points.len() < 2 {
            return None;
        }
        let e = &self.layout.edges[edge];
        let node_id = if at_start { &e.start } else { &e.end };
        if node_id.is_empty() {
            return None;
        }
        let node = self.node(node_id)?;
        let n = &self.layout.nodes[node];
        let rect = node_rect(n)?;
        let endpoint = if at_start {
            points[0]
        } else {
            points[points.len() - 1]
        };
        let adjacent = if at_start {
            points[1]
        } else {
            points[points.len() - 2]
        };
        let boundary = rect_intersect(n, endpoint);
        let rail_end = if aligned(adjacent, boundary) {
            adjacent
        } else {
            endpoint
        };
        let lane = |vertical: bool, coord: f64, a: f64, b: f64| Lane {
            edge,
            node,
            at_start,
            vertical,
            coord,
            min: a.min(b),
            max: a.max(b),
            boundary,
            rail_end,
            rect,
        };
        if same_x(boundary, rail_end, EPS) {
            return Some(lane(true, boundary.x, boundary.y, rail_end.y));
        }
        if same_y(boundary, rail_end, EPS) {
            return Some(lane(false, boundary.y, boundary.x, rail_end.x));
        }
        None
    }

    fn edge_lane(&self, edge: usize, at_start: bool) -> Option<Lane> {
        let points = self.layout.edges[edge].points.as_deref().unwrap_or(&[]);
        self.lane_for(edge, points, at_start)
    }

    fn straight_collinear(&self, lane: &Lane) -> bool {
        let e = &self.layout.edges[lane.edge];
        let points = dedupe(e.points.as_deref().unwrap_or(&[]), EPS);
        if points.len() != 2 {
            return false;
        }
        let (Some(s), Some(t)) = (self.node(&e.start), self.node(&e.end)) else {
            return false;
        };
        let (s, t) = (&self.layout.nodes[s], &self.layout.nodes[t]);
        let (sx, sy) = (s.x.unwrap_or(0.0), s.y.unwrap_or(0.0));
        let (tx, ty) = (t.x.unwrap_or(0.0), t.y.unwrap_or(0.0));
        let (a, b) = (points[0], points[1]);
        (same_y(a, b, EPS) && (sy - ty).abs() < 1.0 && (sx - tx).abs() > 1.0)
            || (same_x(a, b, EPS) && (sx - tx).abs() < 1.0 && (sy - ty).abs() > 1.0)
    }

    fn shifted(&self, lane: &Lane, shift: f64) -> Option<Vec<Pt>> {
        let points = dedupe(
            self.layout.edges[lane.edge]
                .points
                .as_deref()
                .unwrap_or(&[]),
            EPS,
        );
        if points.len() < 2 {
            return None;
        }
        let (boundary, rail_end) = if lane.vertical {
            (
                pt(lane.boundary.x + shift, lane.boundary.y),
                pt(lane.rail_end.x + shift, lane.rail_end.y),
            )
        } else {
            (
                pt(lane.boundary.x, lane.boundary.y + shift),
                pt(lane.rail_end.x, lane.rail_end.y + shift),
            )
        };
        let r = &lane.rect;
        let b = lane.boundary;
        let on_face = if (b.y - r.top).abs() < 1.0 || (b.y - r.bottom).abs() < 1.0 {
            let (low, high) = usable_face(r.left, r.right);
            same_y(boundary, b, EPS) && boundary.x >= low && boundary.x <= high
        } else if (b.x - r.left).abs() < 1.0 || (b.x - r.right).abs() < 1.0 {
            let (low, high) = usable_face(r.top, r.bottom);
            same_x(boundary, b, EPS) && boundary.y >= low && boundary.y <= high
        } else {
            false
        };
        if !on_face {
            return None;
        }
        if lane.at_start {
            let skip = if same_point(points[1], lane.rail_end, EPS) {
                2
            } else {
                1
            };
            let rest = &points[skip.min(points.len())..];
            if rest.first().is_some_and(|&n| !aligned(n, rail_end)) {
                return None;
            }
            let mut out = Vec::with_capacity(rest.len() + 2);
            out.push(boundary);
            out.push(rail_end);
            out.extend_from_slice(rest);
            return Some(out);
        }
        let keep = if same_point(points[points.len() - 2], lane.rail_end, EPS) {
            points.len() - 2
        } else {
            points.len() - 1
        };
        let mut out = points[..keep].to_vec();
        if out.last().is_some_and(|&p| !aligned(p, rail_end)) {
            return None;
        }
        out.push(rail_end);
        out.push(boundary);
        Some(out)
    }
}

fn overlap(a: &Lane, b: &Lane) -> f64 {
    (a.max.min(b.max) - a.min.max(b.min)).max(0.0)
}

fn same_face(a: &Lane, b: &Lane) -> bool {
    if a.node != b.node || a.vertical != b.vertical {
        return false;
    }
    if !a.vertical {
        let on =
            (a.boundary.x - a.rect.left).abs() < 1.0 || (a.boundary.x - a.rect.right).abs() < 1.0;
        return on && same_x(a.boundary, b.boundary, 1.0);
    }
    let on = (a.boundary.y - a.rect.top).abs() < 1.0 || (a.boundary.y - a.rect.bottom).abs() < 1.0;
    on && same_y(a.boundary, b.boundary, 1.0)
}

fn exact_conflict(a: &Lane, b: &Lane) -> bool {
    a.node == b.node
        && a.vertical == b.vertical
        && overlap(a, b) >= MIN_SHARED
        && (a.coord - b.coord).abs() < 0.5
}

fn near_conflict(a: &Lane, b: &Lane) -> bool {
    if a.node != b.node || a.vertical != b.vertical || a.vertical || a.at_start == b.at_start {
        return false;
    }
    let shared = overlap(a, b);
    if shared < MIN_SHARED {
        return false;
    }
    let span = a.rect.bottom - a.rect.top;
    if shared < span || shared > 2.0 * span {
        return false;
    }
    same_face(a, b) && (a.coord - b.coord).abs() < MIN_FACE_CLEARANCE
}

fn usable_span(lane: &Lane) -> (f64, f64) {
    if lane.vertical {
        usable_face(lane.rect.left, lane.rect.right)
    } else {
        usable_face(lane.rect.top, lane.rect.bottom)
    }
}

fn shift_to_face_limit(lane: &Lane, other: &Lane) -> f64 {
    let (low, high) = usable_span(lane);
    let away = if lane.coord < other.coord {
        low - lane.coord
    } else {
        high - lane.coord
    };
    if sign(away) == sign(lane.coord - other.coord) {
        away
    } else {
        0.0
    }
}

/// The distance from a lane to the closest other track along the same
/// stretch of its face (`Infinity` without one).
fn closest_gap(lanes: &[Lane], lane: &Lane, at: &Lane) -> f64 {
    lanes
        .iter()
        .filter(|o| {
            o.edge != lane.edge
                && o.node == at.node
                && o.vertical == at.vertical
                && overlap(at, o) >= MIN_SHARED
        })
        .map(|o| (at.coord - o.coord).abs())
        .fold(f64::INFINITY, f64::min)
}

pub(super) fn separate_shared_rendered_terminal_lanes(layout: &mut Layout) {
    for _ in 0..8 {
        let ctx = Ctx {
            layout,
            index: layout.index(),
        };
        let mut lanes: Vec<Lane> = Vec::new();
        for (i, e) in layout.edges.iter().enumerate() {
            if e.is_layout_only {
                continue;
            }
            lanes.extend(ctx.edge_lane(i, true));
            lanes.extend(ctx.edge_lane(i, false));
        }
        let mut fix: Option<(usize, Vec<Pt>)> = None;
        'search: for i in 0..lanes.len() {
            for j in i + 1..lanes.len() {
                let (first, second) = (&lanes[i], &lanes[j]);
                let exact = exact_conflict(first, second);
                if first.edge == second.edge || !(exact || near_conflict(first, second)) {
                    continue;
                }
                let near = !exact;
                let key = |l: &Lane| (ctx.straight_collinear(l), l.at_start);
                // Links kept straight last, then link ends before link starts.
                let mut candidates = [first, second];
                if key(second) < key(first) {
                    candidates.swap(0, 1);
                }
                let conflicts = |lane: &Lane, next: &Lane, near: bool| {
                    lanes.iter().any(|o| {
                        o.edge != lane.edge
                            && (exact_conflict(next, o) || (near && near_conflict(next, o)))
                    })
                };
                let accept = |lane: &Lane, candidate: Option<Vec<Pt>>, near: bool, keep: bool| {
                    let candidate = candidate?;
                    let next = ctx.lane_for(lane.edge, &candidate, lane.at_start)?;
                    if conflicts(lane, &next, near)
                        || (keep
                            && closest_gap(&lanes, lane, &next) < closest_gap(&lanes, lane, lane))
                    {
                        return None;
                    }
                    Some((lane.edge, candidate))
                };
                let movable: Vec<&Lane> = candidates
                    .into_iter()
                    .filter(|l| !near || !ctx.straight_collinear(l))
                    .collect();
                for lane in &movable {
                    if let Some(f) = SHIFTS
                        .iter()
                        .find_map(|&s| accept(lane, ctx.shifted(lane, s), near, false))
                    {
                        fix = Some(f);
                        break 'search;
                    }
                }
                for lane in &movable {
                    let other = if std::ptr::eq(*lane, first) {
                        second
                    } else {
                        first
                    };
                    let shifts: Vec<f64> = if near {
                        vec![shift_to_face_limit(lane, other)]
                    } else {
                        let (low, high) = usable_span(lane);
                        vec![low - lane.coord, high - lane.coord]
                    };
                    if let Some(f) = shifts.iter().find_map(|&s| {
                        if s.abs() > EPS {
                            accept(lane, ctx.shifted(lane, s), false, true)
                        } else {
                            None
                        }
                    }) {
                        fix = Some(f);
                        break 'search;
                    }
                }
            }
        }
        let Some((edge, points)) = fix else {
            return;
        };
        layout.edges[edge].points = Some(points);
    }
}
