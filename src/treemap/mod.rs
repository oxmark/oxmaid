//! Mermaid treemaps.

mod geometry;
mod parser;
mod render;

pub use parser::parse;
pub use render::render;

use crate::config::DiagramConfig;

/// Weighted leaves and their enclosing sections in source order.
#[derive(Debug, Clone, PartialEq)]
pub struct Treemap {
    pub nodes: Vec<Node>,
    pub title: Option<String>,
    pub acc_title: Option<String>,
    pub acc_description: Option<String>,
    /// `classDef` styles in definition order, split like Mermaid's `addClass`.
    pub classes: Vec<(String, Vec<String>)>,
    pub config: DiagramConfig,
}

/// A treemap section or a leaf with a numeric value.
#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    pub name: String,
    pub value: Option<f64>,
    pub parent: Option<usize>,
    pub class: Option<String>,
}
