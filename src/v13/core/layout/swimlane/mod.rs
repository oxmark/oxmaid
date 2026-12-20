//! The `swimlane` layout engine: `packages/core/src/layout/swimlane` of Mermaid 13.0.0
//! (`index.ts`, `swimlane.ts`, `layoutData.ts`, `compare.ts`, `pointKeys.ts`, `config.ts`).
//!
//! Lanes are the top-level groups; nodes outside every group share the default lane
//! `__swimlane_default__`. The engine is v12's swimlane layout (Sugiyama phases, an
//! orthogonal router and a long chain of post-processing passes) on an internal, mutable
//! [`Data`] built from a [`LayoutGraph`] (`adapter.rs`), ported pass for pass with the same
//! floating-point arithmetic, so routes come out bit for bit as Mermaid's.

// The passes mirror Mermaid's TypeScript loop for loop, so its index loops,
// counters and argument lists are kept as they are.
#![allow(
    clippy::needless_range_loop,
    clippy::explicit_counter_loop,
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::collapsible_else_if,
    clippy::collapsible_if,
    clippy::nonminimal_bool
)]

mod adapter;
mod config;
mod coordinates;
#[cfg(test)]
pub(crate) mod debug;
mod direction;
mod edge_labels;
mod graph;
mod helpers;
mod lane_fit;
mod lanes;
mod layering;
mod nested_titles;
mod ordering;
mod pipeline;
mod post;
mod reattach;
mod router;
mod self_loops;
mod sort;

use std::cmp::Ordering;

use super::title_ladder::layout_titles;
use super::types::{Dir, LayoutError, LayoutGraph, LayoutModel, LayoutWarning, Sides4, Size};
use crate::grid::hash::HashMap;
use crate::v13::core::config::{Map, Value};

/// A point (`{ x, y }`).
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub(crate) struct Pt {
    pub x: f64,
    pub y: f64,
}

pub(crate) const fn pt(x: f64, y: f64) -> Pt {
    Pt { x, y }
}

impl Pt {
    /// `p[axis]`.
    #[inline]
    pub fn get(self, axis: Axis) -> f64 {
        match axis {
            Axis::X => self.x,
            Axis::Y => self.y,
        }
    }

    /// `p[axis] = v`.
    #[inline]
    pub fn set(&mut self, axis: Axis, v: f64) {
        match axis {
            Axis::X => self.x = v,
            Axis::Y => self.y = v,
        }
    }

    /// `{ ...p, [axis]: v }`.
    #[inline]
    pub fn with(self, axis: Axis, v: f64) -> Pt {
        let mut p = self;
        p.set(axis, v);
        p
    }
}

/// `'x' | 'y'`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Axis {
    X,
    Y,
}

impl Axis {
    pub fn other(self) -> Axis {
        match self {
            Axis::X => Axis::Y,
            Axis::Y => Axis::X,
        }
    }
}

/// `Box`: `{ left, right, top, bottom }`.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub(crate) struct Rect {
    pub left: f64,
    pub right: f64,
    pub top: f64,
    pub bottom: f64,
}

impl Rect {
    /// `[lo, hi]` along `axis`: `left`/`right` or `top`/`bottom`.
    pub fn lo(&self, axis: Axis) -> f64 {
        match axis {
            Axis::X => self.left,
            Axis::Y => self.top,
        }
    }

    pub fn hi(&self, axis: Axis) -> f64 {
        match axis {
            Axis::X => self.right,
            Axis::Y => self.bottom,
        }
    }

    pub fn set_lo(&mut self, axis: Axis, v: f64) {
        match axis {
            Axis::X => self.left = v,
            Axis::Y => self.top = v,
        }
    }

    pub fn set_hi(&mut self, axis: Axis, v: f64) {
        match axis {
            Axis::X => self.right = v,
            Axis::Y => self.bottom = v,
        }
    }
}

/// `RectSide`: `'top' | 'bottom' | 'left' | 'right'`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum RSide {
    Top,
    Bottom,
    Left,
    Right,
}

/// `['top', 'bottom', 'left', 'right']`.
pub(crate) const RSIDES: [RSide; 4] = [RSide::Top, RSide::Bottom, RSide::Left, RSide::Right];

impl RSide {
    /// `side === 'left' || side === 'right'`.
    pub fn horizontal(self) -> bool {
        matches!(self, RSide::Left | RSide::Right)
    }
}

/// A `layoutData.ts` node: a node, a group (lane or nested box), or an edge-label node.
#[derive(Clone, Debug, Default)]
pub(crate) struct Node {
    pub id: String,
    pub is_group: bool,
    pub parent_id: Option<String>,
    pub width: Option<f64>,
    pub height: Option<f64>,
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub padding: Option<f64>,
    pub padding_box: Option<Sides4>,
    pub title_size: Option<Size>,
    pub is_edge_label: bool,
    pub is_dummy: bool,
    /// An edge-label node's edge ends.
    pub edge_start: Option<String>,
    pub edge_end: Option<String>,
    /// Layer and place in it, written back after ordering.
    pub layer: Option<f64>,
    pub order: Option<f64>,
    pub group_title_rect: Option<Rect>,
    pub swimlane_content_top: Option<f64>,
    pub direction: Option<Dir>,
    pub shape: Option<String>,
}

impl Node {
    /// `n[axis]`.
    #[inline]
    pub fn at(&self, axis: Axis) -> Option<f64> {
        match axis {
            Axis::X => self.x,
            Axis::Y => self.y,
        }
    }

    #[inline]
    pub fn set_at(&mut self, axis: Axis, v: Option<f64>) {
        match axis {
            Axis::X => self.x = v,
            Axis::Y => self.y = v,
        }
    }

    /// `axis === 'x' ? n.width : n.height`.
    #[inline]
    pub fn size(&self, axis: Axis) -> Option<f64> {
        match axis {
            Axis::X => self.width,
            Axis::Y => self.height,
        }
    }

    #[inline]
    pub fn set_size(&mut self, axis: Axis, v: Option<f64>) {
        match axis {
            Axis::X => self.width = v,
            Axis::Y => self.height = v,
        }
    }

    pub fn parent(&self) -> Option<&str> {
        self.parent_id.as_deref()
    }
}

/// A `layoutData.ts` edge.
#[derive(Clone, Debug, Default)]
pub(crate) struct Edge {
    pub id: String,
    pub start: String,
    pub end: String,
    pub label: Option<Size>,
    pub label_node_id: Option<String>,
    pub is_layout_only: bool,
    pub points: Option<Vec<Pt>>,
}

impl Edge {
    /// `e.points ?? []`.
    pub fn pts(&self) -> &[Pt] {
        self.points.as_deref().unwrap_or(&[])
    }
}

/// `SwimlaneTuning`: what v12 read from `config.swimlane`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Tuning {
    pub ignore_cross_lane_edges: Option<bool>,
    pub optimize_ranks_by_crossings: Option<bool>,
    pub automatic_lane_ordering: Option<bool>,
}

/// `LayoutData`.
#[derive(Clone, Debug, Default)]
pub(crate) struct Data {
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
    pub direction: Dir,
    pub lane_order: Option<Vec<String>>,
    pub fixed_ranks: Option<HashMap<String, f64>>,
    /// `config.flowchart.nodeSpacing`.
    pub node_spacing: f64,
    /// `config.flowchart.rankSpacing`.
    pub rank_spacing: f64,
    pub tuning: Tuning,
}

/// `new Map(nodes.map((n) => [n.id, n]))`: each id to the index of its last node.
pub(crate) fn index_nodes(nodes: &[Node]) -> HashMap<&str, usize> {
    let mut map = HashMap::with_capacity_and_hasher(nodes.len(), Default::default());
    for (i, n) in nodes.iter().enumerate() {
        map.insert(n.id.as_str(), i);
    }
    map
}

/// Owned-key variant of [`index_nodes`], for passes that mutate the nodes.
pub(crate) fn index_nodes_owned(nodes: &[Node]) -> HashMap<String, usize> {
    let mut map = HashMap::with_capacity_and_hasher(nodes.len(), Default::default());
    for (i, n) in nodes.iter().enumerate() {
        map.insert(n.id.clone(), i);
    }
    map
}

/// The indices of `new Map(nodes.map(...)).values()`, in iteration order: each id at its
/// first position, holding its last node.
pub(crate) fn map_order(nodes: &[Node]) -> Vec<usize> {
    let mut slot: HashMap<&str, usize> =
        HashMap::with_capacity_and_hasher(nodes.len(), Default::default());
    let mut order: Vec<usize> = Vec::with_capacity(nodes.len());
    for (i, n) in nodes.iter().enumerate() {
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

/// `byCodeUnit` (`compare.ts`): strings by UTF-16 code unit.
pub(crate) fn by_code_unit(a: &str, b: &str) -> Ordering {
    if a.is_ascii() && b.is_ascii() {
        return a.as_bytes().cmp(b.as_bytes());
    }
    a.encode_utf16().cmp(b.encode_utf16())
}

/// JavaScript's `a < b` on strings.
pub(crate) fn js_lt(a: &str, b: &str) -> bool {
    by_code_unit(a, b) == Ordering::Less
}

/// `Array.prototype.sort` with a comparator, as V8 runs it: for fewer than 64 elements TimSort
/// is one run grown by binary insertion; longer arrays get V8's whole TimSort ([`sort`]). Both
/// are reproduced exactly, even for comparators that are not a total order.
pub(crate) fn js_sort<T>(v: &mut [T], mut cmp: impl FnMut(&T, &T) -> Ordering) {
    let n = v.len();
    if n < 2 {
        return;
    }
    if n >= 64 {
        sort::timsort(v, &mut cmp);
        return;
    }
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

/// A numeric comparator result (`a - b`) as `sort` reads it: NaN counts as equal.
#[inline]
pub(crate) fn ord(v: f64) -> Ordering {
    if v < 0.0 {
        Ordering::Less
    } else if v > 0.0 {
        Ordering::Greater
    } else {
        Ordering::Equal
    }
}

/// `Math.sign`.
#[inline]
pub(crate) fn sign(v: f64) -> f64 {
    if v > 0.0 {
        1.0
    } else if v < 0.0 {
        -1.0
    } else {
        v
    }
}

/// `Math.min(a, b)`: NaN wins, and -0 is below 0.
#[inline]
pub(crate) fn jmin(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a < b || (a == b && a.is_sign_negative()) {
        a
    } else {
        b
    }
}

/// `Math.max(a, b)`.
#[inline]
pub(crate) fn jmax(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a > b || (a == b && b.is_sign_negative()) {
        a
    } else {
        b
    }
}

/// `Math.min(...values)` (Infinity when empty).
pub(crate) fn min_of(values: impl IntoIterator<Item = f64>) -> f64 {
    values.into_iter().fold(f64::INFINITY, jmin)
}

/// `Math.max(...values)` (-Infinity when empty).
pub(crate) fn max_of(values: impl IntoIterator<Item = f64>) -> f64 {
    values.into_iter().fold(f64::NEG_INFINITY, jmax)
}

/// `Math.hypot(a, b)`, as V8 computes it.
#[inline]
pub(crate) fn hypot(a: f64, b: f64) -> f64 {
    crate::fdlibm::hypot(a, b)
}

/// `Math.round`.
#[inline]
pub(crate) fn js_round(v: f64) -> f64 {
    super::js_round(v)
}

/// `x.toFixed(digits)`.
pub(crate) fn to_fixed(v: f64, digits: usize) -> String {
    crate::v13::core::svg::escape::to_fixed(v, digits)
}

/// `PointKeys` (`pointKeys.ts`): `${x.toFixed(d)},${y.toFixed(d)}` for each point, made once.
pub(crate) struct PointKeys {
    digits: usize,
    keys: HashMap<(u64, u64), std::rc::Rc<str>>,
}

impl PointKeys {
    pub fn new(digits: usize) -> Self {
        PointKeys {
            digits,
            keys: HashMap::default(),
        }
    }

    pub fn key(&mut self, x: f64, y: f64) -> std::rc::Rc<str> {
        // A JS Map keys by SameValueZero: both zeros alike, NaN alike.
        let k = (num_key(x), num_key(y));
        let digits = self.digits;
        self.keys
            .entry(k)
            .or_insert_with(|| format!("{},{}", to_fixed(x, digits), to_fixed(y, digits)).into())
            .clone()
    }
}

/// `PointKeys(3)`'s strings, as small numbers: each distinct coordinate is spelled with
/// `toFixed(3)` once, and equal spellings share a number.
#[derive(Default)]
pub(crate) struct FixedKeys {
    by_value: HashMap<u64, u32>,
    by_text: HashMap<String, u32>,
}

impl FixedKeys {
    pub(crate) fn key(&mut self, v: f64) -> u32 {
        if let Some(&k) = self.by_value.get(&num_key(v)) {
            return k;
        }
        let next = self.by_text.len() as u32;
        let k = *self.by_text.entry(to_fixed(v, 3)).or_insert(next);
        self.by_value.insert(num_key(v), k);
        k
    }

    /// `pathKey`: equal exactly when the `toFixed(3)` spellings are.
    pub(crate) fn path(&mut self, path: &[Pt]) -> Vec<u32> {
        let mut out = Vec::with_capacity(2 * path.len());
        for p in path {
            out.push(self.key(p.x));
            out.push(self.key(p.y));
        }
        out
    }
}

/// The bits of a number as a `Map`/`Set` key (SameValueZero).
#[inline]
pub(crate) fn num_key(v: f64) -> u64 {
    if v == 0.0 {
        0
    } else if v.is_nan() {
        f64::NAN.to_bits()
    } else {
        v.to_bits()
    }
}

/// The engine (`swimlane` in `index.ts`, `swimlaneLayout` in `swimlane.ts`).
pub(crate) fn swimlane(graph: &LayoutGraph, tuning: Tuning) -> Result<LayoutModel, LayoutError> {
    swimlane_in_layers(graph, tuning, None)
}

/// `swimlaneInLayers`: the engine with each node's layer given.
pub(crate) fn swimlane_in_layers(
    graph: &LayoutGraph,
    tuning: Tuning,
    fixed_ranks: Option<HashMap<String, f64>>,
) -> Result<LayoutModel, LayoutError> {
    let data = run_swimlane(graph, tuning, fixed_ranks)?;
    Ok(adapter::to_layout_model(graph, data))
}

/// `emptyNestedGroups` (`swimlane.ts`): nested groups with nothing in them take part as nodes.
fn empty_nested_groups(data: &mut Data) -> Vec<usize> {
    let parents: crate::grid::hash::HashSet<&str> =
        data.nodes.iter().filter_map(|n| n.parent()).collect();
    let empty: Vec<usize> = data
        .nodes
        .iter()
        .enumerate()
        .filter(|(_, n)| n.is_group && n.parent_id.is_some() && !parents.contains(n.id.as_str()))
        .map(|(i, _)| i)
        .collect();
    for &i in &empty {
        let g = &mut data.nodes[i];
        let pad = g.padding_box.unwrap_or_default();
        g.is_group = false;
        let tw = g.title_size.map_or(0.0, |t| t.width);
        let th = g.title_size.map_or(0.0, |t| t.height);
        g.width = Some(pad.left + pad.right + tw);
        g.height = Some(jmax(pad.top, th) + pad.bottom);
    }
    empty
}

/// `runSwimlane` (`swimlane.ts`).
fn run_swimlane(
    graph: &LayoutGraph,
    tuning: Tuning,
    fixed_ranks: Option<HashMap<String, f64>>,
) -> Result<Data, LayoutError> {
    let mut data = adapter::to_layout_data(graph, tuning)?;
    if fixed_ranks.is_some() {
        data.fixed_ranks = fixed_ranks;
    }
    let empty = empty_nested_groups(&mut data);
    helpers::prepare_layout_for_swimlanes(&mut data);
    edge_labels::create_edge_label_nodes(&mut data);
    pipeline::run_swimlane_layout_core(&mut data);
    for i in empty {
        data.nodes[i].is_group = true;
    }
    Ok(data)
}

/// The engine's tuning, `config.swimlane` (`swimlane(graph, ctx)`).
fn tuning(config: &Map) -> Tuning {
    let own = match config.get("swimlane") {
        Some(Value::Obj(m)) => Some(m),
        _ => None,
    };
    let flag = |key: &str| match own.and_then(|m| m.get(key)) {
        None | Some(Value::Null) => None,
        Some(Value::Bool(b)) => Some(*b),
        Some(v) => Some(v.truthy()),
    };
    Tuning {
        ignore_cross_lane_edges: flag("ignoreCrossLaneEdges"),
        optimize_ranks_by_crossings: flag("optimizeRanksByCrossings"),
        automatic_lane_ordering: flag("automaticLaneOrdering"),
    }
}

/// `ctx.layout(graph)` with the `swimlane` engine (`layoutCall`, any graph diagram may select
/// it, D535), through `layoutTitles`. An input the engine
/// refuses (Mermaid 13 fails the render) lays out nothing.
pub(crate) fn layout_call(graph: &LayoutGraph, config: &Map) -> LayoutModel {
    let engine = |g: &LayoutGraph, _w: &mut Vec<LayoutWarning>| swimlane(g, tuning(config));
    layout_titles(&engine, graph, &mut Vec::new()).unwrap_or_else(|_| LayoutModel {
        direction: graph.direction,
        ..LayoutModel::default()
    })
}
