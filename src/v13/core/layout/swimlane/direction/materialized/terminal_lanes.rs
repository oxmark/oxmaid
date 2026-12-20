//! `separateSharedRenderedTerminalLanes` (`direction/materializedGeometry.ts`).

use super::super::super::{jmax, jmin, pt, Edge, Node, Pt, Rect};
use super::super::geometry::{dedupe, rect_of_node, same_point, same_x, same_y, EPS};
use super::super::label_anchoring::NodeMap;
use super::{aligned, EPS_LOCAL, MIN_SHARED};

const MIN_FACE_CLEARANCE: f64 = 16.0;
const TRACK_SHIFT: f64 = 7.0;
const SHIFTS: [f64; 6] = [
    -TRACK_SHIFT,
    TRACK_SHIFT,
    -2.0 * TRACK_SHIFT,
    2.0 * TRACK_SHIFT,
    -3.0 * TRACK_SHIFT,
    3.0 * TRACK_SHIFT,
];

struct Lane {
    edge: usize,
    node_id: String,
    at_start: bool,
    vertical: bool,
    coord: f64,
    min: f64,
    max: f64,
    boundary: Pt,
    rail_end: Pt,
    rect: Rect,
}

fn rect_intersect(node: &Node, p: Pt) -> Pt {
    let x = node.x.unwrap_or(0.0);
    let y = node.y.unwrap_or(0.0);
    let dx = p.x - x;
    let dy = p.y - y;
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

fn terminal_lane_for(
    edge: usize,
    e: &Edge,
    raw: &[Pt],
    at_start: bool,
    nodes: &[Node],
    map: &NodeMap,
) -> Option<Lane> {
    let points = dedupe(raw, EPS);
    if points.len() < 2 {
        return None;
    }
    let node_id = if at_start { &e.start } else { &e.end };
    if node_id.is_empty() {
        return None;
    }
    let node = map.get(nodes, node_id)?;
    let rect = rect_of_node(node)?;
    let n = points.len();
    let endpoint = if at_start { points[0] } else { points[n - 1] };
    let adjacent = if at_start { points[1] } else { points[n - 2] };
    let boundary = rect_intersect(node, endpoint);
    let rail_end = if aligned(adjacent, boundary) {
        adjacent
    } else {
        endpoint
    };
    let (vertical, coord, min, max) = if same_x(boundary, rail_end, EPS_LOCAL) {
        (
            true,
            boundary.x,
            jmin(boundary.y, rail_end.y),
            jmax(boundary.y, rail_end.y),
        )
    } else if same_y(boundary, rail_end, EPS_LOCAL) {
        (
            false,
            boundary.y,
            jmin(boundary.x, rail_end.x),
            jmax(boundary.x, rail_end.x),
        )
    } else {
        return None;
    };
    Some(Lane {
        edge,
        node_id: node_id.clone(),
        at_start,
        vertical,
        coord,
        min,
        max,
        boundary,
        rail_end,
        rect,
    })
}

fn projected_overlap(a: &Lane, b: &Lane) -> f64 {
    jmax(0.0, jmin(a.max, b.max) - jmax(a.min, b.min))
}

fn same_terminal_face(a: &Lane, b: &Lane) -> bool {
    if a.node_id != b.node_id || a.vertical != b.vertical {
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
    a.node_id == b.node_id
        && a.vertical == b.vertical
        && projected_overlap(a, b) >= MIN_SHARED
        && (a.coord - b.coord).abs() < 0.5
}

fn near_conflict(a: &Lane, b: &Lane) -> bool {
    if a.node_id != b.node_id || a.vertical != b.vertical || a.vertical || a.at_start == b.at_start
    {
        return false;
    }
    let shared = projected_overlap(a, b);
    if shared < MIN_SHARED {
        return false;
    }
    let face = a.rect.bottom - a.rect.top;
    if shared < face || shared > 2.0 * face {
        return false;
    }
    same_terminal_face(a, b) && (a.coord - b.coord).abs() < MIN_FACE_CLEARANCE
}

fn shifted_candidate(lane: &Lane, edges: &[Edge], shift: f64) -> Option<Vec<Pt>> {
    let points = dedupe(edges[lane.edge].pts(), EPS);
    if points.len() < 2 {
        return None;
    }
    let (sb, sr) = if lane.vertical {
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
    let (b, r) = (lane.boundary, lane.rect);
    let stays = if (b.y - r.top).abs() < 1.0 || (b.y - r.bottom).abs() < 1.0 {
        same_y(sb, b, EPS_LOCAL) && sb.x >= r.left + 1.0 && sb.x <= r.right - 1.0
    } else if (b.x - r.left).abs() < 1.0 || (b.x - r.right).abs() < 1.0 {
        same_x(sb, b, EPS_LOCAL) && sb.y >= r.top + 1.0 && sb.y <= r.bottom - 1.0
    } else {
        false
    };
    if !stays {
        return None;
    }
    let n = points.len();
    if lane.at_start {
        let adj = n > 1 && same_point(points[1], lane.rail_end, EPS_LOCAL);
        let rest = &points[if adj { 2 } else { 1 }..];
        if let Some(&next) = rest.first() {
            if !aligned(next, sr) {
                return None;
            }
        }
        let mut out = vec![sb, sr];
        out.extend_from_slice(rest);
        return Some(out);
    }
    let adj = n > 1 && same_point(points[n - 2], lane.rail_end, EPS_LOCAL);
    let before = &points[..n - if adj { 2 } else { 1 }];
    if let Some(&prev) = before.last() {
        if !aligned(prev, sr) {
            return None;
        }
    }
    let mut out = before.to_vec();
    out.push(sr);
    out.push(sb);
    Some(out)
}

fn straight_collinear(lane: &Lane, edges: &[Edge], nodes: &[Node], map: &NodeMap) -> bool {
    let e = &edges[lane.edge];
    let points = dedupe(e.pts(), EPS);
    if points.len() != 2 {
        return false;
    }
    let get = |id: &str| (!id.is_empty()).then(|| map.get(nodes, id)).flatten();
    let (Some(s), Some(t)) = (get(&e.start), get(&e.end)) else {
        return false;
    };
    let (sx, sy) = (s.x.unwrap_or(0.0), s.y.unwrap_or(0.0));
    let (tx, ty) = (t.x.unwrap_or(0.0), t.y.unwrap_or(0.0));
    let (a, b) = (points[0], points[1]);
    (same_y(a, b, EPS_LOCAL) && (sy - ty).abs() < 1.0 && (sx - tx).abs() > 1.0)
        || (same_x(a, b, EPS_LOCAL) && (sx - tx).abs() < 1.0 && (sy - ty).abs() > 1.0)
}

/// `separateSharedRenderedTerminalLanes`.
pub(crate) fn separate_shared_rendered_terminal_lanes(
    edges: &mut [Edge],
    nodes: &[Node],
    map: &NodeMap,
) {
    for _ in 0..8 {
        let mut lanes = Vec::new();
        for (k, e) in edges.iter().enumerate() {
            if e.is_layout_only {
                continue;
            }
            lanes.extend(terminal_lane_for(k, e, e.pts(), true, nodes, map));
            lanes.extend(terminal_lane_for(k, e, e.pts(), false, nodes, map));
        }
        let mut fix: Option<(usize, Vec<Pt>)> = None;
        'search: for i in 0..lanes.len() {
            for j in i + 1..lanes.len() {
                let (first, second) = (&lanes[i], &lanes[j]);
                let exact = exact_conflict(first, second);
                if first.edge == second.edge || !(exact || near_conflict(first, second)) {
                    continue;
                }
                let fixing_near = !exact;
                let key = |l: &Lane| straight_collinear(l, edges, nodes, map);
                let cmp = |a: &Lane, b: &Lane| -> i32 {
                    let (ap, bp) = (key(a), key(b));
                    if ap != bp {
                        return ap as i32 - bp as i32;
                    }
                    (!b.at_start) as i32 - (!a.at_start) as i32
                };
                let candidates = if cmp(second, first) < 0 {
                    [second, first]
                } else {
                    [first, second]
                };
                for lane in candidates {
                    for &shift in &SHIFTS {
                        let Some(candidate) = shifted_candidate(lane, edges, shift) else {
                            continue;
                        };
                        let e = &edges[lane.edge];
                        let Some(next) =
                            terminal_lane_for(lane.edge, e, &candidate, lane.at_start, nodes, map)
                        else {
                            continue;
                        };
                        if lanes.iter().any(|o| {
                            o.edge != lane.edge
                                && (exact_conflict(&next, o)
                                    || (fixing_near && near_conflict(&next, o)))
                        }) {
                            continue;
                        }
                        fix = Some((lane.edge, candidate));
                        break 'search;
                    }
                }
            }
        }
        match fix {
            Some((k, p)) => edges[k].points = Some(p),
            None => return,
        }
    }
}
