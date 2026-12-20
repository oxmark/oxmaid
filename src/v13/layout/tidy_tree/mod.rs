//! Ports `packages/layout-tidy-tree/src` (Mermaid 13.0.0): the `tidy-tree` layout, van der
//! Ploeg's (2014) non-layered tidy tree, one way (`TB`, `BT`, `LR`, `RL`) or on both sides of
//! the root (`two-sided`).
//!
//! - this file: `engine.ts` and `check.ts`;
//! - [`algorithm`]: `algorithm.ts`; [`forest`]: `forest.ts`; [`direction`]: `direction.ts`;
//! - [`groups`]: `groups.ts`; [`routes`]: `routes.ts`.
//!
//! `notes.ts` (the warnings the extension reports after layout) is the `warnings` list.

pub(crate) mod algorithm;
pub(crate) mod direction;
pub(crate) mod forest;
pub(crate) mod groups;
pub(crate) mod routes;
#[cfg(test)]
mod tests;

use self::algorithm::{Tidy, VIRTUAL_LABEL_INDEX};
use self::direction::{direction_spec, to_diagram_coords, Rect};
use self::forest::{build_forest, Forest};
use self::groups::{
    build_group_hierarchy, build_model_groups, compute_group_widen_modes, group_boundary_depth_gap,
    populate_all_group_boxes, unread, Boxes, Hierarchy, Key, Sep,
};
use self::routes::{
    attach_all_edge_labels, edge_label_breadth, edge_label_depth, route_non_tree_edge,
    route_tree_edge, RoutedEdge,
};
use crate::v13::core::config::Value;
use crate::v13::core::layout::check::{
    check_graph, check_group_title, check_label_sizes, finite, Extra,
};
use crate::v13::core::layout::js_number;
use crate::v13::core::layout::types::{
    Dir, EdgeRouting, IdMap, LayoutEdge, LayoutError, LayoutGraph, LayoutModel, LayoutModelEdge,
    LayoutModelNode, LayoutWarning, Point, RoutePoint,
};
use crate::v13::core::svg::escape::{js_max, js_min};
use std::collections::HashMap;

/// `TreeInput`.
struct Input<'a, 'g> {
    graph: &'g LayoutGraph,
    forest: &'a Forest,
    h: &'a Hierarchy<'g>,
}

/// `parentDepthGap`: the rank gap below `parent`, grown for edge labels and group borders.
fn parent_depth_gap(c: &Input<'_, '_>, direction: Dir, parent: usize, kids: &[usize]) -> f64 {
    let horizontal = direction_spec(direction).horizontal;
    let g = c.graph;
    let mut gap = g.spacing.rank;
    for &child in kids {
        if let Some(e) = c.forest.via[child] {
            let need = edge_label_depth(
                &g.edges[e],
                horizontal,
                g.head_room.unwrap_or(0.0),
                g.routing == Some(EdgeRouting::Stepped),
            );
            if need > gap {
                gap = need;
            }
        }
        if !g.groups.is_empty() {
            let need = group_boundary_depth_gap(g, c.h, parent, child, direction, g.spacing.node);
            if need > gap {
                gap = need;
            }
        }
    }
    gap
}

/// `wrapChildWithLabel`: the child, or a label spacer holding it (`true`).
fn wrap_child_with_label(
    c: &Input<'_, '_>,
    t: &mut Tidy,
    direction: Dir,
    child: usize,
    child_node: usize,
    label_y: f64,
    gap: f64,
) -> (usize, bool) {
    let Some(e) = c.forest.via[child] else {
        return (child_node, false);
    };
    let horizontal = direction_spec(direction).horizontal;
    let label_b = edge_label_breadth(&c.graph.edges[e], horizontal);
    if label_b <= 0.0 {
        return (child_node, false);
    }
    let raw = &c.graph.nodes[child];
    let child_breadth = if horizontal { raw.height } else { raw.width };
    let width = js_max(label_b, child_breadth) + c.graph.spacing.node;
    let v = t.add(VIRTUAL_LABEL_INDEX, width, gap, label_y, vec![child_node]);
    (v, true)
}

/// `buildSubtree`: the tidy nodes of the tree under `root`, its leading edge at depth
/// `start_y`. Returns the root and every node built (spacers included).
fn build_subtree(
    c: &Input<'_, '_>,
    t: &mut Tidy,
    direction: Dir,
    root: usize,
    start_y: f64,
) -> (usize, Vec<usize>) {
    let horizontal = direction_spec(direction).horizontal;
    let sibling_gap = c.graph.spacing.node;
    // `collectSubtreeOrder`.
    let mut order: Vec<(usize, f64, f64)> = Vec::new();
    let mut stack = vec![(root, start_y)];
    while let Some((index, y)) = stack.pop() {
        let raw = &c.graph.nodes[index];
        let depth = if horizontal { raw.width } else { raw.height };
        let kids = &c.forest.children[index];
        let gap = parent_depth_gap(c, direction, index, kids);
        order.push((index, y, gap));
        let child_y = y + depth + gap;
        for &k in kids.iter().rev() {
            stack.push((k, child_y));
        }
    }

    let mut by_index: HashMap<usize, usize> = HashMap::with_capacity(order.len());
    let mut built = Vec::with_capacity(order.len());
    for &(index, y, gap) in order.iter().rev() {
        let raw = &c.graph.nodes[index];
        let (breadth, depth) = if horizontal {
            (raw.height, raw.width)
        } else {
            (raw.width, raw.height)
        };
        let mut has_virtual = false;
        let mut child_nodes = Vec::with_capacity(c.forest.children[index].len());
        for &k in &c.forest.children[index] {
            let kid = by_index.get(&k).copied().unwrap_or_default();
            let (node, virt) = wrap_child_with_label(c, t, direction, k, kid, y + depth, gap);
            if virt {
                has_virtual = true;
                built.push(node);
            }
            child_nodes.push(node);
        }
        let height = if has_virtual { depth } else { depth + gap };
        let tidy = t.add(
            index as isize,
            breadth + sibling_gap,
            height,
            y,
            child_nodes,
        );
        by_index.insert(index, tidy);
        built.push(tidy);
    }
    (by_index.get(&root).copied().unwrap_or_default(), built)
}

/// `subtreeBreadthSpan`: the unpadded breadth `(min, max)` of laid-out tidy nodes.
fn subtree_breadth_span(t: &Tidy, nodes: &[usize], sibling_gap: f64) -> (f64, f64) {
    let half_gap = sibling_gap / 2.0;
    let mut min_b = f64::INFINITY;
    let mut max_b = f64::NEG_INFINITY;
    for &n in nodes {
        let node = &t.nodes[n];
        let start = node.x + half_gap;
        let end = node.x + node.width - half_gap;
        if start < min_b {
            min_b = start;
        }
        if end > max_b {
            max_b = end;
        }
    }
    (min_b, max_b)
}

/// `Placement`.
struct Placement {
    centres: Vec<Point>,
    boxes: Boxes,
    side: Option<Vec<i8>>,
}

fn node_box(c: Point, width: f64, height: f64) -> Rect {
    Rect {
        x0: c.x - width / 2.0,
        y0: c.y - height / 2.0,
        x1: c.x + width / 2.0,
        y1: c.y + height / 2.0,
    }
}

/// `placeTwoSidedHalf`: the subtrees of `root`'s children `kids` on one side (`sign`), as
/// `(index, x, y)` relative to the root.
fn place_two_sided_half(
    c: &Input<'_, '_>,
    root: usize,
    kids: &[usize],
    sign: f64,
) -> Vec<(usize, f64, f64)> {
    if kids.is_empty() {
        return Vec::new();
    }
    let direction = if sign == 1.0 { Dir::LR } else { Dir::RL };
    let sibling_gap = c.graph.spacing.node;
    let root_raw = &c.graph.nodes[root];
    let root_gap = parent_depth_gap(c, direction, root, kids);
    let start_y = root_raw.width + root_gap;

    let mut t = Tidy::default();
    let mut child_roots = Vec::with_capacity(kids.len());
    let mut descendants = Vec::new();
    let mut has_virtual = false;
    for &k in kids {
        let (sub_root, nodes) = build_subtree(c, &mut t, direction, k, start_y);
        let (node, virt) =
            wrap_child_with_label(c, &mut t, direction, k, sub_root, root_raw.width, root_gap);
        has_virtual |= virt;
        child_roots.push(node);
        descendants.extend(nodes);
    }
    let height = if has_virtual {
        root_raw.width
    } else {
        root_raw.width + root_gap
    };
    let side_root = t.add(
        root as isize,
        root_raw.height + sibling_gap,
        height,
        0.0,
        child_roots,
    );
    t.layout(side_root);

    let root_center_y = t.nodes[side_root].x + t.nodes[side_root].width / 2.0;
    let half_root_w = root_raw.width / 2.0;
    let mut placed = Vec::new();
    for d in descendants {
        let tidy = &t.nodes[d];
        if tidy.index < 0 {
            continue;
        }
        let raw = &c.graph.nodes[tidy.index as usize];
        placed.push((
            tidy.index as usize,
            sign * (tidy.y + raw.width / 2.0 - half_root_w),
            tidy.x + tidy.width / 2.0 - root_center_y,
        ));
    }
    placed
}

/// `splitRootChildren` (D283): the first children go right, the rest left, cut where the two
/// sides' heights are closest (the earlier cut on a tie).
fn split_root_children<'k>(
    kids: &'k [usize],
    heights: &[f64],
    sibling_gap: f64,
) -> (&'k [usize], &'k [usize]) {
    let count = kids.len();
    if count <= 1 {
        return (kids, &[]);
    }
    let total = heights.iter().fold(0.0, |a, h| a + h);
    let mut best_cut = 1;
    let mut best_diff = f64::INFINITY;
    let mut right_sum = 0.0;
    for k in 1..count {
        right_sum += heights[k - 1];
        let diff = (2.0 * right_sum - total + (2.0 * k as f64 - count as f64) * sibling_gap).abs();
        if diff < best_diff {
            best_diff = diff;
            best_cut = k;
        }
    }
    kids.split_at(best_cut)
}

/// `layoutTwoSided`.
fn layout_two_sided(c: &Input<'_, '_>) -> Placement {
    let g = c.graph;
    let n = g.nodes.len();
    let mut centres = vec![Point::default(); n];
    let mut boxes = Boxes::new(n, g.groups.len());
    let mut side = vec![0i8; n];
    let mut cursor = 0.0;

    for (tree_idx, &root) in c.forest.roots.iter().enumerate() {
        let kids = &c.forest.children[root];
        // `measureSubtreeHeight` of each child.
        let heights: Vec<f64> = kids
            .iter()
            .map(|&k| {
                let mut t = Tidy::default();
                let (r, nodes) = build_subtree(c, &mut t, Dir::LR, k, 0.0);
                t.layout(r);
                let (min_y, max_y) = subtree_breadth_span(&t, &nodes, g.spacing.node);
                max_y - min_y
            })
            .collect();
        let (right, left) = split_root_children(kids, &heights, g.spacing.node);

        let mut placed = vec![(root, 0.0, 0.0)];
        for item in place_two_sided_half(c, root, right, 1.0) {
            side[item.0] = 1;
            placed.push(item);
        }
        for item in place_two_sided_half(c, root, left, -1.0) {
            side[item.0] = -1;
            placed.push(item);
        }

        let mut min_y = f64::INFINITY;
        let mut max_y = f64::NEG_INFINITY;
        for &(i, _, y) in &placed {
            let hh = g.nodes[i].height / 2.0;
            if y - hh < min_y {
                min_y = y - hh;
            }
            if y + hh > max_y {
                max_y = y + hh;
            }
        }
        let shift_y = if tree_idx == 0 { 0.0 } else { cursor - min_y };
        for &(i, x, y) in &placed {
            let raw = &g.nodes[i];
            let at = Point { x, y: y + shift_y };
            centres[i] = at;
            boxes.set(Key::Node(i), node_box(at, raw.width, raw.height));
        }
        cursor = max_y + shift_y + g.spacing.node;
    }
    Placement {
        centres,
        boxes,
        side: Some(side),
    }
}

/// `layoutDirectional`.
fn layout_directional(c: &Input<'_, '_>, direction: Dir) -> Placement {
    let g = c.graph;
    let horizontal = direction_spec(direction).horizontal;
    let sibling_gap = g.spacing.node;
    let n = g.nodes.len();
    let mut centres = vec![Point::default(); n];
    let mut boxes = Boxes::new(n, g.groups.len());
    let mut cursor = 0.0;
    for (tree_idx, &root) in c.forest.roots.iter().enumerate() {
        let mut t = Tidy::default();
        let (r, nodes) = build_subtree(c, &mut t, direction, root, 0.0);
        t.layout(r);
        let (min_b, max_b) = subtree_breadth_span(&t, &nodes, sibling_gap);
        let shift_b = if tree_idx == 0 { 0.0 } else { cursor - min_b };
        for &k in &nodes {
            let tidy = &t.nodes[k];
            if tidy.index < 0 {
                continue;
            }
            let i = tidy.index as usize;
            let raw = &g.nodes[i];
            let depth = if horizontal { raw.width } else { raw.height };
            let at = to_diagram_coords(
                direction,
                tidy.x + shift_b + tidy.width / 2.0,
                tidy.y + depth / 2.0,
            );
            centres[i] = at;
            boxes.set(Key::Node(i), node_box(at, raw.width, raw.height));
        }
        cursor = max_b + shift_b + sibling_gap;
    }
    Placement {
        centres,
        boxes,
        side: None,
    }
}

/// `describeValue`.
fn describe_value(v: &Value) -> String {
    match v {
        Value::Str(s) => format!("'{s}'"),
        Value::Num(n) => js_number(*n),
        Value::Bool(b) => b.to_string(),
        Value::Null => "null".into(),
        _ => "object".into(),
    }
}

/// `resolveOrientation`: `None` for `two-sided`, else the direction. An unknown value warns
/// (`TIDY_TREE_CONFIG_IGNORED`) and reads as `auto`.
fn resolve_orientation(
    graph: &LayoutGraph,
    raw: Option<&Value>,
    warnings: &mut Vec<LayoutWarning>,
) -> Option<Dir> {
    let auto = if graph.two_sided {
        None
    } else {
        Some(graph.direction)
    };
    let Some(raw) = raw else { return auto };
    if let Value::Str(s) = raw {
        match s.as_str() {
            "auto" => return auto,
            "two-sided" => return None,
            d => {
                if let Some(d) = Dir::parse(d) {
                    return Some(d);
                }
            }
        }
    }
    if !warnings
        .iter()
        .any(|w| w.code == "TIDY_TREE_CONFIG_IGNORED")
    {
        warnings.push(LayoutWarning {
            code: "TIDY_TREE_CONFIG_IGNORED",
            message: format!(
                "Ignored tidyTree.orientation ({}): expected 'auto', 'two-sided', 'TB', 'BT', 'LR', or 'RL'; using 'auto'.",
                describe_value(raw)
            ),
        });
    }
    auto
}

/// `checkGraph` of `check.ts`: core's check, with label sizes, end markers and group titles.
fn check(graph: &LayoutGraph) -> Result<(), LayoutError> {
    let edge = |e: &LayoutEdge| -> Result<(), LayoutError> {
        check_label_sizes(e)?;
        for (end, m) in [("start", e.start_marker), ("end", e.end_marker)] {
            if let Some(m) = m {
                finite(m.length, || {
                    format!("{end} marker length of edge '{}'", e.id)
                })?;
                finite(m.width, || format!("{end} marker width of edge '{}'", e.id))?;
            }
        }
        Ok(())
    };
    check_graph(
        graph,
        &Extra {
            node: None,
            group: Some(&check_group_title),
            edge: Some(&edge),
            routed: true,
        },
    )
}

/// `tidyTreeEngine(graph, ctx)`, with `ctx.config.tidyTree.orientation` as `orientation`.
pub(crate) fn tidy_tree(
    graph: &LayoutGraph,
    orientation: Option<&Value>,
    warnings: &mut Vec<LayoutWarning>,
) -> Result<LayoutModel, LayoutError> {
    check(graph)?;
    let node_index: HashMap<&str, usize> = graph
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.id.as_str(), i))
        .collect();
    let pad = graph.diagram_padding.unwrap_or(0.0);
    let orientation = resolve_orientation(graph, orientation, warnings);
    let model_direction = orientation.unwrap_or(graph.direction);

    if graph.nodes.is_empty() && graph.groups.is_empty() {
        return Ok(LayoutModel {
            width: 2.0 * pad,
            height: 2.0 * pad,
            direction: model_direction,
            ..LayoutModel::default()
        });
    }

    let forest = build_forest(graph, &node_index);
    let h = build_group_hierarchy(graph, &node_index);
    let input = Input {
        graph,
        forest: &forest,
        h: &h,
    };
    let Placement {
        mut centres,
        mut boxes,
        side,
    } = match orientation {
        None => layout_two_sided(&input),
        Some(d) => layout_directional(&input, d),
    };

    let across_y = orientation.is_none_or(|d| direction_spec(d).horizontal);
    let widen = compute_group_widen_modes(graph, &h, orientation, side.as_deref());
    Sep {
        graph,
        forest: &forest,
        h: &h,
        centres: &mut centres,
        boxes: &mut boxes,
        across_y,
        widen: widen.as_deref(),
    }
    .separate_overlapping_groups(orientation, side.as_deref())?;
    populate_all_group_boxes(graph, &h, &mut boxes, widen.as_deref())?;

    // `resolveEndpointBox`: an edge to the border of a node's group ends at the group's box.
    let endpoint = |id: &str, use_border: bool| -> (Option<Key>, bool) {
        let key = h.keys.get(id).copied();
        if use_border && !matches!(key, Some(Key::Group(_))) {
            let up = node_index
                .get(id)
                .and_then(|&i| graph.nodes[i].parent.as_deref());
            if let Some(g) = h.group(up) {
                return (Some(Key::Group(g)), true);
            }
        }
        (key, false)
    };
    let loop_reach = js_max(graph.spacing.rank / 2.0, 10.0);
    let mut routed = Vec::with_capacity(graph.edges.len());
    for (edge_index, edge) in graph.edges.iter().enumerate() {
        let border = |end: fn(&crate::v13::core::layout::types::Ends<bool>) -> Option<bool>| {
            edge.border.as_ref().and_then(end) == Some(true)
        };
        let (src_key, src_forced) = endpoint(&edge.source, border(|b| b.source));
        let (dst_key, dst_forced) = endpoint(&edge.target, border(|b| b.target));
        let src = src_key.and_then(|k| boxes.get(k));
        let dst = dst_key.and_then(|k| boxes.get(k));
        let tree_target = node_index
            .get(edge.target.as_str())
            .copied()
            .filter(|&t| forest.via[t] == Some(edge_index));
        if let (false, false, Some(t)) = (src_forced, dst_forced, tree_target) {
            let tree_dir = match &side {
                Some(s) if s[t] == -1 => Dir::RL,
                Some(_) => Dir::LR,
                None => model_direction,
            };
            let (Some(src), Some(dst)) = (src, dst) else {
                return Err(unread("x0"));
            };
            routed.push(RoutedEdge {
                route: route_tree_edge(tree_dir, src, dst, graph.routing),
                tree_dir: Some(tree_dir),
                is_self_loop: false,
            });
            continue;
        }
        // The TS compares the box objects: each key has its own box.
        let (route, same) = match (src, dst) {
            (Some(s), Some(d)) => {
                let same = src_key == dst_key;
                (route_non_tree_edge(s, d, same, loop_reach), same)
            }
            (None, None) => return Err(unread("y1")),
            _ => return Err(unread("x0")),
        };
        routed.push(RoutedEdge {
            route,
            tree_dir: None,
            is_self_loop: same,
        });
    }

    let node_rects: Vec<Rect> = (0..graph.nodes.len()).map(|i| boxes.node(i)).collect();
    let routes = attach_all_edge_labels(graph, routed, &node_rects);

    let all = compute_bounds(graph, &boxes, &routes);
    let dx = pad - all.x0;
    let dy = pad - all.y0;

    let mut nodes = IdMap::with_capacity(graph.nodes.len());
    for (raw, c) in graph.nodes.iter().zip(&centres) {
        nodes.set(
            &raw.id,
            LayoutModelNode {
                x: c.x + dx,
                y: c.y + dy,
                width: raw.width,
                height: raw.height,
            },
        );
    }
    let shift = |p: Point| Point {
        x: p.x + dx,
        y: p.y + dy,
    };
    let mut edges = IdMap::with_capacity(graph.edges.len());
    for (edge, r) in graph.edges.iter().zip(routes) {
        let points = r
            .points
            .iter()
            .map(|p| RoutePoint {
                x: p.x + dx,
                y: p.y + dy,
                h: p.h,
            })
            .collect();
        edges.set(
            &edge.id,
            LayoutModelEdge {
                points,
                label: r.label.map(shift),
                start_label: r.start_label.map(shift),
                end_label: r.end_label.map(shift),
                ..r
            },
        );
    }
    Ok(LayoutModel {
        width: all.x1 - all.x0 + 2.0 * pad,
        height: all.y1 - all.y0 + 2.0 * pad,
        nodes,
        edges,
        groups: build_model_groups(graph, &boxes, dx, dy)?,
        direction: model_direction,
    })
}

/// `computeBounds`: every box, route point and label.
fn compute_bounds(graph: &LayoutGraph, boxes: &Boxes, routes: &[LayoutModelEdge]) -> Rect {
    let mut all = Rect {
        x0: f64::INFINITY,
        y0: f64::INFINITY,
        x1: f64::NEG_INFINITY,
        y1: f64::NEG_INFINITY,
    };
    let mut include = |x0: f64, y0: f64, x1: f64, y1: f64| {
        all.x0 = js_min(all.x0, x0);
        all.y0 = js_min(all.y0, y0);
        all.x1 = js_max(all.x1, x1);
        all.y1 = js_max(all.y1, y1);
    };
    for b in boxes.all() {
        include(b.x0, b.y0, b.x1, b.y1);
    }
    for (edge, route) in graph.edges.iter().zip(routes) {
        for p in &route.points {
            include(p.x, p.y, p.x, p.y);
        }
        for (size, p) in [
            (edge.label, route.label),
            (edge.start_label, route.start_label),
            (edge.end_label, route.end_label),
        ] {
            if let (Some(s), Some(p)) = (size, p) {
                include(
                    p.x - s.width / 2.0,
                    p.y - s.height / 2.0,
                    p.x + s.width / 2.0,
                    p.y + s.height / 2.0,
                );
            }
        }
    }
    if all.x0 > all.x1 {
        Rect::default()
    } else {
        all
    }
}
