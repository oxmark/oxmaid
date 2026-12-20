//! `direction/lrTransform.ts`: turning a top-to-bottom layout into a bottom-to-top or
//! sideways one, and the sizes those turns use.

use crate::grid::hash::{HashMap, HashSet};

use super::super::helpers::{apply_nested_group_bounds, top_lane_title_band_height, Bounds};
use super::super::lanes::LaneModel;
use super::super::{jmax, jmin, js_sort, ord, Axis, Data, Node, Rect};
use crate::v13::core::layout::types::Dir;

fn group_depth(group: &Node, by_id: &HashMap<&str, usize>, nodes: &[Node]) -> f64 {
    let mut seen: HashSet<&str> = HashSet::default();
    seen.insert(group.id.as_str());
    let mut depth = 0.0;
    let mut parent = group.parent();
    while let Some(p) = parent.filter(|p| !p.is_empty() && !seen.contains(p)) {
        let Some(&pi) = by_id.get(p) else { break };
        let pn = &nodes[pi];
        if !pn.is_group {
            break;
        }
        seen.insert(p);
        depth += 1.0;
        parent = pn.parent();
    }
    depth
}

/// `boundsForChildren`.
pub(crate) fn bounds_for_children<'a>(
    children: impl IntoIterator<Item = &'a Node>,
) -> Option<Bounds> {
    let mut b = Bounds {
        min_x: f64::INFINITY,
        max_x: f64::NEG_INFINITY,
        min_y: f64::INFINITY,
        max_y: f64::NEG_INFINITY,
    };
    for c in children {
        let (Some(cx), Some(cy)) = (c.x, c.y) else {
            continue;
        };
        let w = c.width.unwrap_or(0.0);
        let h = c.height.unwrap_or(0.0);
        b.min_x = jmin(b.min_x, cx - w / 2.0);
        b.max_x = jmax(b.max_x, cx + w / 2.0);
        b.min_y = jmin(b.min_y, cy - h / 2.0);
        b.max_y = jmax(b.max_y, cy + h / 2.0);
    }
    if b.min_x == f64::INFINITY || b.min_y == f64::INFINITY {
        None
    } else {
        Some(b)
    }
}

/// `recomputeNestedGroupBounds`: nested groups around their children again, deepest first.
pub(crate) fn recompute_nested_group_bounds(nodes: &mut [Node]) {
    let mut by_id: HashMap<&str, usize> =
        HashMap::with_capacity_and_hasher(nodes.len(), Default::default());
    for (i, n) in nodes.iter().enumerate() {
        by_id.insert(n.id.as_str(), i);
    }
    let mut groups: Vec<(usize, f64)> = nodes
        .iter()
        .enumerate()
        .filter(|(_, n)| n.is_group && n.parent().is_some_and(|p| !p.is_empty()))
        .map(|(i, n)| (i, group_depth(n, &by_id, nodes)))
        .collect();
    js_sort(&mut groups, |a, b| ord(b.1 - a.1));
    let mut children: HashMap<String, Vec<usize>> = HashMap::default();
    for (i, n) in nodes.iter().enumerate() {
        if let Some(p) = n.parent() {
            children.entry(p.to_string()).or_default().push(i);
        }
    }
    for (gi, _) in groups {
        let kids = children
            .get(nodes[gi].id.as_str())
            .map_or(&[][..], |k| k.as_slice());
        if let Some(b) = bounds_for_children(kids.iter().map(|&k| &nodes[k])) {
            apply_nested_group_bounds(&mut nodes[gi], b, false);
        }
    }
}

fn mirror_axis(layout: &mut Data, axis: Axis) -> bool {
    let mut min = f64::INFINITY;
    let mut max = f64::NEG_INFINITY;
    for n in layout.nodes.iter().filter(|n| !n.is_group) {
        if let Some(v) = n.at(axis) {
            min = jmin(min, v);
            max = jmax(max, v);
        }
    }
    if !min.is_finite() || !max.is_finite() {
        return false;
    }
    let mirror = |v: f64| min + max - v;
    for n in layout.nodes.iter_mut() {
        if let Some(v) = n.at(axis) {
            n.set_at(axis, Some(mirror(v)));
        }
        if let Some(r) = n.group_title_rect {
            let mut next = r;
            next.set_lo(axis, mirror(r.hi(axis)));
            next.set_hi(axis, mirror(r.lo(axis)));
            n.group_title_rect = Some(next);
        }
    }
    for e in layout.edges.iter_mut() {
        for p in e.points.iter_mut().flatten() {
            p.set(axis, mirror(p.get(axis)));
        }
    }
    true
}

/// `applyBtDirectionTransform`.
pub(crate) fn apply_bt_direction_transform(layout: &mut Data) -> bool {
    if !layout.nodes.iter().any(|n| !n.is_group) {
        return true;
    }
    if !mirror_axis(layout, Axis::Y) {
        return false;
    }
    recompute_nested_group_bounds(&mut layout.nodes);
    for n in layout.nodes.iter_mut() {
        if let (Some(r), Some(y), Some(h)) = (n.group_title_rect, n.y, n.height) {
            let top = y - h / 2.0;
            n.group_title_rect = Some(Rect {
                top,
                bottom: top + (r.bottom - r.top),
                ..r
            });
        }
    }
    true
}

/// `flowAxisStretch`: how much wider than tall the nodes are on average (at least 1).
pub(crate) fn flow_axis_stretch<'a>(nodes: impl IntoIterator<Item = &'a Node>) -> f64 {
    let mut count = 0usize;
    let mut total_w = 0.0;
    let mut total_h = 0.0;
    for n in nodes {
        if n.is_group || n.is_edge_label {
            continue;
        }
        count += 1;
        total_w += n.width.unwrap_or(0.0);
        total_h += n.height.unwrap_or(0.0);
    }
    if count == 0 {
        return 1.0;
    }
    let avg_w = total_w / count as f64;
    let avg_h = total_h / count as f64;
    if avg_h > 0.0 {
        jmax(1.0, avg_w / avg_h)
    } else {
        1.0
    }
}

const LANE_TITLE_BAND: f64 = 36.0;
const LANE_TITLE_SPARE: f64 = 15.0;

/// `leftTitleBandWidth`: the band sideways lanes keep for their titles.
pub(crate) fn left_title_band_width<'a>(lanes: impl IntoIterator<Item = &'a Node>) -> f64 {
    let mut band = LANE_TITLE_BAND;
    for lane in lanes {
        if lane.title_size.is_some() {
            band = jmax(band, top_lane_title_band_height(lane) + LANE_TITLE_SPARE);
        }
    }
    band
}

fn rotate_content(layout: &mut Data, band: f64) -> bool {
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    for n in layout.nodes.iter().filter(|n| !n.is_group) {
        if let (Some(x), Some(y)) = (n.x, n.y) {
            min_x = jmin(min_x, x);
            min_y = jmin(min_y, y);
        }
    }
    if !min_x.is_finite() || !min_y.is_finite() {
        return false;
    }
    let scale = flow_axis_stretch(layout.nodes.iter());
    for n in layout.nodes.iter_mut().filter(|n| !n.is_group) {
        if let (Some(x0), Some(y0)) = (n.x, n.y) {
            n.x = Some((y0 - min_y) * scale + band);
            n.y = Some(x0 - min_x);
        }
    }
    for e in layout.edges.iter_mut() {
        for p in e.points.iter_mut().flatten() {
            let (x0, y0) = (p.x, p.y);
            p.x = (y0 - min_y) * scale + band;
            p.y = x0 - min_x;
        }
    }
    true
}

/// `applyLrDirectionTransform`.
pub(crate) fn apply_lr_direction_transform(layout: &mut Data, direction: Dir) -> bool {
    let model = LaneModel::new(&layout.nodes);
    let lane_nodes: Vec<usize> = (0..layout.nodes.len())
        .filter(|&i| model.is_lane(&layout.nodes[i].id))
        .collect();
    let band = left_title_band_width(lane_nodes.iter().map(|&i| &layout.nodes[i]));
    if !rotate_content(layout, band) {
        return false;
    }
    if direction == Dir::RL {
        mirror_axis(layout, Axis::X);
    }
    recompute_nested_group_bounds(&mut layout.nodes);
    if lane_nodes.is_empty() {
        return true;
    }
    let mut children: HashMap<&str, Vec<usize>> = HashMap::default();
    for (i, n) in layout.nodes.iter().enumerate() {
        if model.is_lane(&n.id) {
            continue;
        }
        if let Some(lane) = model.lane_id_of(&n.id).filter(|l| !l.is_empty()) {
            children.entry(lane).or_default().push(i);
        }
    }
    let mut max_pad: f64 = 0.0;
    for &l in &lane_nodes {
        let pad = layout.nodes[l].padding.unwrap_or(0.0);
        if pad > max_pad {
            max_pad = pad;
        }
    }
    struct LaneBounds {
        lane: usize,
        top: f64,
        bottom: f64,
        centre: f64,
    }
    let mut bounds: Vec<LaneBounds> = Vec::new();
    let mut gmin = f64::INFINITY;
    let mut gmax = f64::NEG_INFINITY;
    for &l in &lane_nodes {
        let kids = children
            .get(layout.nodes[l].id.as_str())
            .map_or(&[][..], |k| k.as_slice());
        let Some(b) = bounds_for_children(kids.iter().map(|&k| &layout.nodes[k])) else {
            continue;
        };
        gmin = jmin(gmin, b.min_x);
        gmax = jmax(gmax, b.max_x);
        bounds.push(LaneBounds {
            lane: l,
            top: b.min_y,
            bottom: b.max_y,
            centre: (b.min_y + b.max_y) / 2.0,
        });
    }
    if gmin == f64::INFINITY || gmax == f64::NEG_INFINITY {
        return true;
    }
    let content_w = jmax(0.0, gmax - gmin);
    let h_margin = jmax(max_pad, 10.0);
    let body_w = content_w + 2.0 * h_margin;
    let lane_w = band + body_w;
    let body_centre = (gmin + gmax) / 2.0;
    let lane_left = body_centre - body_w / 2.0 - band;
    let v_margin = jmax(max_pad, band);
    js_sort(&mut bounds, |a, b| ord(a.centre - b.centre));
    let centre_x = lane_left + lane_w / 2.0;
    for i in 0..bounds.len() {
        let cur = &bounds[i];
        let top = if i > 0 {
            (bounds[i - 1].bottom + cur.top) / 2.0
        } else {
            cur.top - v_margin
        };
        let bottom = if i + 1 < bounds.len() {
            (cur.bottom + bounds[i + 1].top) / 2.0
        } else {
            cur.bottom + v_margin
        };
        let lane = &mut layout.nodes[cur.lane];
        lane.x = Some(centre_x);
        lane.y = Some((top + bottom) / 2.0);
        lane.width = Some(lane_w);
        lane.height = Some(jmax(0.0, bottom - top));
        lane.swimlane_content_top = Some(cur.top);
        lane.group_title_rect = Some(Rect {
            left: lane_left,
            right: lane_left + band,
            top,
            bottom,
        });
    }
    true
}
