//! Mermaid 12.3's swimlane layout (`rendering-util/layout-algorithms/swimlanes`),
//! ported step by step: the same phases, in the same order, with the same
//! floating-point arithmetic, so node positions and edge routes come out
//! identical.
//!
//! The data model mirrors Mermaid's `LayoutData`: nodes (lanes, flowchart
//! vertices and edge-label nodes) and edges, looked up by id.

// The phases mirror Mermaid's TypeScript loop for loop, so its index loops
// and counters are kept as they are.
#![allow(
    clippy::needless_range_loop,
    clippy::explicit_counter_loop,
    clippy::type_complexity
)]

mod crossings;
mod detour;
mod endpoints;
mod geometry;
mod jogs;
mod labels;
mod nudge;
mod post;
mod router;
mod siblings;
mod sugiyama;
mod terminal_align;
mod terminal_lanes;

use std::cmp::Ordering;
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct Pt {
    pub x: f64,
    pub y: f64,
}

pub(crate) fn pt(x: f64, y: f64) -> Pt {
    Pt { x, y }
}

/// `{ left, right, top, bottom }`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct Bounds {
    pub left: f64,
    pub right: f64,
    pub top: f64,
    pub bottom: f64,
}

/// A `LayoutData` node.
#[derive(Debug, Clone, Default)]
pub(crate) struct LNode {
    pub id: String,
    pub is_group: bool,
    pub parent_id: Option<String>,
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub width: Option<f64>,
    pub height: Option<f64>,
    pub padding: Option<f64>,
    pub shape: String,
    pub is_edge_label: bool,
    pub swimlane_content_top: Option<f64>,
    pub group_title_rect: Option<Bounds>,
}

/// A `LayoutData` edge.
#[derive(Debug, Clone, Default)]
pub(crate) struct LEdge {
    pub id: String,
    pub start: String,
    pub end: String,
    pub label_node_id: Option<String>,
    pub is_layout_only: bool,
    pub points: Option<Vec<Pt>>,
    pub curve: Option<String>,
    /// Index of the flowchart edge it draws.
    pub source: Option<usize>,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Layout {
    pub nodes: Vec<LNode>,
    pub edges: Vec<LEdge>,
    pub direction: String,
    pub node_gap: f64,
    pub layer_gap: f64,
    pub ignore_cross_lane_edges: bool,
    pub optimize_ranks_by_crossings: bool,
    pub automatic_lane_ordering: bool,
}

impl Layout {
    pub(crate) fn index(&self) -> HashMap<String, usize> {
        let mut map = HashMap::new();
        for (i, n) in self.nodes.iter().enumerate() {
            // `new Map(nodes.map(...))`: the last node with an id wins.
            map.insert(n.id.clone(), i);
        }
        map
    }
}

/// The nodes of `new Map(nodes.map((n) => [n.id, n]))` in iteration order:
/// each id at its first position, holding its last node.
pub(crate) fn map_order(layout: &Layout) -> Vec<usize> {
    let mut slot: HashMap<&str, usize> = HashMap::new();
    let mut order: Vec<usize> = Vec::new();
    for (i, n) in layout.nodes.iter().enumerate() {
        match slot.get(n.id.as_str()) {
            Some(&k) => order[k] = i,
            None => {
                slot.insert(n.id.as_str(), order.len());
                order.push(i);
            }
        }
    }
    order
}

/// JavaScript's `String.prototype.localeCompare` in Chromium (ICU root
/// collation) for the characters ids are made of: punctuation, then digits,
/// then letters, ignoring case first and putting lowercase first on ties.
pub(crate) fn locale_cmp(a: &str, b: &str) -> Ordering {
    fn primary(c: char) -> (u32, u32) {
        const PUNCT: &str = "_-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$";
        if c.is_whitespace() {
            return (0, c as u32);
        }
        if let Some(i) = PUNCT.find(c) {
            return (1, i as u32);
        }
        if c.is_ascii_digit() {
            return (2, c as u32);
        }
        if c.is_ascii_alphabetic() {
            return (3, c.to_ascii_lowercase() as u32);
        }
        (4, c as u32)
    }
    let pa: Vec<_> = a.chars().map(primary).collect();
    let pb: Vec<_> = b.chars().map(primary).collect();
    match pa.cmp(&pb) {
        Ordering::Equal => {}
        other => return other,
    }
    let ta: Vec<_> = a.chars().map(|c| c.is_ascii_uppercase()).collect();
    let tb: Vec<_> = b.chars().map(|c| c.is_ascii_uppercase()).collect();
    ta.cmp(&tb)
}

/// JavaScript's default `<` on strings: UTF-16 code units.
pub(crate) fn js_str_lt(a: &str, b: &str) -> bool {
    a.encode_utf16().lt(b.encode_utf16())
}

/// JavaScript's default `Array.prototype.sort()` (no comparator): by UTF-16
/// code units.
pub(crate) fn js_default_sort(v: &mut [String]) {
    v.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
}

/// `Array.prototype.sort` with a comparator, as V8 runs it: for arrays
/// shorter than 64 elements TimSort is a single run grown by binary
/// insertion, which this reproduces exactly, even for comparators that are
/// not a total order. Longer arrays use a stable merge sort, which agrees
/// with V8 for consistent comparators.
pub(crate) fn js_sort<T>(v: &mut [T], mut cmp: impl FnMut(&T, &T) -> Ordering) {
    let n = v.len();
    if n < 2 {
        return;
    }
    if n >= 64 {
        v.sort_by(cmp);
        return;
    }
    // CountAndMakeRun(0, n)
    let mut run = 2;
    let descending = cmp(&v[1], &v[0]) == Ordering::Less;
    let mut idx = 2;
    while idx < n {
        let order = cmp(&v[idx], &v[idx - 1]);
        if descending {
            if order != Ordering::Less {
                break;
            }
        } else if order == Ordering::Less {
            break;
        }
        run += 1;
        idx += 1;
    }
    if descending {
        v[..run].reverse();
    }
    // BinaryInsertionSort(0, run, n)
    for start in run..n {
        let (mut left, mut right) = (0, start);
        while left < right {
            let mid = left + ((right - left) >> 1);
            if cmp(&v[start], &v[mid]) == Ordering::Less {
                right = mid;
            } else {
                left = mid + 1;
            }
        }
        v[left..=start].rotate_right(1);
    }
}

/// A comparator result as JavaScript's `sort` reads it.
pub(crate) fn num_ord(v: f64) -> Ordering {
    if v < 0.0 {
        Ordering::Less
    } else if v > 0.0 {
        Ordering::Greater
    } else {
        Ordering::Equal
    }
}

/// JavaScript's `Math.sign`.
pub(crate) fn sign(v: f64) -> f64 {
    if v > 0.0 {
        1.0
    } else if v < 0.0 {
        -1.0
    } else {
        v
    }
}

/// Mermaid's `buildLaneModel`.
pub(crate) struct LaneModel {
    lanes: std::collections::HashSet<String>,
    parent: HashMap<String, Option<String>>,
}

impl LaneModel {
    pub(crate) fn new(nodes: &[LNode]) -> Self {
        let mut parent = HashMap::new();
        for n in nodes {
            parent.insert(n.id.clone(), n.parent_id.clone());
        }
        // Flowcharts never mark pools, so every top-level group is a lane.
        let lanes = nodes
            .iter()
            .filter(|n| n.is_group && n.parent_id.is_none())
            .map(|n| n.id.clone())
            .collect();
        LaneModel { lanes, parent }
    }

    pub(crate) fn is_lane(&self, id: &str) -> bool {
        self.lanes.contains(id)
    }

    /// The lane above `id`, walking its ancestors (not `id` itself).
    pub(crate) fn lane_id_of(&self, id: &str) -> Option<String> {
        let mut seen = std::collections::HashSet::new();
        seen.insert(id.to_string());
        let mut current = self.parent.get(id).cloned().flatten();
        while let Some(c) = current {
            if seen.contains(&c) {
                break;
            }
            if self.lanes.contains(&c) {
                return Some(c);
            }
            seen.insert(c.clone());
            current = self.parent.get(&c).cloned().flatten();
        }
        None
    }
}

/// `runSwimlaneLayoutCore`.
pub(crate) fn run_layout_core(layout: &mut Layout) {
    sugiyama::layout(layout);
    for e in &mut layout.edges {
        e.points = None;
    }
    let direction = layout.direction.clone();
    router::route_edges_orthogonal(layout, &direction);
    for e in &mut layout.edges {
        if e.curve.is_none() || e.curve.as_deref() == Some("basis") {
            e.curve = Some("rounded".into());
        }
    }
    post::post_process(layout, &direction);
}

/// The layout as JSON, for comparing with Mermaid's TypeScript.
#[allow(dead_code)]
pub(crate) fn to_json(layout: &Layout) -> String {
    use std::fmt::Write;
    fn s(v: &str) -> String {
        let mut o = String::from("\"");
        for c in v.chars() {
            match c {
                '"' => o.push_str("\\\""),
                '\\' => o.push_str("\\\\"),
                '\n' => o.push_str("\\n"),
                c if (c as u32) < 0x20 => {
                    let _ = write!(o, "\\u{:04x}", c as u32);
                }
                c => o.push(c),
            }
        }
        o.push('"');
        o
    }
    fn n(v: Option<f64>) -> String {
        v.map_or("null".into(), |v| format!("{v:?}"))
    }
    let mut out = String::from("{\"direction\":");
    out.push_str(&s(&layout.direction));
    let _ = write!(
        out,
        ",\"config\":{{\"flowchart\":{{\"nodeSpacing\":{},\"rankSpacing\":{}}},\"swimlane\":{{\"ignoreCrossLaneEdges\":{},\"optimizeRanksByCrossings\":{},\"automaticLaneOrdering\":{}}}}}",
        layout.node_gap,
        layout.layer_gap,
        layout.ignore_cross_lane_edges,
        layout.optimize_ranks_by_crossings,
        layout.automatic_lane_ordering
    );
    out.push_str(",\"nodes\":[");
    for (i, node) in layout.nodes.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let _ = write!(
            out,
            "{{\"id\":{},\"isGroup\":{},\"shape\":{},\"width\":{},\"height\":{},\"x\":{},\"y\":{}",
            s(&node.id),
            node.is_group,
            s(&node.shape),
            n(node.width),
            n(node.height),
            n(node.x),
            n(node.y)
        );
        if let Some(p) = &node.parent_id {
            let _ = write!(out, ",\"parentId\":{}", s(p));
        }
        if let Some(p) = node.padding {
            let _ = write!(out, ",\"padding\":{p:?}");
        }
        if node.is_edge_label {
            out.push_str(",\"isEdgeLabel\":true,\"isDummy\":true");
        }
        out.push('}');
    }
    out.push_str("],\"edges\":[");
    for (i, e) in layout.edges.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let _ = write!(
            out,
            "{{\"id\":{},\"start\":{},\"end\":{}",
            s(&e.id),
            s(&e.start),
            s(&e.end)
        );
        if let Some(l) = &e.label_node_id {
            let _ = write!(out, ",\"labelNodeId\":{}", s(l));
        }
        if e.is_layout_only {
            out.push_str(",\"isLayoutOnly\":true");
        }
        if let Some(c) = &e.curve {
            let _ = write!(out, ",\"curve\":{}", s(c));
        }
        if let Some(points) = &e.points {
            out.push_str(",\"points\":[");
            for (k, p) in points.iter().enumerate() {
                if k > 0 {
                    out.push(',');
                }
                let _ = write!(out, "{{\"x\":{:?},\"y\":{:?}}}", p.x, p.y);
            }
            out.push(']');
        }
        out.push('}');
    }
    out.push_str("]}");
    out
}
