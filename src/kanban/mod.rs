//! Mermaid Kanban boards.

mod parser;
mod render;

pub use parser::parse;
pub use render::render;

use crate::config::DiagramConfig;

/// A Kanban board with its columns in source order.
#[derive(Debug, Clone, PartialEq)]
pub struct Kanban {
    pub columns: Vec<Column>,
    pub config: DiagramConfig,
}

/// A section of the board.
#[derive(Debug, Clone, PartialEq)]
pub struct Column {
    pub heading: Item,
    pub cards: Vec<Item>,
}

/// A board heading or task.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub id: String,
    pub label: String,
    pub assigned: Option<String>,
    pub ticket: Option<String>,
    pub priority: Option<String>,
    pub icon: Option<String>,
    pub class: Option<String>,
}
