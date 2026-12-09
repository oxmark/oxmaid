//! `render.ts`: builds the ELK graph from `LayoutData`, runs ELK, and writes
//! node positions, group frames, edge routes and label positions back onto
//! the `LayoutData`.
//!
//! The ELK graph Mermaid builds is plain JSON whose node objects double as the
//! `nodeDb` entries; here it is an arena of [`NodeWithVertex`] with the root
//! graph's children in [`ElkGraphJson::children`].

use std::collections::HashMap;

use super::elk_option_catalogue::{
    edge_routing_options, placement_options, root_experiment_overrides,
    subgraph_experiment_overrides,
};
use super::find_common_ancestor::{find_common_ancestor, TreeData};
use super::geometry::{
    compute_node_intersection, hypot, js_max, js_min, js_sign, on_border, outline_attach_point,
    outside_node, replace_endpoint, NodeLike, RectLike, Which, P,
};
use super::intersect::Bounds;
use super::line_with_offset::{marker_offsets, marker_offsets2};
use super::nested_edge_order::order_nested_edge_ends;
use super::subgraph_feedback_edges::{find_subgraph_feedback_edges, EdgeEnds};
use super::{
    terminal_get, terminal_set, Edge, ElkConfig, LabelData, LayoutData, LayoutOptions, Node,
    NodeLabel, OptValue, Size, TerminalLabelKey,
};

// ----- the ELK graph -------------------------------------------------------

/// `ElkNodeOffset`: where a node landed, in absolute coordinates.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct ElkNodeOffset {
    pub pos_x: f64,
    pub pos_y: f64,
    pub x: f64,
    pub y: f64,
    pub depth: usize,
    pub width: f64,
    pub height: f64,
}

/// Where ELK put a node, relative to its parent (the elkjs result).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct ElkShapeResult {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// `NodeWithVertex`: an ELK graph node, which is also the `nodeDb` entry.
#[derive(Clone, Debug, Default)]
pub(crate) struct NodeWithVertex {
    pub id: String,
    /// The `LayoutData` node it was made from (whose `intersect` it carries).
    pub layout_index: usize,
    pub parent_id: Option<String>,
    pub is_group: bool,
    pub shape: Option<String>,
    pub label: Option<String>,
    pub padding: Option<f64>,
    pub dir: Option<String>,
    pub metadata_algorithm: Option<String>,
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub width: Option<f64>,
    pub height: Option<f64>,
    pub label_data: Option<LabelData>,
    pub labels: Option<Vec<NodeLabel>>,
    pub layout_options: Option<LayoutOptions>,
    /// Child nodes (arena indexes); `Some` for groups.
    pub children: Option<Vec<usize>>,
    pub offset: Option<ElkNodeOffset>,
    /// `elkOrigin`: where ELK put a container moved by `evenGroupFrames`.
    pub elk_origin: Option<(f64, f64)>,
    /// The elkjs result for this node.
    pub result: Option<ElkShapeResult>,
}

/// An ELK edge label.
#[derive(Clone, Debug, Default)]
pub(crate) struct ElkLabelJson {
    pub text: Option<String>,
    pub width: f64,
    pub height: f64,
    /// `orgWidth`/`orgHeight` (center labels only; ELK ignores them).
    pub org_size: Option<Size>,
    pub terminal: Option<TerminalLabelKey>,
    pub layout_options: LayoutOptions,
    /// The elkjs result.
    pub x: f64,
    pub y: f64,
}

/// An ELK edge section (the elkjs result).
#[derive(Clone, Debug, Default)]
pub(crate) struct ElkSection {
    pub start_point: P,
    pub end_point: P,
    pub bend_points: Vec<P>,
}

/// An ELK edge: the `LayoutData` edge with its ELK ends and labels.
#[derive(Clone, Debug, Default)]
pub(crate) struct ElkEdgeJson {
    /// The `LayoutData` edge it was made from.
    pub layout_index: usize,
    pub id: String,
    /// One source and one target id (`""` for an undefined end).
    pub sources: Vec<String>,
    pub targets: Vec<String>,
    pub source_id: Option<String>,
    pub target_id: Option<String>,
    pub start: Option<String>,
    pub end: Option<String>,
    pub labels: Vec<ElkLabelJson>,
    pub layout_reversed: bool,
    /// The elkjs result.
    pub sections: Vec<ElkSection>,
}

/// The root ELK graph.
#[derive(Clone, Debug, Default)]
pub(crate) struct ElkGraphJson {
    pub layout_options: LayoutOptions,
    /// Root children (arena indexes).
    pub children: Vec<usize>,
    pub edges: Vec<ElkEdgeJson>,
}

/// `ElkLayoutState`.
#[derive(Clone, Debug, Default)]
pub(crate) struct ElkLayoutState {
    pub elk_graph: ElkGraphJson,
    /// The node arena.
    pub nodes: Vec<NodeWithVertex>,
    /// `nodeDb`: node id to arena index.
    pub node_db: HashMap<String, usize>,
    pub parent_lookup_db: TreeData,
}

impl ElkLayoutState {
    fn db(&self, id: &str) -> Option<usize> {
        self.node_db.get(id).copied()
    }
}

// ----- constants ------------------------------------------------------------

type Side = Which;

const MIN_END_MARKER_SEGMENT_LENGTH: f64 = 8.0;

/// `markerPathOffset`.
fn marker_path_offset(arrow_type: Option<&str>) -> f64 {
    let Some(t) = arrow_type else {
        return 0.0;
    };
    js_max(
        marker_offsets(t).unwrap_or(0.0),
        marker_offsets2(t).unwrap_or(0.0),
    )
}

/// `ARROW_MAP`: `[arrowTypeStart, arrowTypeEnd]` per edge type.
fn arrow_map(edge_type: &str) -> Option<(&'static str, &'static str)> {
    Some(match edge_type {
        "arrow_open" => ("none", "none"),
        "arrow_cross" => ("none", "arrow_cross"),
        "double_arrow_cross" => ("arrow_cross", "arrow_cross"),
        "arrow_point" => ("none", "arrow_point"),
        "double_arrow_point" => ("arrow_point", "arrow_point"),
        "arrow_circle" => ("none", "arrow_circle"),
        "double_arrow_circle" => ("arrow_circle", "arrow_circle"),
        _ => return None,
    })
}

pub(crate) const PORTS_SURROUNDING_MARGIN: f64 = 12.0;
const PORTS_SURROUNDING: &str = "[top=12,left=12,bottom=12,right=12]";
pub(crate) const SUBGRAPH_PADDING: f64 = 24.0;
const DEFAULT_SUBGRAPH_SPACING_BASE_VALUE: f64 = 24.0;
const DEFAULT_SUBGRAPH_NODE_SPACING: f64 = 50.0;
const CONTAINER_PADDING: f64 = 15.0;
const RECTPACKING_CONTAINER_PADDING: f64 = 10.0;

fn js(v: f64) -> String {
    crate::svg::Decimal(v).to_string()
}

/// `RECTPACKING_OPTIONS`.
fn rectpacking_options() -> LayoutOptions {
    LayoutOptions(vec![
        ("spacing.baseValue".into(), OptValue::Num(15.0)),
        ("spacing.nodeNode".into(), OptValue::Num(15.0)),
        ("elk.aspectRatio".into(), OptValue::str("1.6")),
        ("elk.expandNodes".into(), OptValue::str("true")),
        ("elk.rectpacking.trybox".into(), OptValue::str("true")),
        (
            "elk.rectpacking.packing.compaction.rowHeightReevaluation".into(),
            OptValue::str("true"),
        ),
        (
            "elk.rectpacking.packing.compaction.iterations".into(),
            OptValue::Num(10.0),
        ),
        (
            "elk.rectpacking.whiteSpaceElimination.strategy".into(),
            OptValue::str("EQUAL_BETWEEN_STRUCTURES"),
        ),
        (
            "elk.rectpacking.widthApproximation.strategy".into(),
            OptValue::str("SCANLINE"),
        ),
    ])
}

/// `CONTAINER_ALGORITHM_OVERRIDES`.
fn container_algorithm_overrides() -> Vec<String> {
    let mut keys: Vec<String> = [
        "nodeSize.constraints",
        "nodeSize.minimum",
        "elk.algorithm",
        "elk.aspectRatio",
        "elk.contentAlignment",
        "elk.expandNodes",
        "elk.padding",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    keys.extend(rectpacking_options().0.into_iter().map(|(k, _)| k));
    keys
}

/// `clearContainerAlgorithmOptions`.
pub(crate) fn clear_container_algorithm_options(layout_options: &mut LayoutOptions) {
    for key in container_algorithm_overrides() {
        layout_options.remove(&key);
    }
    layout_options.set(
        "spacing.baseValue",
        OptValue::Num(DEFAULT_SUBGRAPH_SPACING_BASE_VALUE),
    );
    layout_options.set(
        "spacing.nodeNode",
        OptValue::Num(DEFAULT_SUBGRAPH_NODE_SPACING),
    );
}

/// `CONTAINER_ALGORITHMS`.
const CONTAINER_ALGORITHMS: [&str; 8] = [
    "elk.layered",
    "elk.box",
    "elk.rectpacking",
    "elk.stress",
    "elk.force",
    "elk.mrtree",
    "elk.radial",
    "elk.sporeOverlap",
];

/// `resolveContainerAlgorithm`.
pub(crate) fn resolve_container_algorithm(requested: Option<&str>) -> Option<&str> {
    let requested = requested?;
    if !CONTAINER_ALGORITHMS.contains(&requested) {
        return None;
    }
    Some(requested)
}

/// `dir2ElkDirection`.
pub(crate) fn dir2_elk_direction(dir: Option<&str>) -> &'static str {
    match dir {
        Some("LR") => "RIGHT",
        Some("RL") => "LEFT",
        Some("TB") | Some("TD") => "DOWN",
        Some("BT") => "UP",
        _ => "DOWN",
    }
}

/// `clusterPaintsTitle` (`rendering-elements/clusters.js`).
pub(crate) fn cluster_paints_title(shape: Option<&str>) -> bool {
    !matches!(shape.unwrap_or("rect"), "noteGroup" | "divider")
}

/// `groupTitleWidth`.
fn group_title_width(node: &NodeWithVertex) -> f64 {
    if !cluster_paints_title(node.shape.as_deref()) {
        return 0.0;
    }
    let label_width = node
        .label_data
        .map(|l| l.width)
        .or_else(|| {
            node.labels
                .as_ref()
                .and_then(|l| l.first())
                .map(|l| l.width)
        })
        .unwrap_or(0.0);
    label_width + node.padding.unwrap_or(0.0)
}

/// `groupTitleSizeOptions`.
fn group_title_size_options(node: &NodeWithVertex) -> LayoutOptions {
    if !cluster_paints_title(node.shape.as_deref()) {
        return LayoutOptions::default();
    }
    LayoutOptions(vec![
        (
            "nodeSize.constraints".into(),
            OptValue::str("[MINIMUM_SIZE, NODE_LABELS]"),
        ),
        (
            "nodeSize.minimum".into(),
            OptValue::Str(format!("({}, 0)", js(group_title_width(node)))),
        ),
    ])
}

/// `buildSubgraphLayoutOptions`.
pub(crate) fn build_subgraph_layout_options(
    node: &NodeWithVertex,
    elk_config: Option<&ElkConfig>,
    algorithm: Option<&str>,
) -> LayoutOptions {
    let label_w = node.label_data.map_or(0.0, |l| l.width);
    let pad = node.padding.unwrap_or(0.0);
    let min_width = label_w + 2.0 * pad;
    let label_h = node.label_data.map_or(0.0, |l| l.height);
    let preset = resolve_elk_preset(elk_config.and_then(|c| c.preset.as_deref()));

    let mut layout_options = group_title_size_options(node);
    for (k, v) in [
        (
            "spacing.baseValue",
            OptValue::Num(DEFAULT_SUBGRAPH_SPACING_BASE_VALUE),
        ),
        (
            "elk.layered.spacing.edgeNodeBetweenLayers",
            OptValue::Num(30.0),
        ),
        ("elk.spacing.edgeEdge", OptValue::Num(20.0)),
        (
            "spacing.nodeNode",
            OptValue::Num(DEFAULT_SUBGRAPH_NODE_SPACING),
        ),
        (
            "elk.padding",
            OptValue::Str(format!(
                "[top={p},left={p},bottom={p},right={p}]",
                p = js(SUBGRAPH_PADDING)
            )),
        ),
        (
            "nodeLabels.placement",
            OptValue::str("[H_CENTER V_TOP, INSIDE]"),
        ),
        (
            "elk.layered.mergeEdges",
            elk_config
                .and_then(|c| c.merge_edges)
                .map_or(OptValue::Undefined, OptValue::Bool),
        ),
        (
            "elk.layered.nodePlacement.bk.fixedAlignment",
            OptValue::str(
                elk_config
                    .and_then(|c| c.node_placement_alignment.as_deref())
                    .unwrap_or(preset.alignment),
            ),
        ),
        (
            "elk.layered.nodePlacement.strategy",
            OptValue::str(
                elk_config
                    .and_then(|c| c.node_placement_strategy.as_deref())
                    .unwrap_or(preset.container_placement),
            ),
        ),
        (
            "elk.layered.cycleBreaking.strategy",
            OptValue::str(
                elk_config
                    .and_then(|c| c.cycle_breaking_strategy.as_deref())
                    .unwrap_or(preset.cycle_breaking),
            ),
        ),
        (
            "elk.layered.nodePlacement.networkSimplex.nodeFlexibility",
            OptValue::str("PORT_POSITION"),
        ),
        (
            "elk.spacing.portsSurrounding",
            OptValue::str(PORTS_SURROUNDING),
        ),
    ] {
        layout_options.set(k, v);
    }

    let algo = resolve_container_algorithm(node.metadata_algorithm.as_deref());
    if let Some(algo) = algo {
        let pad_top = label_h + CONTAINER_PADDING;
        layout_options.set(
            "nodeSize.constraints",
            OptValue::str("[MINIMUM_SIZE, NODE_LABELS]"),
        );
        layout_options.set(
            "nodeSize.minimum",
            OptValue::Str(format!(
                "({}, {})",
                js(min_width),
                js(pad_top + CONTAINER_PADDING)
            )),
        );
        layout_options.set("elk.algorithm", OptValue::str(algo));
        layout_options.set("elk.hierarchyHandling", OptValue::str("SEPARATE_CHILDREN"));
        layout_options.set("elk.aspectRatio", OptValue::str("2.0"));
        layout_options.set("elk.contentAlignment", OptValue::str("H_CENTER V_TOP"));
        layout_options.set("elk.expandNodes", OptValue::str("true"));
        layout_options.set(
            "elk.padding",
            OptValue::Str(format!(
                "[top={},left={c},bottom={c},right={c}]",
                js(pad_top),
                c = js(CONTAINER_PADDING)
            )),
        );
        if algo == "elk.rectpacking" {
            let rect_pad_top = label_h + RECTPACKING_CONTAINER_PADDING;
            layout_options.assign(&rectpacking_options());
            layout_options.set(
                "elk.padding",
                OptValue::Str(format!(
                    "[top={},left={c},bottom={c},right={c}]",
                    js(rect_pad_top),
                    c = js(RECTPACKING_CONTAINER_PADDING)
                )),
            );
            layout_options.set(
                "nodeSize.minimum",
                OptValue::Str(format!(
                    "({}, {})",
                    js(min_width),
                    js(rect_pad_top + RECTPACKING_CONTAINER_PADDING)
                )),
            );
        }
    } else if let Some(dir) = node.dir.as_deref().filter(|d| !d.is_empty()) {
        layout_options.set("elk.algorithm", OptValue::opt_str(algorithm));
        layout_options.set(
            "elk.direction",
            OptValue::str(dir2_elk_direction(Some(dir))),
        );
        layout_options.set("elk.hierarchyHandling", OptValue::str("SEPARATE_CHILDREN"));
    }

    layout_options.assign(&subgraph_experiment_overrides());
    layout_options
}

/// `findCyclicEntryNodes`: the ids of the nodes to constrain to the first
/// layer, one per source-less component of each container.
pub(crate) fn find_cyclic_entry_nodes(
    nodes: &[(String, Option<String>)],
    edges: &[(Option<String>, Option<String>)],
) -> Vec<String> {
    let mut entries: Vec<String> = Vec::new();
    let mut groups: Vec<(Option<&str>, Vec<&str>)> = Vec::new();
    for (id, parent_id) in nodes {
        let parent = parent_id.as_deref();
        match groups.iter_mut().find(|(p, _)| *p == parent) {
            Some((_, group)) => group.push(id),
            None => groups.push((parent, vec![id])),
        }
    }

    for (_, ids) in &groups {
        let in_set = |id: &str| ids.contains(&id);
        let mut in_degree: HashMap<&str, usize> = ids.iter().map(|&id| (id, 0)).collect();
        let mut neighbors: HashMap<&str, Vec<&str>> =
            ids.iter().map(|&id| (id, Vec::new())).collect();
        let mut internal_edges: Vec<(&str, &str)> = Vec::new();
        for (source, target) in edges {
            let (Some(source), Some(target)) = (source.as_deref(), target.as_deref()) else {
                continue;
            };
            if source.is_empty() || target.is_empty() || source == target {
                continue;
            }
            if !in_set(source) || !in_set(target) {
                continue;
            }
            let source = *ids.iter().find(|&&i| i == source).unwrap();
            let target = *ids.iter().find(|&&i| i == target).unwrap();
            *in_degree.entry(target).or_insert(0) += 1;
            neighbors.get_mut(source).unwrap().push(target);
            neighbors.get_mut(target).unwrap().push(source);
            internal_edges.push((source, target));
        }

        let mut component: HashMap<&str, usize> = HashMap::new();
        let mut component_count = 0;
        for &id in ids {
            if component.contains_key(id) {
                continue;
            }
            let mut stack = vec![id];
            component.insert(id, component_count);
            while let Some(current) = stack.pop() {
                for &next in &neighbors[current] {
                    if !component.contains_key(next) {
                        component.insert(next, component_count);
                        stack.push(next);
                    }
                }
            }
            component_count += 1;
        }

        let mut has_source = vec![false; component_count];
        for &id in ids {
            if in_degree.get(id).copied().unwrap_or(0) == 0 {
                has_source[component[id]] = true;
            }
        }
        if !has_source.contains(&false) {
            continue;
        }

        let mut forward: HashMap<&str, Vec<&str>> =
            ids.iter().map(|&id| (id, Vec::new())).collect();
        let mut residual_in_degree: HashMap<&str, usize> = ids.iter().map(|&id| (id, 0)).collect();
        let reaches = |forward: &HashMap<&str, Vec<&str>>, from: &str, to: &str| -> bool {
            let mut seen: Vec<&str> = vec![from];
            let mut stack = vec![from];
            while let Some(current) = stack.pop() {
                if current == to {
                    return true;
                }
                for &next in &forward[current] {
                    if !seen.contains(&next) {
                        seen.push(next);
                        stack.push(next);
                    }
                }
            }
            false
        };
        for &(source, target) in &internal_edges {
            if reaches(&forward, target, source) {
                continue;
            }
            forward.get_mut(source).unwrap().push(target);
            *residual_in_degree.entry(target).or_insert(0) += 1;
        }

        let mut nominated = vec![false; component_count];
        for &id in ids {
            let c = component[id];
            if !has_source[c] && !nominated[c] && residual_in_degree.get(id) == Some(&0) {
                if !entries.iter().any(|e| e == id) {
                    entries.push(id.to_string());
                }
                nominated[c] = true;
            }
        }
    }
    entries
}

/// `applyCyclicEntryConstraint`.
fn apply_cyclic_entry_constraint(data: &LayoutData, state: &mut ElkLayoutState) {
    if !data
        .elk
        .as_ref()
        .and_then(|c| c.keep_entry_node_on_top)
        .unwrap_or(false)
    {
        return;
    }
    let nodes: Vec<(String, Option<String>)> = data
        .nodes
        .iter()
        .map(|n| (n.id.clone(), n.parent_id.clone()))
        .collect();
    let edges: Vec<(Option<String>, Option<String>)> = data
        .edges
        .iter()
        .map(|e| (e.start.clone(), e.end.clone()))
        .collect();
    for id in find_cyclic_entry_nodes(&nodes, &edges) {
        if let Some(i) = state.db(&id) {
            let opts = state.nodes[i]
                .layout_options
                .get_or_insert_with(Default::default);
            opts.set(
                "elk.layered.layering.layerConstraint",
                OptValue::str("FIRST"),
            );
        }
    }
}

// ----- presets --------------------------------------------------------------

/// An entry of `ELK_PRESETS`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ElkPreset {
    pub layering: &'static str,
    pub placement: &'static str,
    pub container_placement: &'static str,
    pub alignment: &'static str,
    pub cycle_breaking: &'static str,
}

/// `resolveElkPreset`: the named preset, or `default`.
pub(crate) fn resolve_elk_preset(name: Option<&str>) -> ElkPreset {
    match name {
        Some("legacy") => ElkPreset {
            layering: "NETWORK_SIMPLEX",
            placement: "BRANDES_KOEPF",
            container_placement: "BRANDES_KOEPF",
            alignment: "NONE",
            cycle_breaking: "GREEDY",
        },
        Some("modelOrder") => ElkPreset {
            layering: "NETWORK_SIMPLEX",
            placement: "NETWORK_SIMPLEX",
            container_placement: "BRANDES_KOEPF",
            alignment: "NONE",
            cycle_breaking: "GREEDY_MODEL_ORDER",
        },
        Some("depthFirst") => ElkPreset {
            layering: "NETWORK_SIMPLEX",
            placement: "NETWORK_SIMPLEX",
            container_placement: "BRANDES_KOEPF",
            alignment: "NONE",
            cycle_breaking: "DEPTH_FIRST",
        },
        _ => ElkPreset {
            layering: "NETWORK_SIMPLEX",
            placement: "BRANDES_KOEPF",
            container_placement: "BRANDES_KOEPF",
            alignment: "BALANCED",
            cycle_breaking: "DEPTH_FIRST",
        },
    }
}

/// `createRootElkGraph`.
fn create_root_elk_graph(
    data: &LayoutData,
    algorithm: Option<&str>,
    root_layout_options: Option<&LayoutOptions>,
) -> ElkGraphJson {
    let elk = data.elk.as_ref();
    let preset = resolve_elk_preset(elk.and_then(|c| c.preset.as_deref()));
    let s = |v: Option<&String>, d: &str| OptValue::str(v.map_or(d, String::as_str));
    let b = |v: Option<bool>| v.map_or(OptValue::Undefined, OptValue::Bool);
    let mut layout_options = LayoutOptions(
        vec![
            ("elk.hierarchyHandling", OptValue::str("INCLUDE_CHILDREN")),
            ("elk.algorithm", OptValue::opt_str(algorithm)),
            (
                "elk.layered.nodePlacement.strategy",
                s(
                    elk.and_then(|c| c.node_placement_strategy.as_ref()),
                    preset.placement,
                ),
            ),
            (
                "elk.layered.nodePlacement.bk.fixedAlignment",
                s(
                    elk.and_then(|c| c.node_placement_alignment.as_ref()),
                    preset.alignment,
                ),
            ),
            ("elk.layered.mergeEdges", b(elk.and_then(|c| c.merge_edges))),
            ("elk.direction", OptValue::str("DOWN")),
            ("spacing.baseValue", OptValue::Num(40.0)),
            (
                "elk.layered.crossingMinimization.forceNodeModelOrder",
                b(elk.and_then(|c| c.force_node_model_order)),
            ),
            (
                "elk.layered.considerModelOrder.strategy",
                OptValue::opt_str(elk.and_then(|c| c.consider_model_order.as_deref())),
            ),
            ("elk.layered.unnecessaryBendpoints", OptValue::Bool(true)),
            (
                "elk.layered.cycleBreaking.strategy",
                s(
                    elk.and_then(|c| c.cycle_breaking_strategy.as_ref()),
                    preset.cycle_breaking,
                ),
            ),
            (
                "elk.layered.layering.strategy",
                s(
                    elk.and_then(|c| c.layering_strategy.as_ref()),
                    preset.layering,
                ),
            ),
            (
                "elk.layered.layering.coffmanGraham.layerBound",
                elk.and_then(|c| c.layering_layer_bound)
                    .map_or(OptValue::Undefined, OptValue::Num),
            ),
            (
                "elk.layered.wrapping.multiEdge.improveCuts",
                OptValue::Bool(true),
            ),
            (
                "elk.layered.wrapping.multiEdge.improveWrappedEdges",
                OptValue::Bool(true),
            ),
            (
                "elk.layered.edgeRouting.selfLoopDistribution",
                OptValue::str("EQUALLY"),
            ),
            ("elk.layered.mergeHierarchyEdges", OptValue::Bool(true)),
            (
                "elk.spacing.portsSurrounding",
                OptValue::str(PORTS_SURROUNDING),
            ),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect(),
    );

    if algorithm == Some("elk.rectpacking") {
        layout_options.assign(&rectpacking_options());
        layout_options.set("elk.contentAlignment", OptValue::str("H_CENTER V_TOP"));
        layout_options.set(
            "elk.padding",
            OptValue::str("[top=15,left=15,bottom=15,right=15]"),
        );
    }
    if let Some(root) = root_layout_options {
        layout_options.assign(root);
    }
    layout_options.assign(&placement_options());
    layout_options.assign(&edge_routing_options());
    layout_options.assign(&root_experiment_overrides());

    ElkGraphJson {
        layout_options,
        children: Vec::new(),
        edges: Vec::new(),
    }
}

// ----- building the graph ---------------------------------------------------

/// `addSubGraphs`: the subgraph tree.
fn add_sub_graphs(nodes: &[Node]) -> TreeData {
    let mut tree = TreeData::default();
    for subgraph in nodes.iter().filter(|n| n.is_group) {
        for node in nodes
            .iter()
            .filter(|n| n.parent_id.as_deref() == Some(subgraph.id.as_str()))
        {
            tree.parent_by_id
                .insert(node.id.clone(), subgraph.id.clone());
            tree.children_by_id
                .entry(subgraph.id.clone())
                .or_default()
                .push(node.id.clone());
        }
    }
    tree
}

/// `addVertices`: adds the nodes whose parent is `parent_id` under `parent`.
fn add_vertices(
    data: &LayoutData,
    state: &mut ElkLayoutState,
    parent: Option<usize>,
    parent_id: Option<&str>,
) {
    for (index, node) in data.nodes.iter().enumerate() {
        if node.parent_id.as_deref() == parent_id {
            add_vertex(data, state, parent, index);
        }
    }
}

/// `addVertex`.
fn add_vertex(data: &LayoutData, state: &mut ElkLayoutState, parent: Option<usize>, index: usize) {
    let node = &data.nodes[index];
    let child = create_elk_node(node, index);
    let c = state.nodes.len();
    state.nodes.push(child);
    match parent {
        Some(p) => state.nodes[p].children.get_or_insert_with(Vec::new).push(c),
        None => state.elk_graph.children.push(c),
    }
    state.node_db.insert(node.id.clone(), c);
    if node.is_group {
        state.nodes[c].children = Some(Vec::new());
        add_vertices(data, state, Some(c), Some(&node.id));
        state.nodes[c].label_data = Some(get_measured_label_data(node, data));
    }
}

/// `createElkNode`: a copy of the layout node.
fn create_elk_node(node: &Node, index: usize) -> NodeWithVertex {
    let mut child = NodeWithVertex {
        id: node.id.clone(),
        layout_index: index,
        parent_id: node.parent_id.clone(),
        is_group: node.is_group,
        shape: node.shape.clone(),
        label: node.label.clone(),
        padding: node.padding,
        dir: node.dir.clone(),
        metadata_algorithm: node.metadata_algorithm.clone(),
        x: node.x,
        y: node.y,
        width: node.width,
        height: node.height,
        label_data: node.label_data,
        labels: node.labels.clone(),
        layout_options: node.layout_options.clone(),
        ..NodeWithVertex::default()
    };
    if node.is_group {
        child.children = Some(Vec::new());
    } else {
        child.width = Some(node.width.unwrap_or(0.0));
        child.height = Some(node.height.unwrap_or(0.0));
        if node.spread_ports {
            spread_ports(&mut child);
        }
    }
    child
}

/// `spreadPorts`: ELK packs a fixed-size node's implicit ports around the
/// middle of a side; CENTER alignment spreads them as far as the side allows.
fn spread_ports(node: &mut NodeWithVertex) {
    node.layout_options
        .get_or_insert_with(Default::default)
        .set("elk.portAlignment.default", OptValue::str("CENTER"));
}

/// `getMeasuredLabelData`.
fn get_measured_label_data(node: &Node, data: &LayoutData) -> LabelData {
    if let Some(existing) = node.label_data {
        return existing;
    }
    let wrapping_width = node.wrapping_width.or(data.flowchart_wrapping_width);
    if let Some(bbox) = node.label_bbox {
        return LabelData {
            width: bbox.width,
            height: js_max(0.0, bbox.height - 2.0),
            wrapping_width,
        };
    }
    LabelData {
        width: 0.0,
        height: 0.0,
        wrapping_width,
    }
}

/// The algorithm Mermaid lays the root out with (`elkContext.algorithm`).
fn context_algorithm(data: &LayoutData) -> Option<&str> {
    data.algorithm.as_deref()
}

/// `addEdgesToElkGraph`.
fn add_edges_to_elk_graph(data: &LayoutData, state: &mut ElkLayoutState) {
    let root_algorithm = match data
        .root_layout_options
        .as_ref()
        .and_then(|o| o.get("elk.algorithm"))
    {
        Some(OptValue::Str(s)) => Some(s.as_str()),
        _ => None,
    };
    let layered = root_algorithm
        .or(context_algorithm(data))
        .unwrap_or("elk.layered")
        == "elk.layered";
    for (index, edge) in data.edges.iter().enumerate() {
        let source = edge.start.clone().unwrap_or_default();
        let target = edge.end.clone().unwrap_or_default();
        let both = edge.start.as_deref().is_some_and(|s| state.db(s).is_some())
            && edge.end.as_deref().is_some_and(|s| state.db(s).is_some());
        let mut labels = vec![ElkLabelJson {
            text: Some(edge.label.clone().unwrap_or_default()),
            width: edge.width.unwrap_or(0.0),
            height: edge.height.unwrap_or(0.0),
            org_size: Some(Size {
                width: edge.width.unwrap_or(0.0),
                height: edge.height.unwrap_or(0.0),
            }),
            terminal: None,
            layout_options: LayoutOptions(vec![
                ("edgeLabels.inline".into(), OptValue::str("true")),
                ("edgeLabels.placement".into(), OptValue::str("CENTER")),
            ]),
            x: 0.0,
            y: 0.0,
        }];
        if layered {
            labels.extend(terminal_elk_labels(edge));
        }
        state.elk_graph.edges.push(ElkEdgeJson {
            layout_index: index,
            id: edge.id.clone(),
            sources: vec![source],
            targets: vec![target],
            source_id: if both { edge.start.clone() } else { None },
            target_id: if both { edge.end.clone() } else { None },
            start: edge.start.clone(),
            end: edge.end.clone(),
            labels,
            layout_reversed: false,
            sections: Vec::new(),
        });
    }
}

/// `TERMINAL_LABEL_MARKER_CLEARANCE`.
const TERMINAL_LABEL_MARKER_CLEARANCE: f64 = 6.0;

/// `terminalElkLabels`: the terminal labels as ELK TAIL/HEAD labels.
fn terminal_elk_labels(edge: &Edge) -> Vec<ElkLabelJson> {
    let text = |key: TerminalLabelKey| match key {
        TerminalLabelKey::StartLeft => edge.start_label_left.clone(),
        TerminalLabelKey::StartRight => edge.start_label_right.clone(),
        TerminalLabelKey::EndLeft => edge.end_label_left.clone(),
        TerminalLabelKey::EndRight => edge.end_label_right.clone(),
    };
    edge.terminal_label_sizes
        .iter()
        .flatten()
        .map(|&(key, size)| {
            let at_start = key.at_start();
            let marker = if at_start {
                edge.arrow_type_start.as_deref()
            } else {
                edge.arrow_type_end.as_deref()
            };
            let pad = match marker {
                Some(m) if !m.is_empty() && m != "none" => TERMINAL_LABEL_MARKER_CLEARANCE,
                _ => 0.0,
            };
            ElkLabelJson {
                text: text(key),
                width: size.width + 2.0 * pad,
                height: size.height + 2.0 * pad,
                org_size: None,
                terminal: Some(key),
                layout_options: LayoutOptions(vec![(
                    "edgeLabels.placement".into(),
                    OptValue::str(if at_start { "TAIL" } else { "HEAD" }),
                )]),
                x: 0.0,
                y: 0.0,
            }
        })
        .collect()
}

/// `configureSubgraphNodes`.
fn configure_subgraph_nodes(data: &LayoutData, state: &mut ElkLayoutState) {
    for n in &data.nodes {
        let Some(i) = state.db(&n.id) else {
            continue;
        };
        if !state
            .parent_lookup_db
            .children_by_id
            .contains_key(&state.nodes[i].id)
        {
            continue;
        }
        let node = &mut state.nodes[i];
        node.labels = Some(vec![NodeLabel {
            text: node.label.clone(),
            width: node.label_data.map_or(50.0, |l| l.width),
            height: node.label_data.map_or(50.0, |l| l.height),
            x: None,
            y: None,
        }]);
        node.layout_options = Some(build_subgraph_layout_options(
            node,
            data.elk.as_ref(),
            context_algorithm(data),
        ));
        node.x = None;
        node.y = None;
        node.width = None;
        node.height = None;
    }
}

/// `configureCrossHierarchyEdges`.
fn configure_cross_hierarchy_edges(state: &mut ElkLayoutState) {
    for e in 0..state.elk_graph.edges.len() {
        let source = state.elk_graph.edges[e].sources[0].clone();
        let target = state.elk_graph.edges[e].targets[0].clone();
        let (Some(s), Some(t)) = (state.db(&source), state.db(&target)) else {
            continue;
        };
        if state.nodes[s].parent_id != state.nodes[t].parent_id {
            let ancestor_id = find_common_ancestor(&source, &target, &state.parent_lookup_db);
            set_include_children_policy(state, &source, &ancestor_id);
            set_include_children_policy(state, &target, &ancestor_id);
        }
    }
}

/// `setIncludeChildrenPolicy`.
fn set_include_children_policy(state: &mut ElkLayoutState, node_id: &str, ancestor_id: &str) {
    let Some(i) = state.db(node_id) else {
        return;
    };
    let title_options = group_title_size_options(&state.nodes[i]);
    let node = &mut state.nodes[i];
    let opts = node.layout_options.get_or_insert_with(Default::default);
    if opts.is("elk.hierarchyHandling", "SEPARATE_CHILDREN")
        && resolve_container_algorithm(node.metadata_algorithm.as_deref()).is_some()
    {
        clear_container_algorithm_options(opts);
        opts.assign(&title_options);
    }
    opts.set("elk.hierarchyHandling", OptValue::str("INCLUDE_CHILDREN"));
    if node.id != ancestor_id {
        if let Some(parent) = node.parent_id.clone().filter(|p| !p.is_empty()) {
            set_include_children_policy(state, &parent, ancestor_id);
        }
    }
}

fn edge_ends(state: &ElkLayoutState) -> Vec<EdgeEnds> {
    state
        .elk_graph
        .edges
        .iter()
        .map(|e| EdgeEnds {
            source: e.sources[0].clone(),
            target: e.targets[0].clone(),
        })
        .collect()
}

/// `reverseSubgraphFeedbackEdges`.
fn reverse_subgraph_feedback_edges(state: &mut ElkLayoutState) {
    let flags = find_subgraph_feedback_edges(&edge_ends(state), &state.parent_lookup_db);
    for (edge, flag) in state.elk_graph.edges.iter_mut().zip(flags) {
        if flag {
            std::mem::swap(&mut edge.sources, &mut edge.targets);
            edge.layout_reversed = true;
        }
    }
}

/// `spreadCrowdedArrowheads`: CENTER port alignment for every node whose
/// arrowheads ELK would otherwise stack.
fn spread_crowded_arrowheads(data: &LayoutData, state: &mut ElkLayoutState) {
    let crowded = super::spread_arrowheads::nodes_to_spread_ports(
        &data.nodes,
        &data.edges,
        &state.elk_graph.edges,
        data.direction.as_deref(),
        &state.parent_lookup_db,
        PORTS_SURROUNDING_MARGIN,
    );
    for id in crowded {
        if let Some(&i) = state.node_db.get(&id) {
            spread_ports(&mut state.nodes[i]);
        }
    }
}

/// `orderEdgesByNesting`.
fn order_edges_by_nesting(state: &mut ElkLayoutState) {
    let order = order_nested_edge_ends(&edge_ends(state), &state.parent_lookup_db);
    let edges = std::mem::take(&mut state.elk_graph.edges);
    state.elk_graph.edges = order.into_iter().map(|i| edges[i].clone()).collect();
}

/// `buildElkGraphFromLayoutData`.
pub(crate) fn build_elk_graph_from_layout_data(data: &LayoutData) -> ElkLayoutState {
    let mut state = ElkLayoutState {
        elk_graph: create_root_elk_graph(
            data,
            context_algorithm(data),
            data.root_layout_options.as_ref(),
        ),
        ..ElkLayoutState::default()
    };
    let dir = data.direction.as_deref().unwrap_or("DOWN");
    state.elk_graph.layout_options.set(
        "elk.direction",
        OptValue::str(dir2_elk_direction(Some(dir))),
    );

    state.parent_lookup_db = add_sub_graphs(&data.nodes);
    add_vertices(data, &mut state, None, None);
    add_edges_to_elk_graph(data, &mut state);
    configure_subgraph_nodes(data, &mut state);
    configure_cross_hierarchy_edges(&mut state);
    if data.elk.as_ref().and_then(|c| c.orient_feedback_edges) != Some(false) {
        reverse_subgraph_feedback_edges(&mut state);
    }
    spread_crowded_arrowheads(data, &mut state);
    order_edges_by_nesting(&mut state);
    apply_cyclic_entry_constraint(data, &mut state);
    state
}

// ----- running the layout -----------------------------------------------------

/// `runElkLayoutCore`: builds the ELK graph, lays it out with ELK Layered and
/// writes the result onto `data`. Fails when the graph asks for an algorithm
/// other than ELK Layered, or names an edge end that is not a node.
pub(crate) fn run_elk_layout_core(data: &mut LayoutData) -> Result<ElkLayoutState, String> {
    let mut state = build_elk_graph_from_layout_data(data);
    super::elk_input::run_elk(&mut state)?;
    finish_elk_layout(data, &mut state);
    Ok(state)
}

/// The part of [`run_elk_layout_core`] after ELK ran: `applyElkLayoutResult`
/// and `orderNodesForElkPaint`, on a `state` holding the ELK result.
pub(crate) fn finish_elk_layout(data: &mut LayoutData, state: &mut ElkLayoutState) {
    apply_elk_layout_result(data, state);
    order_nodes_for_elk_paint(&mut data.nodes);
}

/// The whole ELK layout of Mermaid's `render`: [`run_elk_layout_core`].
/// Call [`prepare_layout`] first when the edges still lack their render
/// fields.
pub(crate) fn layout(data: &mut LayoutData) -> Result<(), String> {
    run_elk_layout_core(data).map(|_| ())
}

/// `orderNodesForElkPaint`: groups first, outermost first.
fn order_nodes_for_elk_paint(nodes: &mut [Node]) {
    let node_by_id: HashMap<&str, usize> = nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.id.as_str(), i))
        .collect();
    let depths: Vec<usize> = (0..nodes.len())
        .map(|i| get_group_depth(nodes, i, &node_by_id))
        .collect();
    let mut order: Vec<usize> = (0..nodes.len()).collect();
    order.sort_by(|&a, &b| {
        let (na, nb) = (&nodes[a], &nodes[b]);
        if na.is_group != nb.is_group {
            return if na.is_group {
                std::cmp::Ordering::Less
            } else {
                std::cmp::Ordering::Greater
            };
        }
        if na.is_group && nb.is_group {
            return depths[a].cmp(&depths[b]);
        }
        std::cmp::Ordering::Equal
    });
    let sorted: Vec<Node> = order.iter().map(|&i| nodes[i].clone()).collect();
    for (slot, node) in nodes.iter_mut().zip(sorted) {
        *slot = node;
    }
}

/// `getGroupDepth`.
fn get_group_depth(nodes: &[Node], i: usize, node_by_id: &HashMap<&str, usize>) -> usize {
    let mut depth = 0;
    let mut visited: Vec<&str> = Vec::new();
    let mut parent_id = nodes[i].parent_id.as_deref();
    while let Some(pid) = parent_id.filter(|p| !p.is_empty() && !visited.contains(p)) {
        visited.push(pid);
        let Some(&parent) = node_by_id.get(pid) else {
            break;
        };
        if !nodes[parent].is_group {
            break;
        }
        depth += 1;
        parent_id = nodes[parent].parent_id.as_deref();
    }
    depth
}

/// `applyElkLayoutResult`.
fn apply_elk_layout_result(data: &mut LayoutData, state: &mut ElkLayoutState) {
    let node_by_id = last_index_by_id(data.nodes.iter().map(|n| n.id.as_str()));
    let roots = state.elk_graph.children.clone();
    apply_elk_node_positions(&roots, state, data, &node_by_id, 0.0, 0.0, 0);
    even_group_frames(&roots, state, data, &node_by_id);
    apply_elk_edge_layout(data, state);
}

/// `new Map(items.map(i => [i.id, i]))`: the last index of each id.
fn last_index_by_id<'a>(ids: impl Iterator<Item = &'a str>) -> HashMap<String, usize> {
    let mut map = HashMap::new();
    for (i, id) in ids.enumerate() {
        map.insert(id.to_string(), i);
    }
    map
}

/// `collectDescendantIds`.
fn collect_descendant_ids(state: &ElkLayoutState, node: usize, into: &mut Vec<String>) {
    for &child in state.nodes[node].children.iter().flatten() {
        if !into.contains(&state.nodes[child].id) {
            into.push(state.nodes[child].id.clone());
        }
        collect_descendant_ids(state, child, into);
    }
}

/// `internalEdgePoints`.
fn internal_edge_points(state: &ElkLayoutState, descendants: &[String], group_id: &str) -> Vec<P> {
    let mut points = Vec::new();
    for edge in &state.elk_graph.edges {
        let source = &edge.sources[0];
        let target = &edge.targets[0];
        let is_internal = descendants.contains(source) && descendants.contains(target);
        let attaches_at_start = source == group_id;
        let attaches_at_end = target == group_id;
        if !is_internal && !attaches_at_start && !attaches_at_end {
            continue;
        }
        let offset = calc_offset(source, target, state);
        for section in &edge.sections {
            let section_points: Vec<Option<P>> = if is_internal {
                std::iter::once(section.start_point)
                    .chain(section.bend_points.iter().copied())
                    .chain(std::iter::once(section.end_point))
                    .map(Some)
                    .collect()
            } else {
                vec![
                    attaches_at_start.then_some(section.start_point),
                    attaches_at_end.then_some(section.end_point),
                ]
            };
            for p in section_points.into_iter().flatten() {
                points.push(P {
                    x: p.x + offset.x,
                    y: p.y + offset.y,
                });
            }
        }
    }
    points
}

fn truthy(v: Option<f64>) -> bool {
    v.is_some_and(|v| v != 0.0 && !v.is_nan())
}

/// `evenGroupFrames`: pulls each group's frame in to `SUBGRAPH_PADDING` from
/// its contents on the left, right and bottom.
fn even_group_frames(
    elk_nodes: &[usize],
    state: &mut ElkLayoutState,
    data: &mut LayoutData,
    node_by_id: &HashMap<String, usize>,
) {
    for &elk_node in elk_nodes {
        if !state.nodes[elk_node].is_group {
            continue;
        }
        let children = state.nodes[elk_node].children.clone().unwrap_or_default();
        even_group_frames(&children, state, data, node_by_id);

        let elk_id = state.nodes[elk_node].id.clone();
        let Some(group) = state.db(&elk_id) else {
            continue;
        };
        let boxes: Vec<usize> = children
            .iter()
            .filter_map(|c| state.db(&state.nodes[*c].id))
            .filter(|&b| {
                let n = &state.nodes[b];
                n.offset.is_some() && truthy(n.width) && truthy(n.height)
            })
            .collect();
        if state.nodes[group].offset.is_none() || boxes.is_empty() {
            continue;
        }

        let mut descendants = Vec::new();
        collect_descendant_ids(state, elk_node, &mut descendants);
        let lane = internal_edge_points(state, &descendants, &elk_id);
        let off = |b: usize| state.nodes[b].offset.unwrap();
        let w = |b: usize| state.nodes[b].width.unwrap();
        let h = |b: usize| state.nodes[b].height.unwrap();
        let xs: Vec<f64> = boxes
            .iter()
            .map(|&b| off(b).pos_x)
            .chain(boxes.iter().map(|&b| off(b).pos_x + w(b)))
            .chain(lane.iter().map(|p| p.x))
            .collect();
        let ys: Vec<f64> = boxes
            .iter()
            .map(|&b| off(b).pos_y)
            .chain(boxes.iter().map(|&b| off(b).pos_y + h(b)))
            .chain(lane.iter().map(|p| p.y))
            .collect();
        let min = |v: &[f64]| v.iter().copied().fold(f64::INFINITY, js_min);
        let max = |v: &[f64]| v.iter().copied().fold(f64::NEG_INFINITY, js_max);

        let origin = state.nodes[group].offset.unwrap();
        let group_width = state.nodes[group].width.unwrap_or(f64::NAN);
        let group_height = state.nodes[group].height.unwrap_or(f64::NAN);
        let left = js_max(origin.pos_x, min(&xs) - SUBGRAPH_PADDING);
        let right = js_min(origin.pos_x + group_width, max(&xs) + SUBGRAPH_PADDING);
        let bottom = js_min(origin.pos_y + group_height, max(&ys) + SUBGRAPH_PADDING);
        let top = origin.pos_y;

        let label_floor = group_title_width(&state.nodes[elk_node]);
        let mut x = left;
        let mut width = right - left;
        if width < label_floor {
            x -= (label_floor - width) / 2.0;
            width = label_floor;
            let orig_right = origin.pos_x + group_width;
            x = js_max(origin.pos_x, js_min(x, orig_right - width));
            width = js_min(width, group_width);
        }
        let height = bottom - top;
        if height <= 0.0 || width <= 0.0 {
            continue;
        }

        let g = &mut state.nodes[group];
        if g.elk_origin.is_none() {
            g.elk_origin = Some((origin.pos_x, origin.pos_y));
        }
        let offset = g.offset.as_mut().unwrap();
        offset.pos_x = x;
        offset.width = width;
        offset.height = height;
        g.width = Some(width);
        g.height = Some(height);
        g.x = Some(x + width / 2.0);
        g.y = Some(top + height / 2.0);
        let (gx, gy) = (g.x, g.y);

        if let Some(&li) = node_by_id.get(&elk_id) {
            let layout_node = &mut data.nodes[li];
            layout_node.x = gx;
            layout_node.y = gy;
            layout_node.width = Some(width);
            layout_node.height = Some(height);
        }
    }
}

/// `applyElkNodePositions`.
fn apply_elk_node_positions(
    node_array: &[usize],
    state: &mut ElkLayoutState,
    data: &mut LayoutData,
    node_by_id: &HashMap<String, usize>,
    rel_x: f64,
    rel_y: f64,
    depth: usize,
) {
    for &node in node_array {
        let r = state.nodes[node].result.unwrap_or_default();
        let label_width = match &state.nodes[node].labels {
            Some(labels) => labels
                .first()
                .map(|l| l.width)
                .filter(|w| *w != 0.0 && !w.is_nan())
                .unwrap_or(0.0),
            None => 0.0,
        };
        let width = js_max(r.width, label_width);
        let offset = ElkNodeOffset {
            pos_x: r.x + rel_x,
            pos_y: r.y + rel_y,
            x: rel_x,
            y: rel_y,
            depth,
            width,
            height: r.height,
        };
        let graph_node = state.db(&state.nodes[node].id).unwrap_or(node);
        {
            let g = &mut state.nodes[graph_node];
            g.offset = Some(offset);
            g.x = Some(offset.pos_x + r.width / 2.0);
            g.y = Some(offset.pos_y + r.height / 2.0);
            g.width = Some(r.width);
            g.height = Some(r.height);
        }
        let (gx, gy) = (state.nodes[graph_node].x, state.nodes[graph_node].y);

        let n = &state.nodes[node];
        if let Some(&li) = node_by_id.get(&n.id) {
            let layout_node = &mut data.nodes[li];
            layout_node.x = gx;
            layout_node.y = gy;
            layout_node.width = Some(if n.is_group {
                js_max(r.width, n.label_data.map_or(0.0, |l| l.width))
            } else {
                r.width
            });
            layout_node.height = Some(r.height);
            layout_node.label_data = n.label_data;
            layout_node.labels = n.labels.clone();
        }

        if state.nodes[node].is_group {
            let children = state.nodes[node].children.clone().unwrap_or_default();
            apply_elk_node_positions(
                &children,
                state,
                data,
                node_by_id,
                offset.pos_x,
                offset.pos_y,
                depth + 1,
            );
        }
    }
}

// ----- terminal jogs ----------------------------------------------------------

const TERMINAL_JOG_MAX: f64 = 16.0;
const TERMINAL_RUN_MAX: f64 = 30.0;
const JOG_EPS: f64 = 0.01;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Axis {
    H,
    V,
}

/// `axisOf`.
fn axis_of(a: P, b: P) -> Option<Axis> {
    let dx = (b.x - a.x).abs();
    let dy = (b.y - a.y).abs();
    if dx > JOG_EPS && dy <= JOG_EPS {
        return Some(Axis::H);
    }
    if dy > JOG_EPS && dx <= JOG_EPS {
        return Some(Axis::V);
    }
    None
}

/// `StraightenedRun`: a run moved by `straightenFront`, before and after.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct StraightenedRun {
    pub old: (P, P),
    pub new: (P, P),
}

/// `straightenTerminalJogs`.
pub(crate) fn straighten_terminal_jogs(points: &[P]) -> Vec<P> {
    straighten_terminal_jogs_with_runs(points).0
}

/// `straightenTerminalJogsWithRuns`.
fn straighten_terminal_jogs_with_runs(points: &[P]) -> (Vec<P>, Vec<StraightenedRun>) {
    let mut runs = Vec::new();
    let mut pts = points.to_vec();
    if let Some((p, run)) = straighten_front(&pts) {
        pts = p;
        runs.push(run);
    }
    let reversed: Vec<P> = pts.iter().rev().copied().collect();
    if let Some((mut p, run)) = straighten_front(&reversed) {
        p.reverse();
        pts = p;
        runs.push(run);
    }
    (pts, runs)
}

/// `straightenFront`.
fn straighten_front(pts: &[P]) -> Option<(Vec<P>, StraightenedRun)> {
    if pts.len() < 5 {
        return None;
    }
    let (p0, p1, p2, p3) = (pts[0], pts[1], pts[2], pts[3]);
    let axis = axis_of(p0, p1)?;
    let cross = if axis == Axis::H { Axis::V } else { Axis::H };
    if axis_of(p2, p3) != Some(axis) || axis_of(p1, p2) != Some(cross) {
        return None;
    }
    if hypot(p1.x - p0.x, p1.y - p0.y) > TERMINAL_RUN_MAX {
        return None;
    }
    let jog = if axis == Axis::H {
        (p2.y - p1.y).abs()
    } else {
        (p2.x - p1.x).abs()
    };
    if !(JOG_EPS..=TERMINAL_JOG_MAX).contains(&jog) {
        return None;
    }
    let forward = if axis == Axis::H {
        js_sign(p1.x - p0.x) == js_sign(p3.x - p2.x)
    } else {
        js_sign(p1.y - p0.y) == js_sign(p3.y - p2.y)
    };
    if !forward {
        return None;
    }
    let mut last = 3;
    while last + 1 < pts.len() && axis_of(pts[last], pts[last + 1]) == Some(axis) {
        last += 1;
    }
    if last == pts.len() - 1 {
        return None;
    }
    let mut moved = pts.to_vec();
    for i in 2..=last {
        moved[i] = if axis == Axis::H {
            P {
                x: pts[i].x,
                y: p0.y,
            }
        } else {
            P {
                x: p0.x,
                y: pts[i].y,
            }
        };
    }
    let run = StraightenedRun {
        old: (pts[2], pts[last]),
        new: (moved[2], moved[last]),
    };
    moved.drain(1..3);
    Some((moved, run))
}

/// `segmentsCrossStrict`.
fn segments_cross_strict(a1: P, a2: P, b1: P, b2: P) -> bool {
    let side = |o: P, p: P, q: P| (p.x - o.x) * (q.y - o.y) - (p.y - o.y) * (q.x - o.x);
    let d1 = side(b1, b2, a1);
    let d2 = side(b1, b2, a2);
    let d3 = side(a1, a2, b1);
    let d4 = side(a1, a2, b2);
    ((d1 > 0.0 && d2 < 0.0) || (d1 < 0.0 && d2 > 0.0))
        && ((d3 > 0.0 && d4 < 0.0) || (d3 < 0.0 && d4 > 0.0))
}

/// `crossingCount`.
fn crossing_count(a: &[P], b: &[P]) -> usize {
    let mut n = 0;
    for i in 0..a.len().saturating_sub(1) {
        for j in 0..b.len().saturating_sub(1) {
            if segments_cross_strict(a[i], a[i + 1], b[j], b[j + 1]) {
                n += 1;
            }
        }
    }
    n
}

/// `paramOnSegment`.
fn param_on_segment(p: P, a: P, b: P) -> f64 {
    let abx = b.x - a.x;
    let aby = b.y - a.y;
    let len_sq = abx * abx + aby * aby;
    if len_sq == 0.0 {
        return 0.0;
    }
    js_max(
        0.0,
        js_min(1.0, ((p.x - a.x) * abx + (p.y - a.y) * aby) / len_sq),
    )
}

/// `pointAtParam`.
fn point_at_param(a: P, b: P, t: f64) -> P {
    P {
        x: a.x + t * (b.x - a.x),
        y: a.y + t * (b.y - a.y),
    }
}

/// `projectLabelOntoStraightenedRun`.
pub(crate) fn project_label_onto_straightened_run(label: P, runs: &[StraightenedRun]) -> Option<P> {
    let mut best: Option<(f64, P)> = None;
    for run in runs {
        let t = param_on_segment(label, run.old.0, run.old.1);
        let old_point = point_at_param(run.old.0, run.old.1, t);
        let dx = old_point.x - label.x;
        let dy = old_point.y - label.y;
        let dist_sq = dx * dx + dy * dy;
        if best.is_none_or(|(d, _)| dist_sq < d) {
            best = Some((dist_sq, point_at_param(run.new.0, run.new.1, t)));
        }
    }
    best.map(|(_, p)| p)
}

/// `Box`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct LBox {
    pub x1: f64,
    pub y1: f64,
    pub x2: f64,
    pub y2: f64,
}

/// `segmentHitsBox` (Liang-Barsky clip).
pub(crate) fn segment_hits_box(a: P, b: P, bx: &LBox) -> bool {
    let mut t0: f64 = 0.0;
    let mut t1: f64 = 1.0;
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    for (p, q) in [
        (-dx, a.x - bx.x1),
        (dx, bx.x2 - a.x),
        (-dy, a.y - bx.y1),
        (dy, bx.y2 - a.y),
    ] {
        if p == 0.0 {
            if q < 0.0 {
                return false;
            }
        } else if p < 0.0 {
            t0 = js_max(t0, q / p);
        } else {
            t1 = js_min(t1, q / p);
        }
    }
    t0 < t1
}

/// `labelBox`.
fn label_box(center: P, size: Size) -> LBox {
    LBox {
        x1: center.x - size.width / 2.0,
        y1: center.y - size.height / 2.0,
        x2: center.x + size.width / 2.0,
        y2: center.y + size.height / 2.0,
    }
}

fn nonzero(v: Option<f64>) -> Option<f64> {
    v.filter(|v| *v != 0.0 && !v.is_nan())
}

fn has_text(s: &Option<String>) -> bool {
    s.as_deref().is_some_and(|s| !s.is_empty())
}

/// The center label of an edge as `straightenEdgeTerminals` sees it.
fn center_label(edge: &Edge) -> Option<(P, Size)> {
    let (x, y) = (edge.x?, edge.y?);
    if !has_text(&edge.label) {
        return None;
    }
    let (w, h) = (nonzero(edge.width)?, nonzero(edge.height)?);
    Some((
        P { x, y },
        Size {
            width: w,
            height: h,
        },
    ))
}

/// `straightenEdgeTerminals`: straightens the port-to-channel step of every
/// edge where that buys no crossing and no label overlap. Returns the moved
/// runs of each changed edge.
pub(crate) fn straighten_edge_terminals(edges: &mut [Edge]) -> Vec<(usize, Vec<StraightenedRun>)> {
    let mut routes: Vec<Vec<P>> = edges
        .iter()
        .map(|e| e.points.clone().unwrap_or_default())
        .collect();
    let mut labels: Vec<Option<(P, Size)>> = edges.iter().map(center_label).collect();
    let covers = |route: &[P], label: Option<(P, Size)>| -> bool {
        let Some((centre, size)) = label else {
            return false;
        };
        let bx = label_box(centre, size);
        (0..route.len().saturating_sub(1)).any(|i| segment_hits_box(route[i], route[i + 1], &bx))
    };
    let overlaps = |a: Option<(P, Size)>, b: Option<(P, Size)>| -> bool {
        match (a, b) {
            (Some((ca, sa)), Some((cb, sb))) => {
                boxes_overlap(&label_box(ca, sa), &label_box(cb, sb))
            }
            _ => false,
        }
    };
    let mut changed = Vec::new();

    for index in 0..edges.len() {
        let original = routes[index].clone();
        if original.len() < 5 {
            continue;
        }
        let (candidate, runs) = straighten_terminal_jogs_with_runs(&original);
        if runs.is_empty() {
            continue;
        }
        let label = labels[index];
        let moved = label.and_then(|(c, _)| project_label_onto_straightened_run(c, &runs));
        let candidate_label = match (label, moved) {
            (Some((_, size)), Some(m)) => Some((m, size)),
            _ => label,
        };

        let mut before = 0;
        let mut after = 0;
        let mut covered_before = 0;
        let mut covered_after = 0;
        // A label landing on another label is never worth it, whatever it
        // clears.
        let mut collides = false;
        for (other, route) in routes.iter().enumerate() {
            if other == index || route.len() < 2 {
                continue;
            }
            before += crossing_count(&original, route);
            after += crossing_count(&candidate, route);
            covered_before +=
                usize::from(covers(route, label)) + usize::from(covers(&original, labels[other]));
            covered_after += usize::from(covers(route, candidate_label))
                + usize::from(covers(&candidate, labels[other]));
            collides |= overlaps(candidate_label, labels[other]) && !overlaps(label, labels[other]);
        }
        if after > before || covered_after > covered_before || collides {
            continue;
        }
        edges[index].points = Some(candidate.clone());
        routes[index] = candidate;
        labels[index] = candidate_label;
        changed.push((index, runs));
    }
    changed
}

// ----- edges ----------------------------------------------------------------

/// The `intersect` closure of the layout node a graph node was made from.
fn intersect_of(node: &Node) -> impl Fn(P) -> P + '_ {
    let bounds = Bounds {
        x: node.x.unwrap_or(f64::NAN),
        y: node.y.unwrap_or(f64::NAN),
        width: node.width.unwrap_or(f64::NAN),
        height: node.height.unwrap_or(f64::NAN),
    };
    move |p| {
        node.outline
            .intersect(bounds, p)
            .unwrap_or(P::new(f64::NAN, f64::NAN))
    }
}

/// Runs `f` with the `NodeLike` of the layout node `layout_index`.
fn with_node_like<R>(nodes: &[Node], layout_index: usize, f: impl FnOnce(NodeLike) -> R) -> R {
    let node = &nodes[layout_index];
    if node.outline.is_some() {
        let isect = intersect_of(node);
        f(Some(&isect))
    } else {
        f(None)
    }
}

/// `applyElkEdgeLayout`.
fn apply_elk_edge_layout(data: &mut LayoutData, state: &mut ElkLayoutState) {
    let edge_by_id = last_index_by_id(data.edges.iter().map(|e| e.id.as_str()));
    let straighten_edges = data.elk.as_ref().and_then(|c| c.straighten_edges) != Some(false);
    let mut terminal_label_ports: Vec<(usize, P, P)> = Vec::new();
    for edge in &mut data.edges {
        edge.terminal_label_centers = None;
    }

    // Alignment pre-pass.
    let layout_node_by_id = last_index_by_id(data.nodes.iter().map(|n| n.id.as_str()));
    let mut aligned_nodes: Vec<String> = Vec::new();
    for e in 0..state.elk_graph.edges.len() {
        let edge = &state.elk_graph.edges[e];
        if edge.sections.is_empty() {
            continue;
        }
        let (Some(start_node), Some(end_node)) =
            (state.db(&edge.sources[0]), state.db(&edge.targets[0]))
        else {
            continue;
        };
        let source_id = edge
            .start
            .clone()
            .or(edge.source_id.clone())
            .unwrap_or(edge.sources[0].clone());
        let target_id = edge
            .end
            .clone()
            .or(edge.target_id.clone())
            .unwrap_or(edge.targets[0].clone());
        let offset = calc_offset(&source_id, &target_id, state);
        let section = &state.elk_graph.edges[e].sections[0];
        let (sp, ep) = (section.start_point, section.end_point);
        if state.nodes[start_node].shape.as_deref() != Some("rect33") {
            align_degenerate_node_to_anchor(
                state,
                start_node,
                P::new(sp.x + offset.x, sp.y + offset.y),
                data,
                &layout_node_by_id,
                &mut aligned_nodes,
            );
        }
        if state.nodes[end_node].shape.as_deref() != Some("rect33") {
            align_degenerate_node_to_anchor(
                state,
                end_node,
                P::new(ep.x + offset.x, ep.y + offset.y),
                data,
                &layout_node_by_id,
                &mut aligned_nodes,
            );
        }
    }

    for e in 0..state.elk_graph.edges.len() {
        let edge = state.elk_graph.edges[e].clone();
        let Some(&le) = edge_by_id.get(&edge.id) else {
            continue;
        };
        let reversed = edge.layout_reversed;
        let mut start_id = edge.sources[0].clone();
        let mut end_id = edge.targets[0].clone();
        if reversed {
            std::mem::swap(&mut start_id, &mut end_id);
        }
        let (Some(start_node), Some(end_node)) = (state.db(&start_id), state.db(&end_id)) else {
            continue;
        };

        if edge.sections.is_empty() {
            let centre = |n: &NodeWithVertex| P {
                x: n.offset.map(|o| o.pos_x).or(n.x).unwrap_or(0.0) + n.width.unwrap_or(0.0) / 2.0,
                y: n.offset.map(|o| o.pos_y).or(n.y).unwrap_or(0.0) + n.height.unwrap_or(0.0) / 2.0,
            };
            let from = centre(&state.nodes[start_node]);
            let to = centre(&state.nodes[end_node]);
            state.nodes[start_node].x = Some(from.x);
            state.nodes[start_node].y = Some(from.y);
            state.nodes[end_node].x = Some(to.x);
            state.nodes[end_node].y = Some(to.y);
            let straight_points =
                sanitize_elk_edge_points(vec![from, to], state, start_node, end_node, &data.nodes);
            let layout_edge = &mut data.edges[le];
            let line_start = straight_points[0];
            let line_end = straight_points[straight_points.len() - 1];
            layout_edge.points = Some(straight_points);
            layout_edge.curve = Some("linear".into());
            layout_edge.x = Some((line_start.x + line_end.x) / 2.0);
            layout_edge.y = Some((line_start.y + line_end.y) / 2.0);
            continue;
        }

        let source_id = edge
            .start
            .clone()
            .or(edge.source_id.clone())
            .unwrap_or(start_id.clone());
        let target_id = edge
            .end
            .clone()
            .or(edge.target_id.clone())
            .unwrap_or(end_id.clone());
        let offset = calc_offset(&source_id, &target_id, state);

        let section = &edge.sections[0];
        let mut points = create_edge_points_from_section(section, offset);
        if reversed {
            points.reverse();
        }
        let elk_ports = (points[0], points[points.len() - 1]);
        for n in [start_node, end_node] {
            let node = &mut state.nodes[n];
            let o = node.offset.unwrap();
            node.x = Some(o.pos_x + node.width.unwrap_or(f64::NAN) / 2.0);
            node.y = Some(o.pos_y + node.height.unwrap_or(f64::NAN) / 2.0);
        }
        let center = |n: usize| {
            P::new(
                state.nodes[n].x.unwrap_or(f64::NAN),
                state.nodes[n].y.unwrap_or(f64::NAN),
            )
        };
        if state.nodes[start_node].shape.as_deref() != Some("rect33") {
            points.insert(0, center(start_node));
        }
        if state.nodes[end_node].shape.as_deref() != Some("rect33") {
            points.push(center(end_node));
        }

        let clipped = sanitize_elk_edge_points(points, state, start_node, end_node, &data.nodes);
        let end_offset = marker_path_offset(data.edges[le].arrow_type_end.as_deref());
        let start_offset = marker_path_offset(data.edges[le].arrow_type_start.as_deref());
        let pts = ensure_start_marker_segment_length(
            ensure_end_marker_segment_length(
                clipped,
                &bounds_for(&state.nodes[end_node]),
                end_offset,
            ),
            &bounds_for(&state.nodes[start_node]),
            start_offset,
        );
        let layout_edge = &mut data.edges[le];
        layout_edge.points = Some(pts);
        layout_edge.curve = Some("rounded".into());

        if let Some(label) = edge.labels.first() {
            layout_edge.x = Some(label.x + offset.x + label.width / 2.0);
            layout_edge.y = Some(label.y + offset.y + label.height / 2.0);
        }
        for terminal in &edge.labels {
            let Some(key) = terminal.terminal else {
                continue;
            };
            let falsy = |v: f64| v == 0.0 || v.is_nan();
            if falsy(terminal.x) && falsy(terminal.y) {
                continue;
            }
            let centers = layout_edge
                .terminal_label_centers
                .get_or_insert_with(Vec::new);
            terminal_set(
                centers,
                key,
                P {
                    x: terminal.x + offset.x + terminal.width / 2.0,
                    y: terminal.y + offset.y + terminal.height / 2.0,
                },
            );
        }
        if layout_edge.terminal_label_centers.is_some() {
            match terminal_label_ports.iter_mut().find(|(i, _, _)| *i == le) {
                Some(entry) => {
                    entry.1 = elk_ports.0;
                    entry.2 = elk_ports.1;
                }
                None => terminal_label_ports.push((le, elk_ports.0, elk_ports.1)),
            }
        }
    }

    if straighten_edges {
        let straightened = straighten_edge_terminals(&mut data.edges);
        for (e, runs) in straightened {
            let edge = &mut data.edges[e];
            let (Some(x), Some(y)) = (edge.x, edge.y) else {
                continue;
            };
            if let Some(projected) = project_label_onto_straightened_run(P { x, y }, &runs) {
                edge.x = Some(projected.x);
                edge.y = Some(projected.y);
            }
        }
    }
    for (le, start, end) in terminal_label_ports {
        follow_moved_endpoints(&mut data.edges[le], start, end);
    }
    slide_terminal_labels_off_frames(&mut data.edges, &data.nodes);
    put_terminal_labels_on_their_side(&mut data.edges, &data.nodes);
    separate_opposite_edge_labels(&mut data.edges);
}

/// `OPPOSITE_LABEL_MIN_GAP`.
const OPPOSITE_LABEL_MIN_GAP: f64 = 4.0;

/// `separateOppositeEdgeLabels`.
pub(crate) fn separate_opposite_edge_labels(edges: &mut [Edge]) {
    let mut by_pair: Vec<(String, Vec<usize>)> = Vec::new();
    for (i, edge) in edges.iter().enumerate() {
        if edge.x.is_none() || edge.y.is_none() || !has_text(&edge.label) {
            continue;
        }
        if nonzero(edge.width).is_none() {
            continue;
        }
        let mut ends = [
            edge.start.clone().unwrap_or_default(),
            edge.end.clone().unwrap_or_default(),
        ];
        ends.sort();
        let key = ends.join("\u{0}");
        match by_pair.iter_mut().find(|(k, _)| *k == key) {
            Some((_, bucket)) => bucket.push(i),
            None => by_pair.push((key, vec![i])),
        }
    }
    for (_, bucket) in by_pair {
        if bucket.len() != 2 {
            continue;
        }
        let (a, b) = (bucket[0], bucket[1]);
        let (ay, by) = (edges[a].y.unwrap(), edges[b].y.unwrap());
        // Labels whose boxes share no height are not competing for the same
        // horizontal space, however close their x may be.
        if (ay - by).abs()
            >= (edges[a].height.unwrap_or(0.0) + edges[b].height.unwrap_or(0.0)) / 2.0
        {
            continue;
        }
        let required =
            edges[a].width.unwrap() / 2.0 + edges[b].width.unwrap() / 2.0 + OPPOSITE_LABEL_MIN_GAP;
        let current = edges[b].x.unwrap() - edges[a].x.unwrap();
        let deficit = required - current.abs();
        if deficit <= 0.0 || deficit.is_nan() {
            continue;
        }
        let s = js_sign(current);
        let sign = if s == 0.0 || s.is_nan() { 1.0 } else { s };
        edges[a].x = Some(edges[a].x.unwrap() - (sign * deficit) / 2.0);
        edges[b].x = Some(edges[b].x.unwrap() + (sign * deficit) / 2.0);
    }
}

fn boxes_overlap(a: &LBox, b: &LBox) -> bool {
    a.x1 < b.x2 && b.x1 < a.x2 && a.y1 < b.y2 && b.y1 < a.y2
}

/// `terminalLabelObstacles`: what a terminal label must not touch.
struct Obstacles {
    node_boxes: Vec<LBox>,
    frame_segments: Vec<(P, P)>,
    centre_label_boxes: Vec<LBox>,
}

impl Obstacles {
    fn new(edges: &[Edge], nodes: &[Node]) -> Obstacles {
        let placed: Vec<&Node> = nodes
            .iter()
            .filter(|n| n.x.is_some() && n.y.is_some())
            .collect();
        let box_of = |n: &Node| {
            label_box(
                P::new(n.x.unwrap(), n.y.unwrap()),
                Size {
                    width: n.width.unwrap_or(0.0),
                    height: n.height.unwrap_or(0.0),
                },
            )
        };
        let node_boxes = placed
            .iter()
            .filter(|n| !n.is_group)
            .map(|n| box_of(n))
            .collect();
        let frame_segments = placed
            .iter()
            .filter(|n| n.is_group)
            .map(|n| box_of(n))
            .flat_map(|LBox { x1, y1, x2, y2 }| {
                [
                    (P::new(x1, y1), P::new(x2, y1)),
                    (P::new(x2, y1), P::new(x2, y2)),
                    (P::new(x2, y2), P::new(x1, y2)),
                    (P::new(x1, y2), P::new(x1, y1)),
                ]
            })
            .collect();
        let centre_label_boxes = edges
            .iter()
            .filter(|e| {
                has_text(&e.label)
                    && nonzero(e.width).is_some()
                    && nonzero(e.height).is_some()
                    && e.x.is_some()
            })
            .map(|e| {
                label_box(
                    P::new(e.x.unwrap(), e.y.unwrap_or(f64::NAN)),
                    Size {
                        width: e.width.unwrap(),
                        height: e.height.unwrap(),
                    },
                )
            })
            .collect();
        Obstacles {
            node_boxes,
            frame_segments,
            centre_label_boxes,
        }
    }

    fn hits_frame(&self, bx: &LBox, frame_clearance: f64) -> bool {
        let padded = LBox {
            x1: bx.x1 - frame_clearance,
            y1: bx.y1 - frame_clearance,
            x2: bx.x2 + frame_clearance,
            y2: bx.y2 + frame_clearance,
        };
        self.frame_segments
            .iter()
            .any(|(a, b)| segment_hits_box(*a, *b, &padded))
    }

    fn blocked(
        &self,
        edges: &[Edge],
        bx: &LBox,
        edge: usize,
        key: TerminalLabelKey,
        segment: usize,
        frame_clearance: f64,
    ) -> bool {
        self.node_boxes.iter().any(|n| boxes_overlap(bx, n))
            || self.centre_label_boxes.iter().any(|l| boxes_overlap(bx, l))
            || self.hits_frame(bx, frame_clearance)
            || edges.iter().enumerate().any(|(o, other)| {
                let all = other.points.as_deref().unwrap_or(&[]);
                (0..all.len().saturating_sub(1)).any(|i| {
                    !(o == edge && i == segment) && segment_hits_box(all[i], all[i + 1], bx)
                })
            })
            || edges.iter().enumerate().any(|(o, other)| {
                other
                    .terminal_label_centers
                    .iter()
                    .flatten()
                    .any(|&(other_key, other_center)| {
                        let other_size = other
                            .terminal_label_sizes
                            .as_ref()
                            .and_then(|s| terminal_get(s, other_key));
                        !(o == edge && other_key == key)
                            && other_size
                                .is_some_and(|s| boxes_overlap(bx, &label_box(other_center, *s)))
                    })
            })
    }
}

/// One placed terminal label (`placedTerminalLabels`).
struct PlacedTerminalLabel {
    key: TerminalLabelKey,
    center: P,
    size: Size,
    at_start: bool,
    segment: usize,
    from: P,
    to: P,
    length: f64,
}

/// The placed terminal labels of one edge, as `placedTerminalLabels` yields
/// them when it reaches the edge.
fn placed_terminal_labels(edge: &Edge) -> Vec<PlacedTerminalLabel> {
    let mut out = Vec::new();
    let Some(points) = edge.points.as_ref().filter(|p| p.len() >= 2) else {
        return out;
    };
    let (Some(centers), Some(sizes)) = (&edge.terminal_label_centers, &edge.terminal_label_sizes)
    else {
        return out;
    };
    for &(key, center) in centers {
        let size = terminal_get(sizes, key).copied();
        let at_start = key.at_start();
        let segment = if at_start { 0 } else { points.len() - 2 };
        let (from, to) = (points[segment], points[segment + 1]);
        let length = hypot(to.x - from.x, to.y - from.y);
        let Some(size) = size else {
            continue;
        };
        if length == 0.0 {
            continue;
        }
        out.push(PlacedTerminalLabel {
            key,
            center,
            size,
            at_start,
            segment,
            from,
            to,
            length,
        });
    }
    out
}

const TERMINAL_LABEL_FRAME_CLEARANCE: f64 = 2.0;

/// `slideTerminalLabelsOffFrames`.
pub(crate) fn slide_terminal_labels_off_frames(edges: &mut [Edge], nodes: &[Node]) {
    let obstacles = Obstacles::new(edges, nodes);
    for e in 0..edges.len() {
        for l in placed_terminal_labels(&edges[e]) {
            if !obstacles.hits_frame(&label_box(l.center, l.size), 0.0) {
                continue;
            }
            let (far, end) = if l.at_start {
                (l.to, l.from)
            } else {
                (l.from, l.to)
            };
            let dir = P::new((end.x - far.x) / l.length, (end.y - far.y) / l.length);
            let half_extent = (dir.x.abs() * l.size.width + dir.y.abs() * l.size.height) / 2.0;
            let along = |c: P| (c.x - end.x) * dir.x + (c.y - end.y) * dir.y;
            let on_segment =
                |c: P| along(c) + half_extent <= 0.0 && along(c) - half_extent >= -l.length;
            let mut step = 1.0;
            while step <= l.length {
                let found = [step, -step]
                    .into_iter()
                    .map(|shift| P::new(l.center.x + shift * dir.x, l.center.y + shift * dir.y))
                    .find(|&moved| {
                        on_segment(moved)
                            && !obstacles.blocked(
                                edges,
                                &label_box(moved, l.size),
                                e,
                                l.key,
                                l.segment,
                                TERMINAL_LABEL_FRAME_CLEARANCE,
                            )
                    });
                if let Some(found) = found {
                    terminal_set(
                        edges[e].terminal_label_centers.as_mut().unwrap(),
                        l.key,
                        found,
                    );
                    break;
                }
                step += 1.0;
            }
        }
    }
}

/// `putTerminalLabelsOnTheirSide`.
pub(crate) fn put_terminal_labels_on_their_side(edges: &mut [Edge], nodes: &[Node]) {
    let obstacles = Obstacles::new(edges, nodes);
    for e in 0..edges.len() {
        for l in placed_terminal_labels(&edges[e]) {
            let normal = P::new(
                -(l.to.y - l.from.y) / l.length,
                (l.to.x - l.from.x) / l.length,
            );
            let offset = (l.center.x - l.from.x) * normal.x + (l.center.y - l.from.y) * normal.y;
            if offset == 0.0 || (offset > 0.0) == l.key.is_right() {
                continue;
            }
            let mirrored = P::new(
                l.center.x - 2.0 * offset * normal.x,
                l.center.y - 2.0 * offset * normal.y,
            );
            if !obstacles.blocked(
                edges,
                &label_box(mirrored, l.size),
                e,
                l.key,
                l.segment,
                0.0,
            ) {
                terminal_set(
                    edges[e].terminal_label_centers.as_mut().unwrap(),
                    l.key,
                    mirrored,
                );
            }
        }
    }
}

/// `followMovedEndpoints`: moves each terminal label with its endpoint.
pub(crate) fn follow_moved_endpoints(edge: &mut Edge, start: P, end: P) {
    let Some(points) = edge.points.as_ref().filter(|p| !p.is_empty()) else {
        return;
    };
    let moved_start = P::new(points[0].x - start.x, points[0].y - start.y);
    let last = points[points.len() - 1];
    let moved_end = P::new(last.x - end.x, last.y - end.y);
    let Some(centers) = edge.terminal_label_centers.as_mut() else {
        return;
    };
    for (key, center) in centers.iter_mut() {
        let delta = if key.at_start() {
            moved_start
        } else {
            moved_end
        };
        *center = P::new(center.x + delta.x, center.y + delta.y);
    }
}

/// `alignDegenerateNodeToAnchor`: moves a node whose side is too short for
/// ELK's port margins onto the line of its anchor.
fn align_degenerate_node_to_anchor(
    state: &mut ElkLayoutState,
    node: usize,
    anchor: P,
    data: &mut LayoutData,
    layout_node_by_id: &HashMap<String, usize>,
    aligned_nodes: &mut Vec<String>,
) {
    let n = &mut state.nodes[node];
    let width = n.width.unwrap_or(0.0);
    let height = n.height.unwrap_or(0.0);
    let offset = n.offset.unwrap();
    let top = offset.pos_y;
    let bottom = top + height;
    let tol = 0.5;
    let along_width = (anchor.y - top).abs() <= tol || (anchor.y - bottom).abs() <= tol;
    if (if along_width { width } else { height }) >= 2.0 * PORTS_SURROUNDING_MARGIN {
        return;
    }
    if aligned_nodes.contains(&n.id) {
        return;
    }
    aligned_nodes.push(n.id.clone());

    let delta = if along_width {
        anchor.x - (offset.pos_x + width / 2.0)
    } else {
        anchor.y - (offset.pos_y + height / 2.0)
    };
    if delta.abs() < 0.01 {
        return;
    }
    let o = n.offset.as_mut().unwrap();
    if along_width {
        o.pos_x += delta;
        n.x = Some(o.pos_x + width / 2.0);
    } else {
        o.pos_y += delta;
        n.y = Some(o.pos_y + height / 2.0);
    }
    let o = *o;
    if let Some(&li) = layout_node_by_id.get(&n.id) {
        data.nodes[li].x = Some(o.pos_x + width / 2.0);
        data.nodes[li].y = Some(o.pos_y + height / 2.0);
    }
}

/// `createEdgePointsFromSection`.
fn create_edge_points_from_section(section: &ElkSection, offset: P) -> Vec<P> {
    std::iter::once(section.start_point)
        .chain(section.bend_points.iter().copied())
        .chain(std::iter::once(section.end_point))
        .map(|p| P::new(p.x + offset.x, p.y + offset.y))
        .collect()
}

/// `calcOffset`: the origin of the edge's lowest common container.
fn calc_offset(src: &str, dest: &str, state: &ElkLayoutState) -> P {
    let ancestor = find_common_ancestor(src, dest, &state.parent_lookup_db);
    if ancestor == "root" {
        return P::new(0.0, 0.0);
    }
    let node = state.db(&ancestor).map(|i| &state.nodes[i]);
    let origin = node.and_then(|n| {
        n.elk_origin
            .or_else(|| n.offset.map(|o| (o.pos_x, o.pos_y)))
    });
    match origin {
        Some((x, y)) => P::new(x, y),
        None => P::new(0.0, 0.0),
    }
}

/// `sanitizeElkEdgePoints`: cuts a route at its end nodes.
fn sanitize_elk_edge_points(
    points: Vec<P>,
    state: &ElkLayoutState,
    start: usize,
    end: usize,
    layout_nodes: &[Node],
) -> Vec<P> {
    let start_node = &state.nodes[start];
    let end_node = &state.nodes[end];
    let mut prev_points = points;
    let clipped_points: Vec<P>;
    {
        let start_bounds = bounds_for(start_node);
        let end_bounds = bounds_for(end_node);
        let start_is_group = start_node.is_group;
        let end_is_group = end_node.is_group;

        let (start_candidate, start_center_approx) =
            get_candidate_border_point(&prev_points, start_node, Which::Start);
        let (end_candidate, end_center_approx) =
            get_candidate_border_point(&prev_points, end_node, Which::End);

        let mut skip_start = start_is_group && on_border(&start_bounds, start_candidate, 0.5);
        let mut skip_end = end_is_group && on_border(&end_bounds, end_candidate, 0.5);

        drop_auto_center_point(
            &mut prev_points,
            Which::Start,
            skip_start && start_center_approx,
        );
        drop_auto_center_point(&mut prev_points, Which::End, skip_end && end_center_approx);

        if start_is_group && !skip_start {
            skip_start = clip_group_endpoint(&mut prev_points, &start_bounds, Which::Start);
        }
        if end_is_group && !skip_end {
            skip_end = clip_group_endpoint(&mut prev_points, &end_bounds, Which::End);
        }

        if skip_start || skip_end {
            if !skip_start {
                with_node_like(layout_nodes, start_node.layout_index, |isect| {
                    apply_start_intersection_if_needed(&mut prev_points, isect, &start_bounds)
                });
            }
            if !skip_end {
                with_node_like(layout_nodes, end_node.layout_index, |isect| {
                    apply_end_intersection_if_needed(&mut prev_points, isect, &end_bounds)
                });
            }
            clipped_points = prev_points.clone();
        } else {
            clipped_points = with_node_like(layout_nodes, start_node.layout_index, |s| {
                with_node_like(layout_nodes, end_node.layout_index, |e| {
                    cutter2(start_node, s, end_node, e, &prev_points)
                })
            });
        }
    }

    let mut clipped_points = clipped_points;
    if clipped_points.len() < 2 || has_invalid_point(&clipped_points) {
        let cleaned: Vec<P> = prev_points
            .iter()
            .copied()
            .filter(|p| p.x.is_finite() && p.y.is_finite())
            .collect();
        clipped_points = if cleaned.len() >= 2 {
            cleaned
        } else {
            prev_points
        };
    }
    dedupe_consecutive_points(&clipped_points)
}

fn has_invalid_point(points: &[P]) -> bool {
    points.iter().any(|p| !p.x.is_finite() || !p.y.is_finite())
}

/// `dedupeConsecutivePoints`.
fn dedupe_consecutive_points(points: &[P]) -> Vec<P> {
    points
        .iter()
        .enumerate()
        .filter(|&(index, point)| {
            if index == 0 {
                return true;
            }
            let prev = points[index - 1];
            (point.x - prev.x).abs() > 1e-6 || (point.y - prev.y).abs() > 1e-6
        })
        .map(|(_, p)| *p)
        .collect()
}

/// `ensureStartMarkerSegmentLength`.
pub(crate) fn ensure_start_marker_segment_length(
    points: Vec<P>,
    start_bounds: &RectLike,
    marker_offset: f64,
) -> Vec<P> {
    if marker_offset <= 0.0 || points.len() < 3 {
        return points;
    }
    let start = points[0];
    let exit = points[1];
    let segment_length = hypot(exit.x - start.x, exit.y - start.y);
    if segment_length >= js_max(MIN_END_MARKER_SEGMENT_LENGTH, marker_offset * 2.0) {
        return points;
    }
    if !on_border(start_bounds, exit, 1.0) {
        return points;
    }
    std::iter::once(start)
        .chain(points[2..].iter().copied())
        .collect()
}

/// `ensureEndMarkerSegmentLength`.
pub(crate) fn ensure_end_marker_segment_length(
    points: Vec<P>,
    end_bounds: &RectLike,
    marker_offset: f64,
) -> Vec<P> {
    if marker_offset <= 0.0 || points.len() < 3 {
        return points;
    }
    let end = points[points.len() - 1];
    let entry = points[points.len() - 2];
    let segment_length = hypot(end.x - entry.x, end.y - entry.y);
    if segment_length >= js_max(MIN_END_MARKER_SEGMENT_LENGTH, marker_offset * 2.0) {
        return points;
    }
    if !on_border(end_bounds, entry, 1.0) {
        return points;
    }
    points[..points.len() - 2]
        .iter()
        .copied()
        .chain(std::iter::once(end))
        .collect()
}

// ----- edge render data -------------------------------------------------------

/// `prepareLayoutForElk`: fills in the edge render fields
/// (`applyElkEdgeRenderData`).
pub(crate) fn prepare_layout(data: &mut LayoutData) {
    let default_interpolate = data.default_interpolate.clone();
    let default_style = data.default_style.clone();
    let conf_curve = data.conf_curve.clone();
    for edge in &mut data.edges {
        build_edge_data(
            edge,
            default_style.as_deref(),
            default_interpolate.as_deref(),
            conf_curve.as_deref(),
        );
    }
}

/// `buildFallbackEdgeClasses`.
fn build_fallback_edge_classes(edge: &Edge) -> Option<String> {
    if edge.render.classes.is_some() {
        return edge.render.classes.clone();
    }
    match (edge.start.as_deref(), edge.end.as_deref()) {
        (Some(s), Some(e)) if !s.is_empty() && !e.is_empty() => {
            Some(format!("flowchart-link LS_{s} LE_{e}"))
        }
        _ => None,
    }
}

/// `computeStroke`.
fn compute_stroke(
    stroke: Option<&str>,
    default_style: Option<&[String]>,
) -> (String, String, Vec<String>, Vec<String>) {
    let strings = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    match stroke {
        Some("dotted") => (
            "normal".into(),
            "dotted".into(),
            strings(&["fill:none", "stroke-width:2px", "stroke-dasharray:3"]),
            Vec::new(),
        ),
        Some("thick") => (
            "thick".into(),
            "solid".into(),
            strings(&["stroke-width: 3.5px", "fill:none"]),
            Vec::new(),
        ),
        _ => (
            "normal".into(),
            "solid".into(),
            default_style.map_or_else(|| strings(&["fill:none"]), <[String]>::to_vec),
            Vec::new(),
        ),
    }
}

/// `buildEdgeData` + `Object.assign(edge, edgeData)`. The curve is kept by
/// name (Mermaid resolves it to a d3 curve, `curveLinear` when unknown).
fn build_edge_data(
    edge: &mut Edge,
    default_style: Option<&[String]>,
    default_interpolate: Option<&str>,
    conf_curve: Option<&str>,
) {
    let r = edge.render.clone();
    let minlen = r.minlen.or(r.length).unwrap_or(1.0);
    let text = r.text.clone().or(edge.label.clone());
    let arrowhead = r.arrowhead.clone().unwrap_or_else(|| {
        if r.type_.as_deref() == Some("arrow_open") {
            "none".into()
        } else {
            "normal".into()
        }
    });
    let map = arrow_map(r.type_.as_deref().unwrap_or("arrow_open")).unwrap_or(("none", "none"));
    let arrow_type_start = edge
        .arrow_type_start
        .clone()
        .unwrap_or_else(|| map.0.to_string());
    let arrow_type_end = edge
        .arrow_type_end
        .clone()
        .unwrap_or_else(|| map.1.to_string());
    let (thickness, pattern, style, label_style) =
        compute_stroke(r.stroke.as_deref(), default_style);
    let classes = build_fallback_edge_classes(edge);
    let curve = r
        .curve
        .clone()
        .or(r.interpolate.clone())
        .or(default_interpolate.map(str::to_string))
        .or(conf_curve.map(str::to_string));
    let has_label_text = !text.as_deref().unwrap_or("").is_empty();
    let arrowhead_style = if r.arrowhead_style.is_some() {
        r.arrowhead_style.clone()
    } else if has_label_text || r.style.is_some() {
        Some("fill: #333".into())
    } else {
        None
    };
    let labelpos = r
        .labelpos
        .clone()
        .or_else(|| has_label_text.then(|| "c".to_string()));
    let label = edge.label.clone().or(text.clone()).unwrap_or_default();
    let label = replace_line_breaks(&label);

    edge.render.minlen = Some(minlen);
    edge.render.text = text;
    edge.render.arrowhead = Some(arrowhead);
    edge.arrow_type_start = Some(arrow_type_start);
    edge.arrow_type_end = Some(arrow_type_end);
    edge.render.thickness = Some(r.thickness.unwrap_or(thickness));
    edge.render.pattern = Some(r.pattern.unwrap_or(pattern));
    edge.render.style = Some(r.style.unwrap_or(style));
    edge.render.label_style = Some(r.label_style.unwrap_or(label_style));
    edge.render.classes = classes;
    edge.render.curve = curve;
    edge.render.arrowhead_style = arrowhead_style;
    edge.render.labelpos = labelpos;
    edge.label = Some(label);
}

/// `label.replace(common.lineBreakRegex, '\n')` (`/<br\s*\/?>/gi`).
fn replace_line_breaks(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.to_ascii_lowercase().find("<br") {
        let after = &rest[i + 3..];
        let ws = after.len() - after.trim_start().len();
        let tail = &after[ws..];
        let close = if tail.starts_with("/>") {
            Some(2)
        } else if tail.starts_with('>') {
            Some(1)
        } else {
            None
        };
        match close {
            Some(n) => {
                out.push_str(&rest[..i]);
                out.push('\n');
                rest = &tail[n..];
            }
            None => {
                out.push_str(&rest[..i + 3]);
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

// ----- clipping ---------------------------------------------------------------

/// `getEffectiveGroupWidth`.
fn get_effective_group_width(node: &NodeWithVertex) -> f64 {
    js_max(node.width.unwrap_or(0.0), group_title_width(node))
}

/// `boundsFor`.
fn bounds_for(node: &NodeWithVertex) -> RectLike {
    let width = if node.is_group {
        Some(get_effective_group_width(node))
    } else {
        node.width
    };
    let offset = node.offset.unwrap_or_default();
    RectLike {
        x: offset.pos_x + node.width.unwrap_or(f64::NAN) / 2.0,
        y: offset.pos_y + node.height.unwrap_or(f64::NAN) / 2.0,
        width: width.unwrap_or(0.0),
        height: node.height.unwrap_or(0.0),
        padding: node.padding,
    }
}

fn approx_eq(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

fn is_center_approx(point: P, node: &NodeWithVertex) -> bool {
    approx_eq(point.x, node.x.unwrap_or(0.0)) && approx_eq(point.y, node.y.unwrap_or(0.0))
}

/// `getCandidateBorderPoint`.
fn get_candidate_border_point(points: &[P], node: &NodeWithVertex, side: Side) -> (P, bool) {
    if points.is_empty() {
        return (P::new(node.x.unwrap_or(0.0), node.y.unwrap_or(0.0)), true);
    }
    match side {
        Which::Start => {
            let first = points[0];
            let center_approx = is_center_approx(first, node);
            let candidate = if center_approx && points.len() > 1 {
                points[1]
            } else {
                first
            };
            (candidate, center_approx)
        }
        Which::End => {
            let last = points[points.len() - 1];
            let center_approx = is_center_approx(last, node);
            let candidate = if center_approx && points.len() > 1 {
                points[points.len() - 2]
            } else {
                last
            };
            (candidate, center_approx)
        }
    }
}

/// `dropAutoCenterPoint`.
fn drop_auto_center_point(points: &mut Vec<P>, side: Side, do_drop: bool) {
    if !do_drop || points.is_empty() {
        return;
    }
    match side {
        Which::Start => {
            points.remove(0);
        }
        Which::End => {
            points.pop();
        }
    }
}

/// `clipGroupEndpoint`.
fn clip_group_endpoint(points: &mut Vec<P>, bounds: &RectLike, side: Side) -> bool {
    let step: isize = if side == Which::Start { 1 } else { -1 };
    let mut index: isize = if side == Which::Start {
        0
    } else {
        points.len() as isize - 1
    };
    let terminal_index = index;
    while index >= 0
        && (index as usize) < points.len()
        && !outside_node(bounds, points[index as usize])
    {
        index += step;
    }
    if index == terminal_index || index < 0 || index as usize >= points.len() {
        return false;
    }
    let outside = points[index as usize];
    let inside = points[(index - step) as usize];
    let dx = outside.x - inside.x;
    let dy = outside.y - inside.y;
    let tx = if dx == 0.0 {
        f64::INFINITY
    } else {
        (bounds.x + (js_sign(dx) * bounds.width) / 2.0 - inside.x) / dx
    };
    let ty = if dy == 0.0 {
        f64::INFINITY
    } else {
        (bounds.y + (js_sign(dy) * bounds.height) / 2.0 - inside.y) / dy
    };
    let t = js_min(tx, ty);
    let crossing = P::new(inside.x + t * dx, inside.y + t * dy);
    let index = index as usize;
    if side == Which::Start {
        points.splice(0..index, [crossing]);
    } else {
        let len = points.len();
        points.splice(index + 1..len, [crossing]);
    }
    true
}

/// `applyStartIntersectionIfNeeded`.
fn apply_start_intersection_if_needed(points: &mut Vec<P>, node: NodeLike, bounds: &RectLike) {
    let first_outside = points.iter().position(|&p| outside_node(bounds, p));
    if let Some(i) = first_outside {
        let outside_point = points[i];
        let start_center = points[0];
        let intersection = compute_node_intersection(node, bounds, outside_point, start_center);
        replace_endpoint(points, Which::Start, Some(intersection), 0.1);
    }
}

/// `applyEndIntersectionIfNeeded`.
fn apply_end_intersection_if_needed(points: &mut Vec<P>, node: NodeLike, bounds: &RectLike) {
    let outside_index = points.iter().rposition(|&p| outside_node(bounds, p));
    if let Some(i) = outside_index {
        let outside_point = points[i];
        let end_center = points[points.len() - 1];
        let intersection = compute_node_intersection(node, bounds, outside_point, end_center);
        replace_endpoint(points, Which::End, Some(intersection), 0.1);
    }
}

/// `attachAlongDepartureAxis`.
fn attach_along_departure_axis(
    node: &NodeWithVertex,
    isect: NodeLike,
    bounds: &RectLike,
    points: &[P],
    port_index: usize,
    step: isize,
) -> Option<P> {
    if node.is_group {
        return None;
    }
    let port = *points.get(port_index)?;
    let next_index = port_index as isize + step;
    if next_index < 0 {
        return None;
    }
    let next = *points.get(next_index as usize)?;
    outline_attach_point(isect, bounds, port, next)
}

/// `cutter2`.
fn cutter2(
    start_node: &NodeWithVertex,
    start_isect: NodeLike,
    end_node: &NodeWithVertex,
    end_isect: NodeLike,
    original_points: &[P],
) -> Vec<P> {
    let start_bounds = bounds_for(start_node);
    let end_bounds = bounds_for(end_node);
    if original_points.is_empty() {
        return Vec::new();
    }
    let mut points = original_points.to_vec();
    let start_center = points[0];
    let end_center = points[points.len() - 1];

    let first_outside_start = points.iter().position(|&p| outside_node(&start_bounds, p));
    if let Some(i) = first_outside_start {
        let outside_point = points[i];
        let start_intersection =
            attach_along_departure_axis(start_node, start_isect, &start_bounds, &points, i, 1)
                .unwrap_or_else(|| {
                    compute_node_intersection(
                        start_isect,
                        &start_bounds,
                        outside_point,
                        start_center,
                    )
                });
        replace_endpoint(&mut points, Which::Start, Some(start_intersection), 0.1);
    }

    let mut outside_for_end = points
        .iter()
        .rposition(|&p| outside_node(&end_bounds, p))
        .map(|i| (i, points[i]));
    if outside_for_end.is_none() && points.len() > 1 {
        let i = points.len() - 2;
        outside_for_end = Some((i, points[i]));
    }
    if let Some((i, outside_point)) = outside_for_end {
        let end_intersection =
            attach_along_departure_axis(end_node, end_isect, &end_bounds, &points, i, -1)
                .unwrap_or_else(|| {
                    compute_node_intersection(end_isect, &end_bounds, outside_point, end_center)
                });
        replace_endpoint(&mut points, Which::End, Some(end_intersection), 0.1);
    }

    if points.len() > 1 {
        let last = points[points.len() - 1];
        let second_last = points[points.len() - 2];
        let distance = ((last.x - second_last.x).powi(2) + (last.y - second_last.y).powi(2)).sqrt();
        if distance < 2.0 {
            points.pop();
        }
    }
    points
}
