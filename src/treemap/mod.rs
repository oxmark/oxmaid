//! Mermaid treemaps.

mod geometry;
mod parser;
mod render;
mod theme;

pub use parser::parse;
pub use render::render;

use crate::config::DiagramConfig;
use std::collections::BTreeMap;

/// Weighted leaves and their enclosing sections in source order.
#[derive(Debug, Clone, PartialEq)]
pub struct Treemap {
    pub nodes: Vec<Node>,
    pub title: Option<String>,
    pub acc_title: Option<String>,
    pub acc_description: Option<String>,
    pub classes: BTreeMap<String, BTreeMap<String, String>>,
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
