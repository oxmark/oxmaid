//! Mermaid 12.3's ELK layout glue (`rendering-util/layout-algorithms/elk/`),
//! ported on top of the ELK Layered port: one module per TypeScript file.
//!
//! Mermaid hands this code a `LayoutData` (nodes with measured sizes, edges,
//! config), turns it into an ELK graph (`buildElkGraphFromLayoutData`), runs
//! ELK, and writes the result back onto the nodes and edges before drawing
//! them: node centers and sizes, group frames, edge routes cut at the node
//! outlines, label centers, terminal (cardinality) label centers. The DOM
//! measuring and the drawing are not ported: sizes come from the caller, and
//! the caller draws from the fields this code fills in.
//!
//! # Usage
//!
//! ```ignore
//! use crate::elk::mermaid::{self, Edge, LayoutData, Node, Outline};
//!
//! let mut data = LayoutData {
//!     direction: Some("TB".into()),
//!     nodes: vec![
//!         Node { id: "a".into(), width: Some(80.0), height: Some(40.0),
//!                shape: Some("rect".into()), outline: Outline::Rect, ..Node::default() },
//!         Node { id: "b".into(), width: Some(80.0), height: Some(40.0),
//!                outline: Outline::Polygon(mermaid::intersect::question_points(80.0)),
//!                ..Node::default() },
//!     ],
//!     edges: vec![Edge { id: "e".into(), start: Some("a".into()), end: Some("b".into()),
//!                        arrow_type_end: Some("arrow_point".into()), ..Edge::default() }],
//!     ..LayoutData::default()
//! };
//! mermaid::layout(&mut data)?;
//! // data.nodes[i].{x, y, width, height}: centers and sizes (groups too, and
//! // they come first, outermost first, as Mermaid paints them);
//! // data.edges[i].points / .curve / .x / .y / .terminal_label_centers.
//! // For the line hops Mermaid draws after painting:
//! let hops = mermaid::line_hops::apply_elk_line_jumps(&data, &rendered_edges);
//! ```
//!
//! Each diagram fills [`Node::outline`] with the outline its Mermaid shape
//! intersects edges with (see [`intersect`]); the edge points are clipped
//! against it. [`prepare_layout`] is Mermaid's `prepareLayoutForElk`, which
//! fills in the edge render fields (arrow types, stroke, curve) the diagram
//! databases leave unset; diagrams that set them can skip it.

pub(crate) mod algorithms;
pub(crate) mod elk_input;
pub(crate) mod elk_option_catalogue;
pub(crate) mod elk_options;
pub(crate) mod find_common_ancestor;
pub(crate) mod geometry;
pub(crate) mod intersect;
pub(crate) mod line_hops;
pub(crate) mod line_jump;
pub(crate) mod line_with_offset;
pub(crate) mod nested_edge_order;
pub(crate) mod render;
pub(crate) mod spread_arrowheads;
pub(crate) mod subgraph_feedback_edges;
#[cfg(test)]
pub(crate) mod tests;

pub(crate) use geometry::P;
#[allow(unused_imports)]
pub(crate) use intersect::{Bounds, Outline};
#[allow(unused_imports)]
pub(crate) use render::{
    build_elk_graph_from_layout_data, layout, prepare_layout, run_elk_layout_core, ElkLayoutState,
};

/// A layout option value, as Mermaid writes it into `layoutOptions`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum OptValue {
    Str(String),
    Num(f64),
    Bool(bool),
    /// A key set to `undefined` (a config field left unset): kept in place
    /// but not handed to ELK.
    Undefined,
}

impl OptValue {
    pub fn str(s: &str) -> OptValue {
        OptValue::Str(s.to_string())
    }
    /// An optional string, `undefined` when absent.
    pub fn opt_str(s: Option<&str>) -> OptValue {
        s.map_or(OptValue::Undefined, OptValue::str)
    }
    /// The value as ELK's JSON importer reads it (`null` for `undefined`).
    pub fn as_elk_string(&self) -> Option<String> {
        match self {
            OptValue::Str(s) => Some(s.clone()),
            OptValue::Num(n) => Some(crate::svg::Decimal(*n).to_string()),
            OptValue::Bool(b) => Some(b.to_string()),
            OptValue::Undefined => None,
        }
    }
}

/// A `layoutOptions` object: keys in insertion order, with JavaScript object
/// semantics (setting an existing key keeps its place).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct LayoutOptions(pub Vec<(String, OptValue)>);

impl LayoutOptions {
    pub fn get(&self, key: &str) -> Option<&OptValue> {
        self.0.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }
    /// `options[key] = value`.
    pub fn set(&mut self, key: &str, value: OptValue) {
        match self.0.iter_mut().find(|(k, _)| k == key) {
            Some(entry) => entry.1 = value,
            None => self.0.push((key.to_string(), value)),
        }
    }
    /// `delete options[key]`.
    pub fn remove(&mut self, key: &str) {
        self.0.retain(|(k, _)| k != key);
    }
    /// `Object.assign(options, other)`.
    pub fn assign(&mut self, other: &LayoutOptions) {
        for (k, v) in &other.0 {
            self.set(k, v.clone());
        }
    }
    /// Whether the key holds this string.
    pub fn is(&self, key: &str, value: &str) -> bool {
        matches!(self.get(key), Some(OptValue::Str(s)) if s == value)
    }
}

/// A width and a height.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Size {
    pub width: f64,
    pub height: f64,
}

/// `LabelData`: a group's measured title.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct LabelData {
    pub width: f64,
    pub height: f64,
    pub wrapping_width: Option<f64>,
}

/// An ELK node label (a group's title), as ELK placed it.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct NodeLabel {
    pub text: Option<String>,
    pub width: f64,
    pub height: f64,
    /// Relative to the group, once laid out.
    pub x: Option<f64>,
    pub y: Option<f64>,
}

/// `TerminalLabelKey`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum TerminalLabelKey {
    // Class diagrams only place `StartRight` and `EndLeft` labels; the other
    // two come from the ELK oracle fixtures.
    #[cfg_attr(not(test), allow(dead_code))]
    StartLeft,
    StartRight,
    EndLeft,
    #[cfg_attr(not(test), allow(dead_code))]
    EndRight,
}

impl TerminalLabelKey {
    #[cfg(test)]
    pub fn name(self) -> &'static str {
        match self {
            TerminalLabelKey::StartLeft => "startLeft",
            TerminalLabelKey::StartRight => "startRight",
            TerminalLabelKey::EndLeft => "endLeft",
            TerminalLabelKey::EndRight => "endRight",
        }
    }
    #[cfg(test)]
    pub fn from_name(name: &str) -> Option<TerminalLabelKey> {
        Some(match name {
            "startLeft" => TerminalLabelKey::StartLeft,
            "startRight" => TerminalLabelKey::StartRight,
            "endLeft" => TerminalLabelKey::EndLeft,
            "endRight" => TerminalLabelKey::EndRight,
            _ => return None,
        })
    }
    /// `key.startsWith('start')`.
    pub fn at_start(self) -> bool {
        matches!(
            self,
            TerminalLabelKey::StartLeft | TerminalLabelKey::StartRight
        )
    }
    /// `key.endsWith('Right')`.
    pub fn is_right(self) -> bool {
        matches!(
            self,
            TerminalLabelKey::StartRight | TerminalLabelKey::EndRight
        )
    }
}

/// A list keyed by terminal label, in JavaScript object insertion order.
pub(crate) type TerminalMap<T> = Vec<(TerminalLabelKey, T)>;

pub(crate) fn terminal_get<T>(map: &TerminalMap<T>, key: TerminalLabelKey) -> Option<&T> {
    map.iter().find(|(k, _)| *k == key).map(|(_, v)| v)
}

pub(crate) fn terminal_set<T>(map: &mut TerminalMap<T>, key: TerminalLabelKey, value: T) {
    match map.iter_mut().find(|(k, _)| *k == key) {
        Some(entry) => entry.1 = value,
        None => map.push((key, value)),
    }
}

/// A `LayoutData` node: what the ELK glue reads, and what it writes back.
#[derive(Clone, Debug, Default)]
pub(crate) struct Node {
    pub id: String,
    /// The group holding the node.
    pub parent_id: Option<String>,
    pub is_group: bool,
    /// The Mermaid shape (`rect`, `roundedWithTitle`, `noteGroup`, ...).
    pub shape: Option<String>,
    /// The text of a group's title.
    pub label: Option<String>,
    pub padding: Option<f64>,
    /// A group's measured title (`labelBBox`).
    pub label_bbox: Option<Size>,
    pub wrapping_width: Option<f64>,
    /// A group's own direction (`TB`, `LR`, ...).
    pub dir: Option<String>,
    /// Spread the edge ends along the sides (`spreadPorts`, use case actors).
    pub spread_ports: bool,
    /// `metadata.algorithm`: a container's own ELK algorithm.
    pub metadata_algorithm: Option<String>,
    /// Options the diagram already set on the node.
    pub layout_options: Option<LayoutOptions>,
    /// The node's `intersect` function.
    pub outline: Outline,
    /// In: measured size (leaves). Out: drawn size (groups: the frame).
    pub width: Option<f64>,
    pub height: Option<f64>,
    /// Out: center.
    pub x: Option<f64>,
    pub y: Option<f64>,
    /// In: a measured title. Out: the title as ELK saw it (groups).
    pub label_data: Option<LabelData>,
    /// Out: the ELK title label (groups).
    pub labels: Option<Vec<NodeLabel>>,
    /// `layout: grid`: the placement metadata (`row`, `column`, ...).
    pub grid: crate::grid::GridItemMeta,
    /// `layout: grid`: the authored id placement maps refer to
    /// (`placementId`), when it differs from `id`.
    pub placement_id: Option<String>,
    /// `layout: grid`: an edge label helper node (`isEdgeLabel`).
    pub is_edge_label: bool,
    /// `layout: grid`: out, a group's title band (`groupTitleRect`).
    pub group_title_rect: Option<crate::grid::Ltrb>,
}

/// The fields `buildEdgeData` fills in for drawing ([`prepare_layout`]).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct EdgeRender {
    /// The edge type (`arrow_point`, `double_arrow_circle`, ...).
    pub type_: Option<String>,
    /// `stroke`: `normal`, `thick`, `dotted`.
    pub stroke: Option<String>,
    pub minlen: Option<f64>,
    pub length: Option<f64>,
    pub text: Option<String>,
    pub arrowhead: Option<String>,
    pub thickness: Option<String>,
    pub pattern: Option<String>,
    pub style: Option<Vec<String>>,
    pub label_style: Option<Vec<String>>,
    pub classes: Option<String>,
    /// `curve`/`interpolate`: the curve name (`rounded`, `basis`, ...).
    pub curve: Option<String>,
    pub interpolate: Option<String>,
    pub arrowhead_style: Option<String>,
    pub labelpos: Option<String>,
    pub label_type: Option<String>,
}

/// A `LayoutData` edge: what the ELK glue reads, and what it writes back.
#[derive(Clone, Debug, Default)]
pub(crate) struct Edge {
    pub id: String,
    pub start: Option<String>,
    pub end: Option<String>,
    /// The center label text.
    pub label: Option<String>,
    /// The center label size.
    pub width: Option<f64>,
    pub height: Option<f64>,
    pub arrow_type_start: Option<String>,
    pub arrow_type_end: Option<String>,
    /// `drawsMarginMarkers`: the neo look draws the margin variant of the
    /// markers, unless the edge animates.
    pub margin_markers: bool,
    pub start_label_left: Option<String>,
    pub start_label_right: Option<String>,
    pub end_label_left: Option<String>,
    pub end_label_right: Option<String>,
    /// Measured terminal labels, in the diagram's insertion order.
    pub terminal_label_sizes: Option<TerminalMap<Size>>,
    /// Render fields ([`prepare_layout`]).
    pub render: EdgeRender,
    /// Out: the route, cut at the node outlines.
    pub points: Option<Vec<P>>,
    /// Out: `rounded` (routed) or `linear` (straight fallback).
    pub curve: Option<String>,
    /// Out: center label center.
    pub x: Option<f64>,
    pub y: Option<f64>,
    /// Out: terminal label centers.
    pub terminal_label_centers: Option<TerminalMap<P>>,
    /// `layout: grid`: the helper node holding the label (`labelNodeId`).
    pub label_node_id: Option<String>,
    /// `layout: grid`: out, the rounded corner radius (`cornerRadius`).
    pub corner_radius: Option<f64>,
}

/// `config.elk`.
#[derive(Clone, Debug, Default)]
pub(crate) struct ElkConfig {
    pub merge_edges: Option<bool>,
    pub straighten_edges: Option<bool>,
    /// `lineHops`: `false`, `true`, `"arc"` or `"gap"`.
    pub line_hops: Option<OptValue>,
    pub preset: Option<String>,
    pub node_placement_strategy: Option<String>,
    pub node_placement_alignment: Option<String>,
    pub cycle_breaking_strategy: Option<String>,
    pub layering_strategy: Option<String>,
    pub layering_layer_bound: Option<f64>,
    pub force_node_model_order: Option<bool>,
    pub consider_model_order: Option<String>,
    pub keep_entry_node_on_top: Option<bool>,
    pub orient_feedback_edges: Option<bool>,
}

/// `LayoutData` with the parts of the render context the ELK glue reads.
#[derive(Clone, Debug, Default)]
pub(crate) struct LayoutData {
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
    /// `TB`, `TD`, `BT`, `LR`, `RL`.
    pub direction: Option<String>,
    /// `config.elk`.
    pub elk: Option<ElkConfig>,
    /// `config.flowchart.wrappingWidth`.
    pub flowchart_wrapping_width: Option<f64>,
    /// `config.curve`, for [`prepare_layout`].
    pub conf_curve: Option<String>,
    /// `edges.defaultInterpolate`, for [`prepare_layout`].
    pub default_interpolate: Option<String>,
    /// `edges.defaultStyle`, for [`prepare_layout`].
    pub default_style: Option<Vec<String>>,
    /// The ELK algorithm (`elk.layered` for `layout: elk`).
    pub algorithm: Option<String>,
    /// `rootLayoutOptions` (experiments; Mermaid never sets it).
    pub root_layout_options: Option<LayoutOptions>,
    /// `config.grid`, for `layout: grid`.
    pub grid: Option<crate::config::Value>,
}
