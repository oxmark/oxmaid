//! `liftTopLaneTitleBandsAboveRails` and `shiftLeftLaneTitleBandsLeftOfRails`
//! (`direction/materializedGeometry.ts`).

use super::super::super::lanes::LaneModel;
use super::super::super::{jmin, Edge, Node, Rect};
use super::super::geometry::{dedupe, overlap_length, Seg, EPS};
use super::super::label_anchoring::NodeMap;
use super::{segs, EPS_LOCAL, MIN_SHARED};
use crate::v13::core::layout::types::Dir;

const LANE_TITLE_CLEARANCE: f64 = 4.0;

fn valid_title_rect(node: &Node) -> Option<Rect> {
    let r = node.group_title_rect?;
    let finite =
        r.left.is_finite() && r.right.is_finite() && r.top.is_finite() && r.bottom.is_finite();
    (finite && r.right > r.left && r.bottom > r.top).then_some(r)
}

fn valid_lane_size(pos: Option<f64>, extent: Option<f64>) -> bool {
    matches!((pos, extent), (Some(p), Some(e)) if p.is_finite() && e.is_finite() && e > 0.0)
}

fn valid_lane_title(node: &Node, is_left: bool) -> Option<Rect> {
    let r = valid_title_rect(node)?;
    let ok = if is_left {
        valid_lane_size(node.x, node.width)
    } else {
        valid_lane_size(node.y, node.height)
    };
    if !ok {
        return None;
    }
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    let (cross, primary) = if is_left { (w, h) } else { (h, w) };
    (cross > 0.0 && primary >= cross).then_some(r)
}

/// `collectLaneTitles`: (node index, title box).
fn collect_lane_titles(
    nodes: &[Node],
    map: &NodeMap,
    layout_direction: Dir,
    is_left: bool,
) -> Vec<(usize, Rect)> {
    let values = map.values(nodes);
    let lanes = LaneModel::new(&values);
    let mut out = Vec::new();
    for &i in &map.order {
        let node = &nodes[i];
        if !lanes.is_lane(&node.id) {
            continue;
        }
        let horizontal = matches!(
            node.direction.unwrap_or(layout_direction),
            Dir::LR | Dir::RL
        );
        if horizontal != is_left {
            continue;
        }
        if let Some(r) = valid_lane_title(node, is_left) {
            out.push((i, r));
        }
    }
    out
}

fn horizontal_hits_title(s: &Seg, r: &Rect) -> bool {
    if !s.horizontal {
        return false;
    }
    let y = s.a.y;
    if y < r.top - EPS_LOCAL || y > r.bottom + EPS_LOCAL {
        return false;
    }
    overlap_length(s.a.x, s.b.x, r.left, r.right) >= MIN_SHARED
}

fn vertical_hits_title(s: &Seg, r: &Rect) -> bool {
    if !s.vertical {
        return false;
    }
    let x = s.a.x;
    if x < r.left - EPS_LOCAL || x > r.right + EPS_LOCAL {
        return false;
    }
    overlap_length(s.a.y, s.b.y, r.top, r.bottom) >= MIN_SHARED
}

fn max_title_band_shift(
    edges: &[Edge],
    lanes: &[(usize, Rect)],
    shift_for: impl Fn(&Seg, &Rect) -> f64,
) -> f64 {
    let mut max = 0.0;
    for e in edges {
        if e.is_layout_only {
            continue;
        }
        for s in segs(&dedupe(e.pts(), EPS)) {
            for (_, r) in lanes {
                let d = shift_for(&s, r);
                if d > max {
                    max = d;
                }
            }
        }
    }
    max
}

/// `liftTopLaneTitleBandsAboveRails`.
pub(crate) fn lift_top_lane_title_bands_above_rails(
    edges: &[Edge],
    nodes: &mut [Node],
    map: &NodeMap,
    dir: Dir,
) {
    let lanes = collect_lane_titles(nodes, map, dir, false);
    if lanes.is_empty() {
        return;
    }
    let delta = max_title_band_shift(edges, &lanes, |s, r| {
        if horizontal_hits_title(s, r) {
            r.bottom - s.a.y + LANE_TITLE_CLEARANCE
        } else {
            0.0
        }
    });
    if delta <= EPS_LOCAL {
        return;
    }
    for (i, r) in lanes {
        let n = &mut nodes[i];
        let (Some(y), Some(h)) = (n.y, n.height) else {
            continue;
        };
        n.y = Some(y - delta / 2.0);
        n.height = Some(h + delta);
        n.group_title_rect = Some(Rect {
            top: r.top - delta,
            bottom: r.bottom - delta,
            ..r
        });
    }
}

fn left_title_shift_for(s: &Seg, r: &Rect) -> f64 {
    if vertical_hits_title(s, r) {
        return r.right - s.a.x + LANE_TITLE_CLEARANCE;
    }
    if horizontal_hits_title(s, r) {
        return r.right - jmin(s.a.x, s.b.x) + LANE_TITLE_CLEARANCE;
    }
    0.0
}

/// `shiftLeftLaneTitleBandsLeftOfRails`.
pub(crate) fn shift_left_lane_title_bands_left_of_rails(
    edges: &[Edge],
    nodes: &mut [Node],
    map: &NodeMap,
    dir: Dir,
) {
    let lanes = collect_lane_titles(nodes, map, dir, true);
    if lanes.is_empty() {
        return;
    }
    let delta = max_title_band_shift(edges, &lanes, left_title_shift_for);
    if delta <= EPS_LOCAL {
        return;
    }
    for (i, r) in lanes {
        let n = &mut nodes[i];
        let (Some(x), Some(w)) = (n.x, n.width) else {
            continue;
        };
        n.x = Some(x - delta / 2.0);
        n.width = Some(w + delta);
        n.group_title_rect = Some(Rect {
            left: r.left - delta,
            right: r.right - delta,
            ..r
        });
    }
}
