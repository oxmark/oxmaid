//! `direction/terminalStub.ts`: a short last leg folded into a straight run to the centre
//! of the target's face.

use crate::grid::hash::HashSet;

use super::super::{hypot, pt, to_fixed, Edge, Node, Pt};
use super::geometry::{
    collect_node_rect_entries, dedupe, is_horizontal, is_vertical, point_inside_rect, rect_of_node,
    same_x, same_y, segment_hits_any_rect, segments_strictly_cross,
};
use super::label_anchoring::NodeMap;

const MIN_STUB: f64 = 10.0;
const EPS: f64 = 1e-3;
const BUFFER: f64 = 2.0;

fn seg_key(a: Pt, b: Pt) -> String {
    format!(
        "{},{}|{},{}",
        to_fixed(a.x, 3),
        to_fixed(a.y, 3),
        to_fixed(b.x, 3),
        to_fixed(b.y, 3)
    )
}

/// `collapseShortTerminalStub`.
pub(crate) fn collapse_short_terminal_stub(edges: &mut [Edge], nodes: &mut [Node], map: &NodeMap) {
    let (real, labels) = collect_node_rect_entries(&map.values(nodes));
    for k in 0..edges.len() {
        let edge = &edges[k];
        if edge.is_layout_only || edge.pts().len() < 4 {
            continue;
        }
        let p = dedupe(edge.pts(), EPS);
        if p.len() < 4 {
            continue;
        }
        let n = p.len() - 1;
        let (end, penult, prev) = (p[n], p[n - 1], p[n - 2]);
        let last_len = hypot(end.x - penult.x, end.y - penult.y);
        #[allow(clippy::manual_range_contains)] // NaN lengths go on, as in TS.
        if last_len >= MIN_STUB || last_len < EPS {
            continue;
        }
        let (pdx, pdy) = (penult.x - prev.x, penult.y - prev.y);
        if hypot(pdx, pdy) < EPS {
            continue;
        }
        let last_h = is_horizontal(penult, end, EPS);
        let last_v = is_vertical(penult, end, EPS);
        let pen_h = is_horizontal(prev, penult, EPS);
        let pen_v = is_vertical(prev, penult, EPS);
        if !((last_h && pen_v) || (last_v && pen_h)) {
            continue;
        }
        let (src_id, dst_id) = (edge.start.as_str(), edge.end.as_str());
        let Some(dst) = (!dst_id.is_empty())
            .then(|| map.get(nodes, dst_id))
            .flatten()
        else {
            continue;
        };
        let (dcx, dcy) = (dst.x.unwrap_or(0.0), dst.y.unwrap_or(0.0));
        let Some(dr) = rect_of_node(dst) else {
            continue;
        };
        let (new_prev, new_end) = if pen_v {
            let below = pdy < 0.0;
            (
                pt(dcx, prev.y),
                pt(dcx, if below { dr.bottom } else { dr.top }),
            )
        } else {
            let left = pdx > 0.0;
            (
                pt(prev.x, dcy),
                pt(if left { dr.right } else { dr.left }, dcy),
            )
        };
        let dst_ex: Vec<&str> = if dst_id.is_empty() {
            vec![]
        } else {
            vec![dst_id]
        };
        if segment_hits_any_rect(new_prev, new_end, &real, &dst_ex, -BUFFER) {
            continue;
        }
        if segment_hits_any_rect(new_prev, new_end, &labels, &[], -BUFFER) {
            continue;
        }
        if !src_id.is_empty() {
            if let Some(sr) = map.get(nodes, src_id).and_then(rect_of_node) {
                if point_inside_rect(new_prev, &sr, BUFFER) {
                    continue;
                }
            }
        }
        let own: HashSet<String> = (0..p.len() - 1).map(|i| seg_key(p[i], p[i + 1])).collect();
        let crosses_other = |from: Pt, to: Pt| {
            edges.iter().enumerate().any(|(o, other)| {
                if o == k || other.is_layout_only {
                    return false;
                }
                let op = other.pts();
                if op.len() < 2 {
                    return false;
                }
                (0..op.len() - 1).any(|i| {
                    !own.contains(&seg_key(op[i], op[i + 1]))
                        && segments_strictly_cross(from, to, op[i], op[i + 1], EPS)
                })
            })
        };
        if crosses_other(new_prev, new_end) {
            continue;
        }
        if n >= 3 {
            let before = p[n - 3];
            let ends: Vec<&str> = [src_id, dst_id]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect();
            if segment_hits_any_rect(before, new_prev, &real, &ends, -BUFFER) {
                continue;
            }
            if crosses_other(before, new_prev) {
                continue;
            }
        }
        let mut new_pts = p[..n - 2].to_vec();
        new_pts.push(new_prev);
        new_pts.push(new_end);
        let label = edge.label_node_id.clone().filter(|l| !l.is_empty());
        edges[k].points = Some(new_pts.clone());
        let Some(label_id) = label else { continue };
        let Some(&li) = map.by_id.get(&label_id) else {
            continue;
        };
        let (lw, lh) = (
            nodes[li].width.unwrap_or(0.0),
            nodes[li].height.unwrap_or(0.0),
        );
        if !(lw > 0.0 && lh > 0.0) {
            continue;
        }
        let mut best: Option<Pt> = None;
        let mut best_len = -1.0;
        for i in 0..new_pts.len() - 1 {
            let (a, b) = (new_pts[i], new_pts[i + 1]);
            let len = hypot(b.x - a.x, b.y - a.y);
            let fits =
                (same_y(a, b, EPS) && len >= lw + 2.0) || (same_x(a, b, EPS) && len >= lh + 2.0);
            if !fits {
                continue;
            }
            if len > best_len {
                best_len = len;
                best = Some(pt((a.x + b.x) / 2.0, (a.y + b.y) / 2.0));
            }
        }
        if let Some(b) = best {
            nodes[li].x = Some(b.x);
            nodes[li].y = Some(b.y);
        }
    }
}
