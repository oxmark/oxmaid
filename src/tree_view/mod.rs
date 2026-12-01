//! Mermaid TreeView diagrams.

mod metrics;
mod parser;
mod render;

pub use parser::parse;
pub use render::render;

use crate::config::DiagramConfig;

/// A file and folder tree in depth-first source order.
#[derive(Debug, Clone, PartialEq)]
pub struct TreeView {
    pub nodes: Vec<Node>,
    pub title: Option<String>,
    pub acc_title: Option<String>,
    pub acc_description: Option<String>,
    pub config: DiagramConfig,
}

/// A named file or directory with optional presentation annotations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    pub name: String,
    pub directory: bool,
    /// Index of this node's parent in [`TreeView::nodes`].
    pub parent: Option<usize>,
    pub description: Option<String>,
    pub class: Option<String>,
    pub icon: Option<String>,
}
