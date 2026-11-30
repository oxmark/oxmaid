//! Mermaid block diagrams with explicit grid layout.

mod parser;
mod render;

pub use parser::parse;
pub use render::render;

use crate::config::DiagramConfig;
use std::collections::BTreeMap;

/// A block diagram and its nested grids.
#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    pub columns: Option<usize>,
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
    pub classes: BTreeMap<String, BTreeMap<String, String>>,
    pub config: DiagramConfig,
}

/// One cell, blank space, or nested grid in source order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    pub id: String,
    pub label: String,
    pub shape: Shape,
    pub parent: Option<usize>,
    pub span: usize,
    pub columns: Option<usize>,
    pub directions: Vec<Direction>,
    pub classes: Vec<String>,
    pub style: BTreeMap<String, String>,
}

/// Supported block shapes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    Rect,
    Round,
    Stadium,
    Circle,
    DoubleCircle,
    Diamond,
    Hexagon,
    Subroutine,
    Cylinder,
    Flag,
    LeanRight,
    LeanLeft,
    Trapezoid,
    InvertedTrapezoid,
    Arrow,
    Space,
    Composite,
}

/// Head direction on an arrow-shaped block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Left,
    Right,
    Up,
    Down,
}

/// One relationship between blocks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edge {
    pub from: String,
    pub to: String,
    pub label: Option<String>,
    pub operator: String,
}
