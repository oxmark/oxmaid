//! Mermaid 12.4's `layout: layered` engine (`rendering-util/layout-algorithms/layered`).
//!
//! - [`engine`]: `layered.ts`, the layered layout of one flat graph.
//! - `compound`: `compound.ts`, nested groups laid out level by level.
//! - this module: `index.ts`, the `LayoutGraph` → `LayoutModel` engine.

#![allow(dead_code)]

pub(crate) mod engine;
pub(crate) mod mermaid;
pub(crate) mod route_path;
#[cfg(test)]
mod tests;

/// Flow direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Dir {
    TB,
    BT,
    LR,
    RL,
}

/// A side of a box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Side {
    Top,
    Right,
    Bottom,
    Left,
}

/// A route point; `h` is true where the route runs into it horizontally.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct RoutePoint {
    pub x: f64,
    pub y: f64,
    pub h: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct LayoutNode {
    pub id: String,
    pub width: f64,
    pub height: f64,
    pub parent: Option<String>,
    pub span: Option<f64>,
}

#[derive(Clone, Debug)]
pub(crate) struct LayoutEdge {
    pub id: String,
    pub source: String,
    pub target: String,
    pub min_len: f64,
    /// Label (width, height).
    pub label: Option<(f64, f64)>,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Pad {
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
    pub left: f64,
}

#[derive(Clone, Debug)]
pub(crate) struct LayoutGroup {
    pub id: String,
    pub parent: Option<String>,
    pub direction: Option<Dir>,
    pub padding: Pad,
    /// Title (width, height).
    pub title: Option<(f64, f64)>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Routing {
    Curved,
    Stepped,
    Straight,
}

#[derive(Clone, Debug)]
pub(crate) struct LayoutGraph {
    pub direction: Dir,
    pub nodes: Vec<LayoutNode>,
    pub edges: Vec<LayoutEdge>,
    pub groups: Vec<LayoutGroup>,
    /// node, rank, edge spacing.
    pub spacing: (f64, f64, f64),
    pub diagram_padding: Option<f64>,
    pub routing: Option<Routing>,
    pub head_room: Option<f64>,
    pub available_width: Option<f64>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct ModelBox {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Debug)]
pub(crate) struct ModelEdge {
    pub points: Vec<RoutePoint>,
    pub label: Option<(f64, f64)>,
    pub ports: (Side, Side),
}

#[derive(Clone, Debug)]
pub(crate) struct ModelGroup {
    pub bbox: ModelBox,
    /// Centre of the title band.
    pub title: (f64, f64),
}

/// The engine's output. Maps are kept in insertion order, as JS `Map`s are.
#[derive(Clone, Debug)]
pub(crate) struct LayoutModel {
    pub width: f64,
    pub height: f64,
    pub nodes: Vec<(String, ModelBox)>,
    pub edges: Vec<(String, ModelEdge)>,
    pub groups: Vec<(String, ModelGroup)>,
    pub direction: Dir,
}

/// `layered(graph)`: lays out the graph, or an error message where the JS
/// engine throws.
pub(crate) fn layered(_graph: &LayoutGraph) -> Result<LayoutModel, String> {
    todo!("index.ts")
}
