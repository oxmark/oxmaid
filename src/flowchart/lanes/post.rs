//! `postProcessSwimlaneLayout` (`postProcessing.ts`) and the direction
//! transforms (`direction/lrTransform.ts`).

use super::crossings::resolve_rendered_orthogonal_crossings;
use super::detour::simplify_detoured_edges;
use super::endpoints::{clip_edge_endpoints, prepare_edge_endpoints};
use super::geometry::{orthogonalize, simplify};
use super::jogs::shortcut_redundant_orthogonal_jogs;
use super::labels::anchor_labels;
use super::siblings::{port_swap_to_l_shape, straighten_collinear_sibling_detours};
use super::sugiyama::{flow_axis_stretch, js_max, js_min};
use super::terminal_lanes::separate_shared_rendered_terminal_lanes;
use super::{js_sort, num_ord, Bounds, LNode, LaneModel, Layout};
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
    // nudgeSharedInteriorSubpaths
    trace(layout, "nudgeSharedInteriorSubpaths");
    separate_shared_rendered_terminal_lanes(layout);
    trace(layout, "separateSharedRenderedTerminalLanes");
    // collapseRedundantRectangularDoglegs
    trace(layout, "collapseRedundantRectangularDoglegs");
    // liftObstacleHuggingSameSideRails
    trace(layout, "liftObstacleHuggingSameSideRails");
    // swapDestinationTerminalTailsToReduceCrossings
    trace(layout, "swapDestinationTerminalTailsToReduceCrossings");
    finalize_rendered_edges(layout);
    // nudgeSharedInteriorSubpaths
    trace(layout, "nudgeSharedInteriorSubpaths");
    finalize_rendered_edges(layout);
    // alignTerminalLegsAndRefresh
    trace(layout, "alignTerminalLegsAndRefresh");
    for _ in 0..2 {
        // liftTopLaneTitleBandsAboveRails
        trace(layout, "liftTopLaneTitleBandsAboveRails");
        // shiftLeftLaneTitleBandsLeftOfRails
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
    // liftObstacleHuggingSameSideRails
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
