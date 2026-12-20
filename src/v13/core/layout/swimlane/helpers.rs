//! `helpers.ts`: lane sizes and gaps, the default lane, nested group boxes, and writing the
//! phases' coordinates back onto the nodes.

use crate::grid::hash::HashMap;
use crate::grid::hash::HashSet;

use super::graph::{Coords, GNode, Graph};
use super::lanes::LaneModel;
use super::{jmax, jmin, js_sort, ord, Data, Node, Rect};
use crate::v13::core::layout::types::Dir;

pub(crate) const DEFAULT_SWIMLANE_ID: &str = "__swimlane_default__";
const TOP_LANE_TITLE_BAND_HEIGHT: f64 = 21.0;
const MIN_TOP_LANE_HORIZONTAL_PADDING: f64 = 20.0;
const MIN_HEADER_MARGIN: f64 = 36.0;
const DEFAULT_GROUP_PADDING: f64 = 20.0;
const NESTED_TITLE_GAP: f64 = 8.0;

pub(crate) fn top_lane_title_band_height(lane: &Node) -> f64 {
    jmax(
        TOP_LANE_TITLE_BAND_HEIGHT,
        lane.title_size.map_or(0.0, |t| t.height),
    )
}

pub(crate) fn top_lane_horizontal_padding(lane: &Node) -> f64 {
    jmax(
        lane.padding.unwrap_or(MIN_TOP_LANE_HORIZONTAL_PADDING),
        MIN_TOP_LANE_HORIZONTAL_PADDING,
    )
}

fn nested_side_inset(group: &Node) -> f64 {
    match group.padding_box {
        Some(b) => jmax(b.left, b.right),
        None => group.padding.unwrap_or(DEFAULT_GROUP_PADDING) / 2.0,
    }
}

fn inset_to_lane(
    group: &Node,
    by_id: &HashMap<&str, &Node>,
    lanes: &LaneModel,
    inset_of: &dyn Fn(&Node) -> f64,
) -> Option<f64> {
    let mut seen: HashSet<&str> = HashSet::default();
    let mut inset = 0.0;
    let mut current = Some(group);
    while let Some(c) = current {
        if lanes.is_lane(&c.id) {
            return Some(inset);
        }
        if !seen.insert(c.id.as_str()) {
            return None;
        }
        inset += inset_of(c);
        current = c.parent().and_then(|p| by_id.get(p).copied());
    }
    None
}

fn deepest_nested_inset(nodes: &[Node], lanes: &LaneModel, inset_of: &dyn Fn(&Node) -> f64) -> f64 {
    let mut by_id: HashMap<&str, &Node> =
        HashMap::with_capacity_and_hasher(nodes.len(), Default::default());
    for n in nodes {
        by_id.insert(n.id.as_str(), n);
    }
    let mut best = 0.0;
    for g in nodes.iter().filter(|n| n.is_group && !lanes.is_lane(&n.id)) {
        best = jmax(
            best,
            inset_to_lane(g, &by_id, lanes, inset_of).unwrap_or(0.0),
        );
    }
    best
}

/// `topLaneGap`: the gap between lanes side by side across the flow.
pub(crate) fn top_lane_gap(nodes: &[Node], node_spacing: f64) -> f64 {
    let model = LaneModel::new(nodes);
    let mut pad = 0.0;
    for n in nodes.iter().filter(|n| n.is_group && model.is_lane(&n.id)) {
        pad = jmax(pad, top_lane_horizontal_padding(n));
    }
    let reach = pad + deepest_nested_inset(nodes, &model, &nested_side_inset);
    jmax(2.0 * node_spacing, 2.0 * reach)
}

/// `sideLaneGap`: the gap between lanes stacked across a sideways flow.
pub(crate) fn side_lane_gap(nodes: &[Node], node_spacing: f64) -> f64 {
    let model = LaneModel::new(nodes);
    let up = deepest_nested_inset(nodes, &model, &nested_title_band);
    let down = deepest_nested_inset(nodes, &model, &|g: &Node| {
        g.padding_box.map_or(0.0, |b| b.bottom)
    });
    jmax(2.0 * node_spacing, up + down)
}

fn assign_top_lane_title_rect(lane: &mut Node) {
    let (Some(x), Some(y), Some(width), Some(height), Some(content_top)) = (
        lane.x,
        lane.y,
        lane.width,
        lane.height,
        lane.swimlane_content_top,
    ) else {
        lane.group_title_rect = None;
        return;
    };
    if !x.is_finite()
        || !y.is_finite()
        || !width.is_finite()
        || !height.is_finite()
        || !content_top.is_finite()
        || width <= 0.0
        || height <= 0.0
    {
        lane.group_title_rect = None;
        return;
    }
    let top = y - height / 2.0;
    let header_bottom = jmin(content_top, y + height / 2.0);
    let title_height = jmin(
        top_lane_title_band_height(lane),
        jmax(0.0, header_bottom - top),
    );
    let bottom = top + title_height;
    if bottom <= top {
        lane.group_title_rect = None;
        return;
    }
    lane.group_title_rect = Some(Rect {
        left: x - width / 2.0,
        right: x + width / 2.0,
        top,
        bottom,
    });
}

/// `prepareLayoutForSwimlanes`: marks the lanes, and puts the nodes in no group into the
/// default lane.
pub(crate) fn prepare_layout_for_swimlanes(layout: &mut Data) {
    let direction = layout.direction;
    let model = LaneModel::new(&layout.nodes);
    for node in layout.nodes.iter_mut() {
        if model.is_lane(&node.id) {
            node.shape = Some("swimlane".into());
            node.direction = Some(direction);
        }
    }
    let loose: Vec<usize> = (0..layout.nodes.len())
        .filter(|&i| {
            let n = &layout.nodes[i];
            !n.is_group && n.parent_id.as_deref().is_none_or(str::is_empty)
        })
        .collect();
    if loose.is_empty() {
        return;
    }
    match layout
        .nodes
        .iter()
        .position(|n| n.id == DEFAULT_SWIMLANE_ID)
    {
        None => layout.nodes.push(Node {
            id: DEFAULT_SWIMLANE_ID.into(),
            is_group: true,
            shape: Some("swimlane".into()),
            padding: Some(20.0),
            direction: Some(direction),
            ..Node::default()
        }),
        Some(i) => {
            let lane = &mut layout.nodes[i];
            if lane.is_group {
                lane.shape = Some("swimlane".into());
                lane.direction = Some(direction);
            }
        }
    }
    for i in loose {
        layout.nodes[i].parent_id = Some(DEFAULT_SWIMLANE_ID.into());
    }
}

/// `nestedTitleRoom`: the band a nested group's title takes above its content.
pub(crate) fn nested_title_room(group: &Node) -> f64 {
    match group.title_size {
        Some(t) if t.height != 0.0 && !t.height.is_nan() => t.height + NESTED_TITLE_GAP,
        _ => 0.0,
    }
}

pub(crate) fn nested_title_band(group: &Node) -> f64 {
    group.padding_box.map_or(0.0, |b| b.top) + nested_title_room(group)
}

/// Content bounds (`{ minX, maxX, minY, maxY }`).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Bounds {
    pub min_x: f64,
    pub max_x: f64,
    pub min_y: f64,
    pub max_y: f64,
}

/// `applyNestedGroupBounds`: a nested group's box around `b`, with its title band on top
/// (or at the bottom when `title_bottom`).
pub(crate) fn apply_nested_group_bounds(group: &mut Node, b: Bounds, title_bottom: bool) {
    let pad = group.padding.unwrap_or(20.0);
    let room = nested_title_room(group);
    let (l, r, t, bt) = match group.padding_box {
        Some(p) => (p.left, p.right, p.top, p.bottom),
        None => (pad / 2.0, pad / 2.0, pad / 2.0, pad / 2.0),
    };
    let left = b.min_x - l;
    let right = b.max_x + r;
    let top = b.min_y - t - if title_bottom { 0.0 } else { room };
    let bottom = b.max_y + bt + if title_bottom { room } else { 0.0 };
    group.x = Some((left + right) / 2.0);
    group.y = Some((top + bottom) / 2.0);
    group.width = Some(jmax(0.0, right - left));
    group.height = Some(jmax(0.0, bottom - top));
}

fn place_nodes(
    data: &mut Data,
    g: &Graph,
    layers: &[Vec<super::graph::Id>],
    coords: &Coords,
    layer_gap: f64,
    node_gap: f64,
) {
    for (layer_index, layer) in layers.iter().enumerate() {
        for (order_index, id) in layer.iter().enumerate() {
            let Some(GNode::Data(i)) = g.node_by_id.get(id) else {
                continue;
            };
            let node = &mut data.nodes[*i];
            node.layer = Some(layer_index as f64);
            node.order = Some(order_index as f64);
            node.x = Some(
                coords
                    .x
                    .get(id)
                    .copied()
                    .unwrap_or(order_index as f64 * node_gap),
            );
            node.y = Some(
                coords
                    .y
                    .get(id)
                    .copied()
                    .unwrap_or(layer_index as f64 * layer_gap),
            );
        }
    }
}

fn child_bounds(data: &Data, children: &[usize], coords: &Coords) -> Option<Bounds> {
    let mut b = Bounds {
        min_x: f64::INFINITY,
        max_x: f64::NEG_INFINITY,
        min_y: f64::INFINITY,
        max_y: f64::NEG_INFINITY,
    };
    for &c in children {
        let child = &data.nodes[c];
        let cx = child.x.or_else(|| coords.x.get(child.id.as_str()).copied());
        let cy = child.y.or_else(|| coords.y.get(child.id.as_str()).copied());
        let cw = child.width.unwrap_or(0.0);
        let ch = child.height.unwrap_or(0.0);
        if let (Some(cx), Some(cy)) = (cx, cy) {
            if !child.is_edge_label {
                b.min_x = jmin(b.min_x, cx - cw / 2.0);
                b.max_x = jmax(b.max_x, cx + cw / 2.0);
            }
            b.min_y = jmin(b.min_y, cy - ch / 2.0);
            b.max_y = jmax(b.max_y, cy + ch / 2.0);
        }
    }
    if b.min_x == f64::INFINITY || b.min_y == f64::INFINITY {
        None
    } else {
        Some(b)
    }
}

fn solve_lane_widths(
    lane_ids: &[usize],
    centers: &[f64],
    base_widths: &[f64],
) -> HashMap<usize, f64> {
    let count = lane_ids.len();
    let mut lane_widths = HashMap::with_capacity_and_hasher(count, Default::default());
    if count == 1 {
        lane_widths.insert(lane_ids[0], base_widths[0]);
        return lane_widths;
    }
    let d: Vec<f64> = (0..count - 1)
        .map(|i| centers[i + 1] - centers[i])
        .collect();
    let mut u = vec![0.0; count];
    for i in 0..count - 1 {
        u[i + 1] = 2.0 * d[i] - u[i];
    }
    let mut lower = 0.0;
    let mut upper = f64::INFINITY;
    for i in 0..count {
        if i % 2 == 0 {
            lower = jmax(lower, base_widths[i] - u[i]);
        } else {
            upper = jmin(upper, u[i] - base_widths[i]);
        }
    }
    let x = if lower <= upper {
        (lower + upper) / 2.0
    } else {
        lower
    };
    for i in 0..count {
        let w = u[i] + if i % 2 == 0 { x } else { -x };
        lane_widths.insert(lane_ids[i], jmax(base_widths[i], w));
    }
    lane_widths
}

fn size_top_level_lanes(data: &mut Data, top: &[usize], bounds: &HashMap<usize, Bounds>) {
    let mut global_min_y = f64::INFINITY;
    let mut global_max_y = f64::NEG_INFINITY;
    let mut max_pad = 0.0;
    let mut max_band = TOP_LANE_TITLE_BAND_HEIGHT;
    for &l in top {
        let lane = &data.nodes[l];
        let pad = lane.padding.unwrap_or(20.0);
        if pad > max_pad {
            max_pad = pad;
        }
        max_band = jmax(max_band, top_lane_title_band_height(lane));
        let Some(b) = bounds.get(&l) else { continue };
        global_min_y = jmin(global_min_y, b.min_y);
        global_max_y = jmax(global_max_y, b.max_y);
    }
    if global_min_y == f64::INFINITY || global_max_y == f64::NEG_INFINITY {
        return;
    }
    let content_height = jmax(0.0, global_max_y - global_min_y);
    let min_header_margin = jmax(
        MIN_HEADER_MARGIN,
        max_band + MIN_HEADER_MARGIN - TOP_LANE_TITLE_BAND_HEIGHT,
    );
    let vertical_margin = jmax(max_pad, min_header_margin);
    let lane_height = content_height + 2.0 * vertical_margin;
    let center_y = (global_min_y + global_max_y) / 2.0;
    for &l in top {
        let lane = &mut data.nodes[l];
        lane.y = Some(center_y);
        lane.height = Some(lane_height);
        lane.swimlane_content_top = Some(global_min_y);
    }
    let mut sorted = top.to_vec();
    js_sort(&mut sorted, |&a, &b| {
        ord(data.nodes[a].x.unwrap_or(0.0) - data.nodes[b].x.unwrap_or(0.0))
    });
    let mut lane_ids = Vec::new();
    let mut centers = Vec::new();
    let mut base_widths = Vec::new();
    for &l in &sorted {
        let Some(b) = bounds.get(&l) else { continue };
        lane_ids.push(l);
        centers.push((b.min_x + b.max_x) / 2.0);
        base_widths
            .push(jmax(0.0, b.max_x - b.min_x) + 2.0 * top_lane_horizontal_padding(&data.nodes[l]));
    }
    if lane_ids.is_empty() {
        return;
    }
    // Keyed by id in TS: lanes sharing an id share a width.
    let widths = solve_lane_widths(&lane_ids, &centers, &base_widths);
    let mut by_id: HashMap<&str, f64> = HashMap::default();
    for &l in &lane_ids {
        by_id.insert(data.nodes[l].id.as_str(), widths[&l]);
    }
    let by_id: HashMap<String, f64> = by_id.into_iter().map(|(k, v)| (k.to_string(), v)).collect();
    for &l in top {
        let lane = &mut data.nodes[l];
        if let Some(&w) = by_id.get(lane.id.as_str()) {
            lane.width = Some(w);
        }
        assign_top_lane_title_rect(lane);
    }
}

/// `groupsDeepestFirst`.
fn groups_deepest_first(nodes: &[Node]) -> Vec<usize> {
    let mut by_id: HashMap<&str, &Node> =
        HashMap::with_capacity_and_hasher(nodes.len(), Default::default());
    for n in nodes {
        by_id.insert(n.id.as_str(), n);
    }
    let depth_of = |node: &Node| -> f64 {
        let mut depth = 0.0;
        let mut seen: HashSet<&str> = HashSet::default();
        seen.insert(node.id.as_str());
        let mut parent = node.parent();
        while let Some(p) = parent.filter(|p| !seen.contains(p)) {
            seen.insert(p);
            depth += 1.0;
            parent = by_id.get(p).and_then(|n| n.parent());
        }
        depth
    };
    let mut entries: Vec<(usize, f64)> = nodes
        .iter()
        .enumerate()
        .filter(|(_, n)| n.is_group)
        .map(|(i, n)| (i, depth_of(n)))
        .collect();
    js_sort(&mut entries, |a, b| ord(b.1 - a.1));
    entries.into_iter().map(|(i, _)| i).collect()
}

/// `writeBackToLayoutData`: node, label and group positions from the phases.
pub(crate) fn write_back_to_layout_data(
    data: &mut Data,
    g: &Graph,
    layers: &[Vec<super::graph::Id>],
    coords: &Coords,
    node_gap: f64,
    layer_gap: f64,
) {
    place_nodes(data, g, layers, coords, layer_gap, node_gap);
    for label in data.nodes.iter_mut() {
        if !label.is_edge_label {
            continue;
        }
        if let (Some(&lx), Some(&ly)) = (
            coords.x.get(label.id.as_str()),
            coords.y.get(label.id.as_str()),
        ) {
            label.x = Some(lx);
            label.y = Some(ly);
        }
    }
    let mut children: HashMap<&str, Vec<usize>> = HashMap::default();
    for (i, n) in data.nodes.iter().enumerate() {
        if let Some(p) = n.parent() {
            children.entry(p).or_default().push(i);
        }
    }
    let children: HashMap<String, Vec<usize>> = children
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect();
    let mut group_bounds: HashMap<usize, Bounds> = HashMap::default();
    let model = LaneModel::new(&data.nodes);
    let mut top_level = Vec::new();
    let bt = data.direction == Dir::BT;
    for gi in groups_deepest_first(&data.nodes) {
        if model.is_lane(&data.nodes[gi].id) {
            top_level.push(gi);
        }
        let kids = children
            .get(data.nodes[gi].id.as_str())
            .map_or(&[][..], |v| v.as_slice());
        let bounds = child_bounds(data, kids, coords);
        let group = &mut data.nodes[gi];
        match bounds {
            None => {
                group.x = Some(group.x.unwrap_or(0.0));
                group.y = Some(group.y.unwrap_or(0.0));
                group.width = Some(group.width.unwrap_or(0.0));
                group.height = Some(group.height.unwrap_or(0.0));
            }
            Some(b) if group.parent().is_some_and(|p| !p.is_empty()) => {
                apply_nested_group_bounds(group, b, bt);
                group_bounds.insert(gi, b);
            }
            Some(b) => {
                let pad = group.padding.unwrap_or(20.0);
                group.x = Some((b.min_x + b.max_x) / 2.0);
                group.y = Some((b.min_y + b.max_y) / 2.0);
                group.width =
                    Some(jmax(0.0, b.max_x - b.min_x) + 2.0 * top_lane_horizontal_padding(group));
                group.height = Some(jmax(0.0, b.max_y - b.min_y) + pad);
                group_bounds.insert(gi, b);
            }
        }
    }
    if !top_level.is_empty() && !group_bounds.is_empty() {
        size_top_level_lanes(data, &top_level, &group_bounds);
    }
}
