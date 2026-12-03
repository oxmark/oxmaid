//! Mermaid Venn diagrams.

pub(crate) mod jsmath;
mod layout;
mod parser;
mod render;

pub use parser::parse;
pub use render::render;

use crate::config::DiagramConfig;
use std::collections::BTreeMap;

/// An area-weighted Venn diagram.
#[derive(Debug, Clone, PartialEq)]
pub struct Venn {
    pub title: Option<String>,
    pub regions: Vec<Region>,
    pub text_nodes: Vec<TextNode>,
    pub styles: BTreeMap<Vec<String>, BTreeMap<String, String>>,
    pub config: DiagramConfig,
}

/// A single set or a region shared by more than one set.
#[derive(Debug, Clone, PartialEq)]
pub struct Region {
    pub sets: Vec<String>,
    pub size: f64,
    pub label: Option<String>,
}

/// Additional text in a Venn region.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextNode {
    pub sets: Vec<String>,
    pub id: String,
    pub label: Option<String>,
}
