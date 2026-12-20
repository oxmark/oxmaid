//! `direction/siblingSharedFaceRouting.ts` (`straightenCollinearSiblingDetours`) and
//! `direction/portSwap.ts` (`portSwapToLShape`).

use std::collections::HashMap;

use super::super::config::{MIN_ARROWHEAD_SPACING, ROUTE_TOUCH_TOLERANCE};
use super::super::{jmax, pt, sign, Axis, Edge, Node, Pt};
use super::geometry::{
    classify_three, collect_real_node_bounds, dedupe, node_pair, routes_touch_at_bend, same_point,
    segment_conflicts_with_any_edge, segment_hits_any_rect, NodeInfo, RectEntry, Three,
};

const EPS: f64 = 1e-6;
const MIN_PORT_SPACING: f64 = 8.0;
const LABEL_CLEARANCE_BUFFER: f64 = 3.0;

fn crowds_face_neighbour(
    edges: &[Edge],
    edge: usize,
    node_id: &str,
    info: &NodeInfo,
    end: Pt,
    axis: Axis,
) -> bool {
    let centre = pt(info.cx, info.cy);
    let across = axis.other();
    let face = sign(end.get(across) - centre.get(across));
    for (k, other) in edges.iter().enumerate() {
        let p = other.pts();
        if k == edge || other.is_layout_only || p.is_empty() {
            continue;
        }
        let mut attached: Vec<Pt> = Vec::with_capacity(2);
        if other.end == node_id {
            attached.push(p[p.len() - 1]);
        }
        if other.start == node_id {
            attached.push(p[0]);
        }
        if attached.iter().any(|q| {
            sign(q.get(across) - centre.get(across)) == face
                && (q.get(axis) - end.get(axis)).abs() < MIN_ARROWHEAD_SPACING - EPS
        }) {
            return true;
        }
    }
    false
}

fn touches_corner_of_another_route(edges: &[Edge], edge: usize, line: &[Pt]) -> bool {
    edges.iter().enumerate().any(|(k, o)| {
        k != edge
            && !o.is_layout_only
            && !o.pts().is_empty()
            && routes_touch_at_bend(line, o.pts(), ROUTE_TOUCH_TOLERANCE)
    })
}

fn pair_key(a: &str, b: &str) -> String {
    if super::super::js_lt(a, b) {
        format!("{a}::{b}")
    } else {
        format!("{b}::{a}")
    }
}

fn shift_deltas(effective: f64) -> Vec<f64> {
    let mut shifts: Vec<f64> = Vec::new();
    for s in [
        effective,
        jmax(ROUTE_TOUCH_TOLERANCE, effective),
        jmax(MIN_ARROWHEAD_SPACING, effective),
    ] {
        if !shifts.iter().any(|&x| x == s) {
            shifts.push(s);
        }
    }
    let mut out = vec![0.0];
    for s in shifts {
        out.push(s);
        out.push(-s);
    }
    out
}

/// `straightenCollinearSiblingDetours`.
pub(crate) fn straighten_collinear_sibling_detours(edges: &mut [Edge], nodes: &[Node]) {
    let (infos, rects) = collect_real_node_bounds(nodes);
    let mut label_dims: HashMap<&str, (f64, f64)> = HashMap::new();
    for n in nodes {
        if !n.is_group && n.is_edge_label {
            label_dims.insert(
                n.id.as_str(),
                (n.width.unwrap_or(0.0), n.height.unwrap_or(0.0)),
            );
        }
    }
    for k in 0..edges.len() {
        let edge = &edges[k];
        if edge.is_layout_only || classify_three(edge.pts(), EPS).is_none() {
            continue;
        }
        let Some((si, di, cx, cy)) = node_pair(edge, &infos, EPS) else {
            continue;
        };
        if cx == cy {
            continue;
        }
        let (src_id, dst_id) = (edge.start.as_str(), edge.end.as_str());
        let (ts, td) = if cx {
            let below = di.cy > si.cy;
            (
                pt(si.cx, if below { si.rect.bottom } else { si.rect.top }),
                pt(di.cx, if below { di.rect.top } else { di.rect.bottom }),
            )
        } else {
            let east = di.cx > si.cx;
            (
                pt(if east { si.rect.right } else { si.rect.left }, si.cy),
                pt(if east { di.rect.left } else { di.rect.right }, di.cy),
            )
        };
        if segment_hits_any_rect(ts, td, &rects, &[src_id, dst_id], 1.0) {
            continue;
        }
        let axis = if cx { Axis::X } else { Axis::Y };
        let key = pair_key(src_id, dst_id);
        let siblings: Vec<usize> = (0..edges.len())
            .filter(|&o| {
                let other = &edges[o];
                o != k
                    && !other.is_layout_only
                    && !other.start.is_empty()
                    && !other.end.is_empty()
                    && pair_key(&other.start, &other.end) == key
            })
            .collect();
        let mut max_half: f64 = 0.0;
        for &e in std::iter::once(&k).chain(siblings.iter()) {
            if let Some(&(w, h)) = edges[e]
                .label_node_id
                .as_deref()
                .and_then(|l| label_dims.get(l))
            {
                max_half = jmax(max_half, if axis == Axis::X { w / 2.0 } else { h / 2.0 });
            }
        }
        let label_shift = if max_half > 0.0 {
            max_half + LABEL_CLEARANCE_BUFFER
        } else {
            0.0
        };
        let effective = jmax(
            label_shift,
            if siblings.is_empty() {
                MIN_PORT_SPACING / 2.0
            } else {
                MIN_ARROWHEAD_SPACING
            },
        );
        if let Some(r) = rescue_line(
            edges,
            k,
            si,
            di,
            ts,
            td,
            &shift_deltas(effective),
            axis,
            &rects,
        ) {
            edges[k].points = Some(r);
        }
    }
}

fn rescue_line(
    edges: &[Edge],
    k: usize,
    si: &NodeInfo,
    di: &NodeInfo,
    ts: Pt,
    td: Pt,
    deltas: &[f64],
    axis: Axis,
    rects: &[RectEntry],
) -> Option<Vec<Pt>> {
    let (src_id, dst_id) = (edges[k].start.as_str(), edges[k].end.as_str());
    let mut crowded: Option<Vec<Pt>> = None;
    let on = |p: Pt, n: &NodeInfo| p.get(axis) > n.rect.lo(axis) && p.get(axis) < n.rect.hi(axis);
    for &delta in deltas {
        let src = ts.with(axis, ts.get(axis) + delta);
        let dst = td.with(axis, td.get(axis) + delta);
        if !(on(src, si) && on(dst, di))
            || segment_hits_any_rect(src, dst, rects, &[src_id, dst_id], 1.0)
            || segment_conflicts_with_any_edge(src, dst, edges, Some(k), EPS, false)
        {
            continue;
        }
        let rescued = vec![src, dst];
        if crowds_face_neighbour(edges, k, src_id, si, src, axis)
            || crowds_face_neighbour(edges, k, dst_id, di, dst, axis)
            || touches_corner_of_another_route(edges, k, &rescued)
        {
            if crowded.is_none() {
                crowded = Some(rescued);
            }
            continue;
        }
        return Some(rescued);
    }
    crowded
}

/// `portSwapToLShape`.
pub(crate) fn port_swap_to_l_shape(edges: &mut [Edge], nodes: &[Node]) {
    let (infos, rects) = collect_real_node_bounds(nodes);
    const SHIFT: f64 = MIN_PORT_SPACING;
    for k in 0..edges.len() {
        let edge = &edges[k];
        if edge.is_layout_only || edge.pts().len() < 4 {
            continue;
        }
        let d = dedupe(edge.pts(), EPS);
        let Some(kind) = classify_three(&d, EPS) else {
            continue;
        };
        let p3 = d[3];
        let Some((si, di, cx, cy)) = node_pair(edge, &infos, EPS) else {
            continue;
        };
        if cx || cy {
            continue;
        }
        let (src_id, dst_id) = (edge.start.as_str(), edge.end.as_str());
        let r = si.rect;
        let mut new_pts: Option<Vec<Pt>> = None;
        for delta in [0.0, SHIFT, -SHIFT, 2.0 * SHIFT, -2.0 * SHIFT] {
            let (np0, np1, np2) = if kind == Three::Hvh {
                let below = di.cy > si.cy;
                let y = if below { r.bottom } else { r.top };
                let x = si.cx + delta;
                if x <= r.left + EPS || x >= r.right - EPS {
                    continue;
                }
                (pt(x, y), pt(x, p3.y), p3)
            } else {
                let east = di.cx > si.cx;
                let x = if east { r.right } else { r.left };
                let y = si.cy + delta;
                if y <= r.top + EPS || y >= r.bottom - EPS {
                    continue;
                }
                (pt(x, y), pt(p3.x, y), p3)
            };
            let first_degenerate = same_point(np0, np1, EPS);
            let second_degenerate = same_point(np1, np2, EPS);
            if first_degenerate && second_degenerate {
                continue;
            }
            if !first_degenerate && segment_hits_any_rect(np0, np1, &rects, &[src_id], 1.0) {
                continue;
            }
            if !second_degenerate && segment_hits_any_rect(np1, np2, &rects, &[dst_id], 1.0) {
                continue;
            }
            let c1 = !first_degenerate
                && segment_conflicts_with_any_edge(np0, np1, edges, Some(k), EPS, true);
            let c2 = !second_degenerate
                && segment_conflicts_with_any_edge(np1, np2, edges, Some(k), EPS, true);
            if c1 || c2 {
                continue;
            }
            new_pts = Some(if first_degenerate {
                vec![np1, np2]
            } else if second_degenerate {
                vec![np0, np1]
            } else {
                vec![np0, np1, np2]
            });
            break;
        }
        if let Some(p) = new_pts {
            edges[k].points = Some(p);
        }
    }
}
