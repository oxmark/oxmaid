//! `postProcessSwimlaneLayout` (`postProcessing.ts`) and the direction
//! transforms (`direction/lrTransform.ts`).

use super::crossings::resolve_rendered_orthogonal_crossings;
use super::detour::simplify_detoured_edges;
use super::endpoints::{clip_edge_endpoints, prepare_edge_endpoints};
use super::geometry::{
    dedupe, orthogonal_segments, orthogonalize, overlap_length, simplify, Seg, EPS,
};
use super::jogs::{
    collapse_redundant_rectangular_doglegs, lift_obstacle_hugging_same_side_rails,
    shortcut_redundant_orthogonal_jogs, swap_destination_terminal_tails,
};
use super::labels::anchor_labels;
use super::nudge::nudge_shared_interior_subpaths;
use super::siblings::{port_swap_to_l_shape, straighten_collinear_sibling_detours};
use super::sugiyama::{flow_axis_stretch, js_max, js_min};
use super::terminal_align::align_terminal_legs_and_refresh;
use super::terminal_lanes::separate_shared_rendered_terminal_lanes;
use super::{js_sort, map_order, num_ord, Bounds, LNode, LaneModel, Layout};
use std::collections::HashSet;

const LANE_TITLE_BAND: f64 = 36.0;

fn bounds_for(children: &[&LNode]) -> Option<(f64, f64, f64, f64)> {
    let (mut x0, mut x1, mut y0, mut y1) = (
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
    );
    for c in children {
        let (Some(cx), Some(cy)) = (c.x, c.y) else {
            continue;
        };
        let w = c.width.unwrap_or(0.0);
        let h = c.height.unwrap_or(0.0);
        x0 = js_min(x0, cx - w / 2.0);
        x1 = js_max(x1, cx + w / 2.0);
        y0 = js_min(y0, cy - h / 2.0);
        y1 = js_max(y1, cy + h / 2.0);
    }
    if x0 == f64::INFINITY || y0 == f64::INFINITY {
        return None;
    }
    Some((x0, x1, y0, y1))
}

fn group_depth(layout: &Layout, i: usize) -> usize {
    let idx = layout.index();
    let mut seen = HashSet::new();
    seen.insert(layout.nodes[i].id.clone());
    let mut depth = 0;
    let mut parent = layout.nodes[i].parent_id.clone();
    while let Some(p) = parent {
        if seen.contains(&p) {
            break;
        }
        let Some(&k) = idx.get(&p) else { break };
        if !layout.nodes[k].is_group {
            break;
        }
        seen.insert(p);
        depth += 1;
        parent = layout.nodes[k].parent_id.clone();
    }
    depth
}

fn recompute_nested_group_bounds(layout: &mut Layout) {
    let mut groups: Vec<(usize, usize)> = (0..layout.nodes.len())
        .filter(|&i| layout.nodes[i].is_group && layout.nodes[i].parent_id.is_some())
        .map(|i| (i, group_depth(layout, i)))
        .collect();
    js_sort(&mut groups, |a, b| b.1.cmp(&a.1));
    for (gi, _) in groups {
        let id = layout.nodes[gi].id.clone();
        let children: Vec<&LNode> = layout
            .nodes
            .iter()
            .filter(|n| n.parent_id.as_deref() == Some(id.as_str()))
            .collect();
        if let Some((x0, x1, y0, y1)) = bounds_for(&children) {
            let g = &mut layout.nodes[gi];
            let pad = g.padding.unwrap_or(20.0);
            g.x = Some((x0 + x1) / 2.0);
            g.y = Some((y0 + y1) / 2.0);
            g.width = Some((x1 - x0).max(0.0) + pad);
            g.height = Some((y1 - y0).max(0.0) + pad);
        }
    }
}

fn mirror_axis(layout: &mut Layout, x_axis: bool) -> bool {
    let (mut min, mut max) = (f64::INFINITY, f64::NEG_INFINITY);
    for n in layout.nodes.iter().filter(|n| !n.is_group) {
        let v = if x_axis { n.x } else { n.y };
        if let Some(v) = v {
            min = js_min(min, v);
            max = js_max(max, v);
        }
    }
    if !min.is_finite() || !max.is_finite() {
        return false;
    }
    let m = |v: f64| min + max - v;
    for n in &mut layout.nodes {
        if x_axis {
            n.x = n.x.map(m);
        } else {
            n.y = n.y.map(m);
        }
        if let Some(r) = n.group_title_rect {
            n.group_title_rect = Some(if x_axis {
                Bounds {
                    left: m(r.right),
                    right: m(r.left),
                    ..r
                }
            } else {
                Bounds {
                    top: m(r.bottom),
                    bottom: m(r.top),
                    ..r
                }
            });
        }
    }
    for e in &mut layout.edges {
        for p in e.points.iter_mut().flatten() {
            if x_axis {
                p.x = m(p.x);
            } else {
                p.y = m(p.y);
            }
        }
    }
    true
}

fn apply_lr(layout: &mut Layout, direction: &str) -> bool {
    let (mut min_x, mut min_y) = (f64::INFINITY, f64::INFINITY);
    for n in layout.nodes.iter().filter(|n| !n.is_group) {
        let x0 = n.x.unwrap_or(0.0);
        let y0 = n.y.unwrap_or(0.0);
        if x0 < min_x {
            min_x = x0;
        }
        if y0 < min_y {
            min_y = y0;
        }
    }
    if !min_x.is_finite() || !min_y.is_finite() {
        return false;
    }
    let stretch = flow_axis_stretch(layout.nodes.iter().filter(|n| !n.is_group));
    for n in layout.nodes.iter_mut().filter(|n| !n.is_group) {
        let x0 = n.x.unwrap_or(0.0);
        let y0 = n.y.unwrap_or(0.0);
        n.x = Some((y0 - min_y) * stretch + LANE_TITLE_BAND);
        n.y = Some(x0 - min_x);
    }
    for e in &mut layout.edges {
        for p in e.points.iter_mut().flatten() {
            let (x0, y0) = (p.x, p.y);
            p.x = (y0 - min_y) * stretch + LANE_TITLE_BAND;
            p.y = x0 - min_x;
        }
    }
    recompute_nested_group_bounds(layout);
    let model = LaneModel::new(&layout.nodes);
    let lanes: Vec<usize> = (0..layout.nodes.len())
        .filter(|&i| model.is_lane(&layout.nodes[i].id))
        .collect();
    if lanes.is_empty() {
        if direction == "RL" {
            mirror_axis(layout, true);
        }
        return true;
    }
    let mut max_pad: f64 = 0.0;
    for &l in &lanes {
        let pad = layout.nodes[l].padding.unwrap_or(0.0);
        if pad > max_pad {
            max_pad = pad;
        }
    }
    // (lane, contentTop, contentBottom, centerY)
    let mut lane_bounds: Vec<(usize, f64, f64, f64)> = Vec::new();
    let (mut gx0, mut gx1) = (f64::INFINITY, f64::NEG_INFINITY);
    for &l in &lanes {
        let lane_id = layout.nodes[l].id.clone();
        let children: Vec<&LNode> = layout
            .nodes
            .iter()
            .filter(|n| !model.is_lane(&n.id))
            .filter(|n| model.lane_id_of(&n.id).as_deref() == Some(lane_id.as_str()))
            .collect();
        let Some((x0, x1, y0, y1)) = bounds_for(&children) else {
            continue;
        };
        gx0 = js_min(gx0, x0);
        gx1 = js_max(gx1, x1);
        lane_bounds.push((l, y0, y1, (y0 + y1) / 2.0));
    }
    if gx0 == f64::INFINITY || gx1 == f64::NEG_INFINITY {
        return true;
    }
    let full = (gx1 - gx0).max(0.0);
    let hmargin = max_pad.max(10.0);
    let body_w = full + 2.0 * hmargin;
    let lane_w = LANE_TITLE_BAND + body_w;
    let body_center = (gx0 + gx1) / 2.0;
    let body_left = body_center - body_w / 2.0;
    let lane_left = body_left - LANE_TITLE_BAND;
    let center_x = lane_left + lane_w / 2.0;
    let vmargin = max_pad.max(LANE_TITLE_BAND);
    js_sort(&mut lane_bounds, |a, b| num_ord(a.3 - b.3));
    let n = lane_bounds.len();
    for i in 0..n {
        let curr = lane_bounds[i];
        let top = if i == 0 {
            curr.1 - vmargin
        } else {
            (lane_bounds[i - 1].2 + curr.1) / 2.0
        };
        let bottom = if i == n - 1 {
            curr.2 + vmargin
        } else {
            (curr.2 + lane_bounds[i + 1].1) / 2.0
        };
        let lane = &mut layout.nodes[curr.0];
        lane.x = Some(center_x);
        lane.y = Some((top + bottom) / 2.0);
        lane.width = Some(lane_w);
        lane.height = Some((bottom - top).max(0.0));
        lane.swimlane_content_top = Some(curr.1);
        lane.group_title_rect = Some(Bounds {
            left: lane_left,
            right: lane_left + LANE_TITLE_BAND,
            top,
            bottom,
        });
    }
    if direction == "RL" {
        mirror_axis(layout, true);
    }
    true
}

pub(super) fn post_process(layout: &mut Layout, direction: &str) {
    if std::env::var_os("OXMAID_LANES_TRACE").is_some() {
        let nodes: Vec<String> = layout
            .nodes
            .iter()
            .map(|n| {
                format!(
                    "[{:?},{:?},{:?},{:?},{:?}]",
                    n.id, n.x, n.y, n.width, n.height
                )
            })
            .collect();
        eprintln!("PRE[{}]", nodes.join(","));
    }
    let has_content = layout.nodes.iter().any(|n| !n.is_group);
    if (direction == "LR" || direction == "RL") && has_content && !apply_lr(layout, direction) {
        return;
    }
    if direction == "BT" && has_content && !mirror_axis(layout, false) {
        return;
    }
    for e in &mut layout.edges {
        if e.is_layout_only {
            continue;
        }
        if let Some(p) = &e.points {
            if p.len() >= 2 {
                e.points = Some(simplify(&orthogonalize(p)));
            }
        }
    }
    trace(layout, "init");
    simplify_detoured_edges(layout);
    trace(layout, "simplifyDetouredEdges");
    straighten_collinear_sibling_detours(layout);
    trace(layout, "straightenCollinearSiblingDetours");
    port_swap_to_l_shape(layout);
    trace(layout, "portSwapToLShape");
    anchor_labels(layout);
    trace(layout, "anchorLabelsToPolyline");
    clip_edge_endpoints(layout);
    trace(layout, "clipEdgeEndpointsToNodeBoundaries");
    // collapseShortTerminalStub
    trace(layout, "collapseShortTerminalStub");
    nudge_shared_interior_subpaths(layout);
    trace(layout, "nudgeSharedInteriorSubpaths");
    separate_shared_rendered_terminal_lanes(layout);
    trace(layout, "separateSharedRenderedTerminalLanes");
    collapse_redundant_rectangular_doglegs(layout);
    trace(layout, "collapseRedundantRectangularDoglegs");
    lift_obstacle_hugging_same_side_rails(layout);
    trace(layout, "liftObstacleHuggingSameSideRails");
    swap_destination_terminal_tails(layout);
    trace(layout, "swapDestinationTerminalTailsToReduceCrossings");
    finalize_rendered_edges(layout);
    nudge_shared_interior_subpaths(layout);
    trace(layout, "nudgeSharedInteriorSubpaths");
    finalize_rendered_edges(layout);
    align_terminal_legs_and_refresh(layout);
    trace(layout, "alignTerminalLegsAndRefresh");
    for _ in 0..2 {
        lift_top_lane_title_bands(layout, direction);
        trace(layout, "liftTopLaneTitleBandsAboveRails");
        shift_left_lane_title_bands(layout, direction);
        trace(layout, "shiftLeftLaneTitleBandsLeftOfRails");
    }
}

/// `finalizeRenderedEdges`.
fn finalize_rendered_edges(layout: &mut Layout) {
    resolve_rendered_orthogonal_crossings(layout);
    trace(layout, "resolveRenderedOrthogonalCrossings");
    separate_shared_rendered_terminal_lanes(layout);
    trace(layout, "separateSharedRenderedTerminalLanes");
    // reassignCrossingExternalRailChannels
    trace(layout, "reassignCrossingExternalRailChannels");
    shortcut_redundant_orthogonal_jogs(layout);
    trace(layout, "shortcutRedundantOrthogonalJogs");
    anchor_labels(layout);
    trace(layout, "anchorLabelsToPolyline");
    prepare_edge_endpoints(layout);
    trace(layout, "prepareEdgeEndpointsForRenderer");
    lift_obstacle_hugging_same_side_rails(layout);
    trace(layout, "liftObstacleHuggingSameSideRails");
    anchor_labels(layout);
    trace(layout, "anchorLabelsToPolyline");
    prepare_edge_endpoints(layout);
    trace(layout, "prepareEdgeEndpointsForRenderer");
}

/// Debugging aid: with `OXMAID_LANES_TRACE` set, the visible edges' points
/// after a pass, as one JSON line on stderr.
fn trace(layout: &Layout, name: &str) {
    if std::env::var_os("OXMAID_LANES_TRACE").is_none() {
        return;
    }
    let mut out = format!("[\"{name}\",[");
    for (k, e) in layout
        .edges
        .iter()
        .filter(|e| !e.is_layout_only)
        .enumerate()
    {
        if k > 0 {
            out.push(',');
        }
        out.push('[');
        for (j, p) in e.points.iter().flatten().enumerate() {
            if j > 0 {
                out.push(',');
            }
            out.push_str(&format!("[{:?},{:?}]", p.x, p.y));
        }
        out.push(']');
    }
    out.push_str("]]");
    eprintln!("{out}");
}

/// A lane's title band, when it is a valid box.
fn lane_title(model: &LaneModel, n: &LNode, horizontal_band: bool) -> Option<Bounds> {
    if !model.is_lane(&n.id) {
        return None;
    }
    let r = n.group_title_rect?;
    let finite = [r.left, r.right, r.top, r.bottom]
        .iter()
        .all(|v| v.is_finite());
    if !finite || r.right <= r.left || r.bottom <= r.top {
        return None;
    }
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    let size = if horizontal_band { n.height } else { n.width };
    let pos = if horizontal_band { n.y } else { n.x };
    if !pos.is_some_and(f64::is_finite) || !size.is_some_and(|s| s.is_finite() && s > 0.0) {
        return None;
    }
    let ok = if horizontal_band {
        h > 0.0 && w >= h
    } else {
        w > 0.0 && h >= w
    };
    ok.then_some(r)
}

/// The visible links' orthogonal segments.
fn visible_segments(layout: &Layout) -> Vec<Seg> {
    layout
        .edges
        .iter()
        .filter(|e| !e.is_layout_only)
        .flat_map(|e| orthogonal_segments(&dedupe(e.points.as_deref().unwrap_or(&[]), EPS), EPS))
        .collect()
}

fn crosses_band_horizontally(s: &Seg, r: &Bounds) -> bool {
    s.horizontal
        && s.a.y >= r.top - EPS
        && s.a.y <= r.bottom + EPS
        && overlap_length(s.a.x, s.b.x, r.left, r.right) >= 8.0
}

/// `liftTopLaneTitleBandsAboveRails`.
fn lift_top_lane_title_bands(layout: &mut Layout, direction: &str) {
    if matches!(direction, "LR" | "RL" | "BT") {
        return;
    }
    let model = LaneModel::new(&layout.nodes);
    let lanes: Vec<(usize, Bounds)> = map_order(layout)
        .into_iter()
        .filter_map(|i| lane_title(&model, &layout.nodes[i], true).map(|r| (i, r)))
        .collect();
    if lanes.is_empty() {
        return;
    }
    let mut delta: f64 = 0.0;
    for s in visible_segments(layout) {
        for (_, r) in &lanes {
            if crosses_band_horizontally(&s, r) {
                delta = delta.max(r.bottom - s.a.y + 4.0);
            }
        }
    }
    if delta <= EPS {
        return;
    }
    for (i, r) in lanes {
        let n = &mut layout.nodes[i];
        let (Some(y), Some(h)) = (n.y, n.height) else {
            continue;
        };
        n.y = Some(y - delta / 2.0);
        n.height = Some(h + delta);
        n.group_title_rect = Some(Bounds {
            top: r.top - delta,
            bottom: r.bottom - delta,
            ..r
        });
    }
}

/// `shiftLeftLaneTitleBandsLeftOfRails`.
fn shift_left_lane_title_bands(layout: &mut Layout, direction: &str) {
    if direction != "LR" {
        return;
    }
    let model = LaneModel::new(&layout.nodes);
    let lanes: Vec<(usize, Bounds)> = map_order(layout)
        .into_iter()
        .filter_map(|i| lane_title(&model, &layout.nodes[i], false).map(|r| (i, r)))
        .collect();
    if lanes.is_empty() {
        return;
    }
    let mut delta: f64 = 0.0;
    for s in visible_segments(layout) {
        for (_, r) in &lanes {
            let vertical = s.vertical
                && s.a.x >= r.left - EPS
                && s.a.x <= r.right + EPS
                && overlap_length(s.a.y, s.b.y, r.top, r.bottom) >= 8.0;
            if vertical {
                delta = delta.max(r.right - s.a.x + 4.0);
            } else if crosses_band_horizontally(&s, r) {
                delta = delta.max(r.right - s.a.x.min(s.b.x) + 4.0);
            }
        }
    }
    if delta <= EPS {
        return;
    }
    for (i, r) in lanes {
        let n = &mut layout.nodes[i];
        let (Some(x), Some(w)) = (n.x, n.width) else {
            continue;
        };
        n.x = Some(x - delta / 2.0);
        n.width = Some(w + delta);
        n.group_title_rect = Some(Bounds {
            left: r.left - delta,
            right: r.right - delta,
            ..r
        });
    }
}
