//! `alignTerminalLegsAndRefresh`: `straightenAlignedCrossLaneEdges`
//! (`direction/alignedEdgeStraightening.ts`) and `alignTerminalLegsToPorts`
//! (`direction/terminalLegAlignment.ts`), with the checks they share
//! (`direction/terminalGeometry.ts`).

use super::crossings::{routes_touch_at_bend, strictly_cross, ROUTE_TOUCH_TOLERANCE};
use super::endpoints::node_rect;
use super::geometry::{
    dedupe, is_horizontal, is_vertical, orthogonal_segments, same_axis_segments_overlap, same_x,
    same_y, segment_bounds_overlap_rect, simplify, Seg, EPS,
};
use super::{pt, Bounds, LEdge, LNode, Layout, Pt};
use std::collections::HashMap;

const OBSTACLE_BUFFER: f64 = 2.0;
const ALIGNED_CENTRE_TOLERANCE: f64 = 1.0;
const CORNER_CLEARANCE: f64 = 4.0;

#[derive(Clone, Copy, PartialEq)]
enum Side {
    Top,
    Bottom,
    Left,
    Right,
}

impl Side {
    /// `runsAlongFace`: whether the face runs along x.
    fn along_x(self) -> bool {
        matches!(self, Side::Top | Side::Bottom)
    }
}

fn coord(p: Pt, x: bool) -> f64 {
    if x {
        p.x
    } else {
        p.y
    }
}

fn with_coord(p: Pt, x: bool, v: f64) -> Pt {
    if x {
        pt(v, p.y)
    } else {
        pt(p.x, v)
    }
}

struct Face {
    node: usize,
    rect: Bounds,
    side: Side,
}

/// `collectNodeRectEntries`: (id, box) of the real nodes and of the labels.
struct Obstacles {
    real: Vec<(String, Bounds)>,
    labels: Vec<(String, Bounds)>,
}

fn obstacles(layout: &Layout) -> Obstacles {
    let mut o = Obstacles {
        real: Vec::new(),
        labels: Vec::new(),
    };
    for i in super::map_order(layout) {
        let n = &layout.nodes[i];
        if n.is_group {
            continue;
        }
        let Some(rect) = node_rect(n) else { continue };
        if n.is_edge_label {
            o.labels.push((n.id.clone(), rect));
        } else {
            o.real.push((n.id.clone(), rect));
        }
    }
    o
}

fn hits_any(a: Pt, b: Pt, rects: &[(String, Bounds)], exclude: &[&str]) -> bool {
    rects
        .iter()
        .filter(|(id, _)| !exclude.contains(&id.as_str()))
        .any(|(_, r)| segment_bounds_overlap_rect(a, b, r, -OBSTACLE_BUFFER))
}

fn endpoint_through_face(p: Pt, r: &Bounds, side: Side) -> bool {
    let x = side.along_x();
    let (lo, hi) = if x {
        (r.left, r.right)
    } else {
        (r.top, r.bottom)
    };
    let outward = match side {
        Side::Top => r.top - p.y,
        Side::Bottom => p.y - r.bottom,
        Side::Left => r.left - p.x,
        Side::Right => p.x - r.right,
    };
    let v = coord(p, x);
    outward > -EPS && v >= lo - EPS && v <= hi + EPS
}

/// `faceIsOwn`.
fn face_is_own(layout: &Layout, face: &Face, edge: usize) -> bool {
    let id = &layout.nodes[face.node].id;
    layout.edges.iter().enumerate().all(|(k, other)| {
        if k == edge || other.is_layout_only {
            return true;
        }
        let points = other.points.as_deref().unwrap_or(&[]);
        [(&other.start, points.first()), (&other.end, points.last())]
            .into_iter()
            .all(|(end, p)| {
                end != id || p.is_none_or(|&p| !endpoint_through_face(p, &face.rect, face.side))
            })
    })
}

fn strict_crossings(route: &[Seg], other: &[Seg]) -> usize {
    route
        .iter()
        .map(|s| {
            other
                .iter()
                .filter(|o| strictly_cross(s.a, s.b, o.a, o.b, EPS))
                .count()
        })
        .sum()
}

/// `clearOfOtherEdges`.
fn clear_of_other_edges(layout: &Layout, edge: usize, current: &[Pt], moved: &[Pt]) -> bool {
    let moved_segs = orthogonal_segments(moved, EPS);
    let current_segs = orthogonal_segments(current, EPS);
    layout.edges.iter().enumerate().all(|(k, other)| {
        let points = dedupe(other.points.as_deref().unwrap_or(&[]), EPS);
        if k == edge || other.is_layout_only || points.len() < 2 {
            return true;
        }
        let segs = orthogonal_segments(&points, EPS);
        let overlaps = moved_segs.iter().any(|s| {
            segs.iter()
                .any(|o| same_axis_segments_overlap(s.a, s.b, o.a, o.b, EPS))
        });
        !overlaps
            && strict_crossings(&moved_segs, &segs) <= strict_crossings(&current_segs, &segs)
            && (!routes_touch_at_bend(moved, &points, ROUTE_TOUCH_TOLERANCE)
                || routes_touch_at_bend(current, &points, ROUTE_TOUCH_TOLERANCE))
    })
}

/// `clearOfNodes`.
fn clear_of_nodes(e: &LEdge, moved: &[Pt], o: &Obstacles) -> bool {
    let ids: Vec<&str> = [e.start.as_str(), e.end.as_str()]
        .into_iter()
        .filter(|id| !id.is_empty())
        .collect();
    let own_label: Vec<&str> = e.label_node_id.as_deref().into_iter().collect();
    let segs: Vec<(usize, Pt, Pt)> = (0..moved.len().saturating_sub(1))
        .filter(|&i| {
            is_horizontal(moved[i], moved[i + 1], EPS) || is_vertical(moved[i], moved[i + 1], EPS)
        })
        .map(|i| (i, moved[i], moved[i + 1]))
        .collect();
    let last = segs.len().wrapping_sub(1);
    segs.iter().all(|&(index, a, b)| {
        let excluded: &[&str] = if index == 0 || index == last {
            &ids
        } else {
            &[]
        };
        !hits_any(a, b, &o.real, excluded) && !hits_any(a, b, &o.labels, &own_label)
    })
}

/// A sized node that is not a group, with its center.
fn placed(layout: &Layout, index: &HashMap<String, usize>, id: &str) -> Option<(usize, Bounds)> {
    let &i = index.get(id)?;
    let n = &layout.nodes[i];
    if n.is_group {
        return None;
    }
    node_rect(n).map(|r| (i, r))
}

fn centre(n: &LNode) -> Pt {
    pt(n.x.unwrap_or(0.0), n.y.unwrap_or(0.0))
}

/// `straightLineFor`.
fn straight_line(
    layout: &Layout,
    index: &HashMap<String, usize>,
    e: &LEdge,
) -> Option<(Face, Face, [Pt; 2])> {
    let (s, sr) = placed(layout, index, &e.start)?;
    let (d, dr) = placed(layout, index, &e.end)?;
    if s == d || layout.nodes[s].parent_id == layout.nodes[d].parent_id {
        return None;
    }
    let (sc, dc) = (centre(&layout.nodes[s]), centre(&layout.nodes[d]));
    let face = |node, rect, side| Face { node, rect, side };
    if (sc.x - dc.x).abs() <= ALIGNED_CENTRE_TOLERANCE {
        let down = dr.top > sr.bottom;
        if !down && dr.bottom >= sr.top {
            return None;
        }
        let (ss, ds) = if down {
            (Side::Bottom, Side::Top)
        } else {
            (Side::Top, Side::Bottom)
        };
        return Some((
            face(s, sr, ss),
            face(d, dr, ds),
            [
                pt(sc.x, if down { sr.bottom } else { sr.top }),
                pt(sc.x, if down { dr.top } else { dr.bottom }),
            ],
        ));
    }
    if (sc.y - dc.y).abs() > ALIGNED_CENTRE_TOLERANCE {
        return None;
    }
    let right = dr.left > sr.right;
    if !right && dr.right >= sr.left {
        return None;
    }
    let (ss, ds) = if right {
        (Side::Right, Side::Left)
    } else {
        (Side::Left, Side::Right)
    };
    Some((
        face(s, sr, ss),
        face(d, dr, ds),
        [
            pt(if right { sr.right } else { sr.left }, sc.y),
            pt(if right { dr.left } else { dr.right }, sc.y),
        ],
    ))
}

/// `straightenAlignedCrossLaneEdges`.
fn straighten_aligned_cross_lane_edges(layout: &mut Layout) -> bool {
    let o = obstacles(layout);
    let index = layout.index();
    let mut changed = false;
    for k in 0..layout.edges.len() {
        let e = &layout.edges[k];
        if e.is_layout_only {
            continue;
        }
        let Some((from, to, line)) = straight_line(layout, &index, e) else {
            continue;
        };
        let current = dedupe(e.points.as_deref().unwrap_or(&[]), EPS);
        if current.len() < 2 {
            continue;
        }
        let already = current.len() == 2
            && current
                .iter()
                .zip(&line)
                .all(|(p, q)| (p.x - q.x).abs() < EPS && (p.y - q.y).abs() < EPS);
        if already {
            continue;
        }
        if face_is_own(layout, &from, k)
            && face_is_own(layout, &to, k)
            && clear_of_nodes(e, &line, &o)
            && clear_of_other_edges(layout, k, &current, &line)
        {
            layout.edges[k].points = Some(line.to_vec());
            changed = true;
        }
    }
    changed
}

/// The face a terminal leg leaves outward from.
fn face_of_leg(end: Pt, next: Pt, r: &Bounds) -> Option<Side> {
    let near = |a: f64, b: f64| (a - b).abs() < EPS;
    let within = |v: f64, lo: f64, hi: f64| v >= lo - EPS && v <= hi + EPS;
    if same_x(end, next, EPS) && within(end.x, r.left, r.right) {
        if near(end.y, r.bottom) && next.y > end.y {
            return Some(Side::Bottom);
        }
        if near(end.y, r.top) && next.y < end.y {
            return Some(Side::Top);
        }
    }
    if !same_y(end, next, EPS) || !within(end.y, r.top, r.bottom) {
        return None;
    }
    if near(end.x, r.right) && next.x > end.x {
        return Some(Side::Right);
    }
    (near(end.x, r.left) && next.x < end.x).then_some(Side::Left)
}

fn is_diamond(n: &LNode) -> bool {
    matches!(
        n.shape.as_str(),
        "question" | "diamond" | "diam" | "decision"
    )
}

/// `alignTerminalLegsToPorts`.
fn align_terminal_legs_to_ports(layout: &mut Layout) -> bool {
    let o = obstacles(layout);
    let index = layout.index();
    let mut changed = false;
    for k in 0..layout.edges.len() {
        if layout.edges[k].is_layout_only {
            continue;
        }
        for at_start in [true, false] {
            let e = &layout.edges[k];
            let mut route = dedupe(e.points.as_deref().unwrap_or(&[]), EPS);
            let id = if at_start { &e.start } else { &e.end };
            let Some(&ni) = index.get(id.as_str()) else {
                continue;
            };
            let node = &layout.nodes[ni];
            let Some(rect) = node_rect(node) else {
                continue;
            };
            if route.len() < 3 {
                continue;
            }
            if !at_start {
                route.reverse();
            }
            let Some(side) = face_of_leg(route[0], route[1], &rect) else {
                continue;
            };
            let x = side.along_x();
            if (coord(route[1], x) - coord(route[2], x)).abs() < EPS {
                continue;
            }
            // `alignedCoord`.
            let c = coord(centre(node), x);
            let along = coord(route[0], x);
            if (along - c).abs() < EPS {
                continue;
            }
            let target = if is_diamond(node) {
                c
            } else {
                let (lo, hi) = if x {
                    (rect.left, rect.right)
                } else {
                    (rect.top, rect.bottom)
                };
                if (along - lo).min(hi - along) <= CORNER_CLEARANCE + EPS {
                    c
                } else {
                    continue;
                }
            };
            let face = Face {
                node: ni,
                rect,
                side,
            };
            if !face_is_own(layout, &face, k) {
                continue;
            }
            let mut outward = vec![
                with_coord(route[0], x, target),
                with_coord(route[1], x, target),
            ];
            outward.extend_from_slice(&route[2..]);
            let mut moved = simplify(&dedupe(&outward, EPS));
            let mut current = route;
            if !at_start {
                current.reverse();
                moved.reverse();
            }
            if !clear_of_nodes(e, &moved, &o) || !clear_of_other_edges(layout, k, &current, &moved)
            {
                continue;
            }
            layout.edges[k].points = Some(moved);
            changed = true;
        }
    }
    changed
}

/// `alignTerminalLegsAndRefresh`.
pub(super) fn align_terminal_legs_and_refresh(layout: &mut Layout) {
    let straightened = straighten_aligned_cross_lane_edges(layout);
    if align_terminal_legs_to_ports(layout) || straightened {
        super::labels::anchor_labels(layout);
        super::endpoints::prepare_edge_endpoints(layout);
    }
}
