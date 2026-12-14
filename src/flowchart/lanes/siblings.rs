//! `direction/siblingSharedFaceRouting.ts`: a three-segment detour between
//! two aligned nodes straightened into one segment.

use super::geometry::{
    is_horizontal, is_vertical, orthogonal_segments_cross, same_axis_segments_overlap, same_point,
    segment_bounds_overlap_rect,
};
use super::{pt, sign, Bounds, LEdge, Layout, Pt};
use std::collections::HashMap;

const EPS: f64 = 1e-6;
const PORT_SHIFT: f64 = 4.0;
const LABEL_CLEARANCE_BUFFER: f64 = 3.0;
const MIN_ARROWHEAD_SPACING: f64 = 12.0;

/// A real node's center and box (`NodeBoundsInfo`).
#[derive(Clone)]
pub(super) struct Info {
    pub id: String,
    pub cx: f64,
    pub cy: f64,
    pub rect: Bounds,
}

/// `collectRealNodeBounds`: sized nodes other than groups and edge labels.
pub(super) fn real_node_bounds(layout: &Layout) -> (HashMap<String, Info>, Vec<Info>) {
    let mut by_id = HashMap::new();
    let mut list = Vec::new();
    for n in &layout.nodes {
        if n.is_edge_label || n.is_group {
            continue;
        }
        let Some(rect) = super::endpoints::node_rect(n) else {
            continue;
        };
        let info = Info {
            id: n.id.clone(),
            cx: n.x.unwrap_or(0.0),
            cy: n.y.unwrap_or(0.0),
            rect,
        };
        by_id.insert(info.id.clone(), info.clone());
        list.push(info);
    }
    (by_id, list)
}

/// `classifyThreeSegmentRoute`.
pub(super) fn three_segments(points: &[Pt], e: f64) -> bool {
    if points.len() != 4 {
        return false;
    }
    let [p0, p1, p2, p3] = [points[0], points[1], points[2], points[3]];
    (is_horizontal(p0, p1, e) && is_vertical(p1, p2, e) && is_horizontal(p2, p3, e))
        || (is_vertical(p0, p1, e) && is_horizontal(p1, p2, e) && is_vertical(p2, p3, e))
}

/// `segmentHitsAnyRect`.
pub(super) fn segment_hits_any_rect(
    a: Pt,
    b: Pt,
    rects: &[Info],
    exclude: &[&str],
    shrink: f64,
) -> bool {
    rects
        .iter()
        .filter(|r| !exclude.contains(&r.id.as_str()))
        .any(|r| segment_bounds_overlap_rect(a, b, &r.rect, -shrink))
}

/// `segmentConflictsWithAnyEdge`.
pub(super) fn segment_conflicts(a: Pt, b: Pt, edges: &[LEdge], exclude: usize, e: f64) -> bool {
    for (k, other) in edges.iter().enumerate() {
        if k == exclude || other.is_layout_only {
            continue;
        }
        let Some(points) = other.points.as_ref().filter(|p| p.len() >= 2) else {
            continue;
        };
        for w in points.windows(2) {
            if orthogonal_segments_cross(a, b, w[0], w[1], e, 1e-6)
                || same_axis_segments_overlap(a, b, w[0], w[1], e)
            {
                return true;
            }
        }
    }
    false
}

fn axis(p: Pt, x: bool) -> f64 {
    if x {
        p.x
    } else {
        p.y
    }
}

fn crowds_face_neighbour(edges: &[LEdge], k: usize, node: &Info, end: Pt, x_axis: bool) -> bool {
    let centre = pt(node.cx, node.cy);
    let face = sign(axis(end, !x_axis) - axis(centre, !x_axis));
    for (j, other) in edges.iter().enumerate() {
        if j == k || other.is_layout_only {
            continue;
        }
        let Some(points) = other.points.as_ref().filter(|p| !p.is_empty()) else {
            continue;
        };
        let mut attached = Vec::new();
        if other.end == node.id {
            attached.push(points[points.len() - 1]);
        }
        if other.start == node.id {
            attached.push(points[0]);
        }
        if attached.iter().any(|&p| {
            sign(axis(p, !x_axis) - axis(centre, !x_axis)) == face
                && (axis(p, x_axis) - axis(end, x_axis)).abs() < MIN_ARROWHEAD_SPACING
        }) {
            return true;
        }
    }
    false
}

fn pair_key(a: &str, b: &str) -> (String, String) {
    if super::js_str_lt(a, b) {
        (a.to_string(), b.to_string())
    } else {
        (b.to_string(), a.to_string())
    }
}

/// `straightenCollinearSiblingDetours`.
pub(super) fn straighten_collinear_sibling_detours(layout: &mut Layout) {
    let (info, rects) = real_node_bounds(layout);
    let label_dim: HashMap<String, (f64, f64)> = layout
        .nodes
        .iter()
        .filter(|n| !n.is_group && n.is_edge_label)
        .map(|n| {
            (
                n.id.clone(),
                (n.width.unwrap_or(0.0), n.height.unwrap_or(0.0)),
            )
        })
        .collect();
    for k in 0..layout.edges.len() {
        let edge = &layout.edges[k];
        if edge.is_layout_only {
            continue;
        }
        let Some(points) = edge.points.as_ref() else {
            continue;
        };
        if !three_segments(points, EPS) {
            continue;
        }
        let (Some(src), Some(dst)) = (info.get(&edge.start), info.get(&edge.end)) else {
            continue;
        };
        let collinear_x = (src.cx - dst.cx).abs() < EPS;
        let collinear_y = (src.cy - dst.cy).abs() < EPS;
        if collinear_x == collinear_y {
            continue;
        }
        let (target_src, target_dst) = if collinear_x {
            let below = dst.cy > src.cy;
            (
                pt(src.cx, if below { src.rect.bottom } else { src.rect.top }),
                pt(dst.cx, if below { dst.rect.top } else { dst.rect.bottom }),
            )
        } else {
            let east = dst.cx > src.cx;
            (
                pt(if east { src.rect.right } else { src.rect.left }, src.cy),
                pt(if east { dst.rect.left } else { dst.rect.right }, dst.cy),
            )
        };
        let ids = [src.id.as_str(), dst.id.as_str()];
        if segment_hits_any_rect(target_src, target_dst, &rects, &ids, 1.0) {
            continue;
        }
        // Clearance for this link's label and those of links between the
        // same two nodes.
        let target_pair = pair_key(&edge.start, &edge.end);
        let mut max_half: f64 = 0.0;
        let mut consider = |label: &Option<String>| {
            if let Some(d) = label.as_ref().and_then(|l| label_dim.get(l)) {
                let half = if collinear_x { d.0 / 2.0 } else { d.1 / 2.0 };
                if half > max_half {
                    max_half = half;
                }
            }
        };
        consider(&edge.label_node_id);
        for (j, other) in layout.edges.iter().enumerate() {
            if j == k || other.is_layout_only || other.start.is_empty() || other.end.is_empty() {
                continue;
            }
            if pair_key(&other.start, &other.end) != target_pair {
                continue;
            }
            consider(&other.label_node_id);
        }
        let label_shift = if max_half > 0.0 {
            max_half + LABEL_CLEARANCE_BUFFER
        } else {
            0.0
        };
        let shift = if label_shift > PORT_SHIFT {
            label_shift
        } else {
            PORT_SHIFT
        };
        let mut crowded: Option<Vec<Pt>> = None;
        let mut chosen: Option<Vec<Pt>> = None;
        for delta in [0.0, shift, -shift] {
            let (mut s, mut d) = (target_src, target_dst);
            if collinear_x {
                s.x += delta;
                d.x += delta;
                if s.x <= src.rect.left || s.x >= src.rect.right {
                    continue;
                }
                if d.x <= dst.rect.left || d.x >= dst.rect.right {
                    continue;
                }
            } else {
                s.y += delta;
                d.y += delta;
                if s.y <= src.rect.top || s.y >= src.rect.bottom {
                    continue;
                }
                if d.y <= dst.rect.top || d.y >= dst.rect.bottom {
                    continue;
                }
            }
            if segment_hits_any_rect(s, d, &rects, &ids, 1.0) {
                continue;
            }
            if segment_conflicts(s, d, &layout.edges, k, EPS) {
                continue;
            }
            let rescued = vec![s, d];
            if crowds_face_neighbour(&layout.edges, k, src, s, collinear_x)
                || crowds_face_neighbour(&layout.edges, k, dst, d, collinear_x)
            {
                if crowded.is_none() {
                    crowded = Some(rescued);
                }
                continue;
            }
            chosen = Some(rescued);
            crowded = None;
            break;
        }
        if let Some(p) = chosen.or(crowded) {
            layout.edges[k].points = Some(p);
        }
    }
}

/// `segmentConflictsWithAnyEdge` with `skipDegenerateOther`.
fn segment_conflicts_skipping_points(
    a: Pt,
    b: Pt,
    edges: &[LEdge],
    exclude: usize,
    e: f64,
) -> bool {
    edges.iter().enumerate().any(|(k, other)| {
        k != exclude
            && !other.is_layout_only
            && other.points.as_ref().is_some_and(|points| {
                points.windows(2).any(|w| {
                    !same_point(w[0], w[1], e)
                        && (orthogonal_segments_cross(a, b, w[0], w[1], e, 1e-6)
                            || same_axis_segments_overlap(a, b, w[0], w[1], e))
                })
            })
    })
}

/// `portSwapToLShape` (`direction/portSwap.ts`): a three-segment link that
/// leaves its source parallel to its first stretch leaves from the face
/// toward its target instead, when that makes it a one-bend L.
pub(super) fn port_swap_to_l_shape(layout: &mut Layout) {
    const PORT_SHIFT: f64 = 8.0;
    const TRY_DELTAS: [f64; 5] = [
        0.0,
        PORT_SHIFT,
        -PORT_SHIFT,
        2.0 * PORT_SHIFT,
        -2.0 * PORT_SHIFT,
    ];
    let (info, rects) = real_node_bounds(layout);
    for k in 0..layout.edges.len() {
        let edge = &layout.edges[k];
        if edge.is_layout_only {
            continue;
        }
        let Some(points) = edge.points.as_ref().filter(|p| p.len() >= 4) else {
            continue;
        };
        let route = super::geometry::dedupe(points, EPS);
        if !three_segments(&route, EPS) {
            continue;
        }
        let is_hvh = is_horizontal(route[0], route[1], EPS);
        let p3 = route[3];
        if edge.start.is_empty() || edge.end.is_empty() {
            continue;
        }
        let (Some(src), Some(dst)) = (info.get(&edge.start), info.get(&edge.end)) else {
            continue;
        };
        if (src.cx - dst.cx).abs() < EPS || (src.cy - dst.cy).abs() < EPS {
            continue;
        }
        let r = src.rect;
        let mut new_points = None;
        for delta in TRY_DELTAS {
            let (np0, np1) = if is_hvh {
                let y = if dst.cy > src.cy { r.bottom } else { r.top };
                let x = src.cx + delta;
                if x <= r.left + EPS || x >= r.right - EPS {
                    continue;
                }
                (pt(x, y), pt(x, p3.y))
            } else {
                let x = if dst.cx > src.cx { r.right } else { r.left };
                let y = src.cy + delta;
                if y <= r.top + EPS || y >= r.bottom - EPS {
                    continue;
                }
                (pt(x, y), pt(p3.x, y))
            };
            let np2 = p3;
            let first_degenerate = same_point(np0, np1, EPS);
            let second_degenerate = same_point(np1, np2, EPS);
            if first_degenerate && second_degenerate {
                continue;
            }
            if !first_degenerate && segment_hits_any_rect(np0, np1, &rects, &[&src.id], 1.0) {
                continue;
            }
            if !second_degenerate && segment_hits_any_rect(np1, np2, &rects, &[&dst.id], 1.0) {
                continue;
            }
            let conflicts = (!first_degenerate
                && segment_conflicts_skipping_points(np0, np1, &layout.edges, k, EPS))
                || (!second_degenerate
                    && segment_conflicts_skipping_points(np1, np2, &layout.edges, k, EPS));
            if conflicts {
                continue;
            }
            new_points = Some(if first_degenerate {
                vec![np1, np2]
            } else if second_degenerate {
                vec![np0, np1]
            } else {
                vec![np0, np1, np2]
            });
            break;
        }
        if let Some(p) = new_points {
            layout.edges[k].points = Some(p);
        }
    }
}
