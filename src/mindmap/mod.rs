//! Mermaid Mindmap diagrams (`mindmap`).

use crate::config::DiagramConfig;

mod arcs;
mod cose;
mod libm32;
mod parser;
mod render;
mod style;

pub use parser::parse;
pub use render::render;

/// Mindmap node shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    Default,
    Square,
    Rounded,
    Circle,
    Cloud,
    Bang,
    Hexagon,
}

/// A node in source order. Parent and child indices address [`Mindmap::nodes`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    pub id: String,
    pub label: String,
    pub shape: Shape,
    /// Indentation relative to the root, counted in UTF-16 code units.
    pub level: usize,
    /// Number of parent links between this node and the root.
    pub depth: usize,
    pub parent: Option<usize>,
    pub children: Vec<usize>,
    pub class: Option<String>,
    pub icon: Option<String>,
}

/// A parsed hierarchy. The root, when present, is the first node.
#[derive(Debug, Clone, PartialEq)]
pub struct Mindmap {
    pub nodes: Vec<Node>,
    pub config: DiagramConfig,
}
