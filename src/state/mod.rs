//! State diagrams (`stateDiagram` and `stateDiagram-v2`).

mod emit;
mod geometry;

mod parser;
mod render;

pub use parser::parse;
pub use render::render;

use crate::config::DiagramConfig;
use crate::flowchart::{ClassDef, Direction, StyleProp};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StateKind {
    #[default]
    Normal,
    Composite,
    Concurrent,
    Start,
    End,
    Fork,
    Join,
    Choice,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoteSide {
    Left,
    Right,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    pub side: NoteSide,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Node {
    pub id: String,
    pub kind: StateKind,
    /// Immediate composite or concurrency region, indexed in [`State::nodes`].
    pub parent: Option<usize>,
    pub descriptions: Vec<String>,
    pub direction: Direction,
    pub classes: Vec<String>,
    pub styles: Vec<StyleProp>,
    pub notes: Vec<Note>,
    pub link: Option<String>,
    pub tooltip: Option<String>,
    /// Mermaid's item counter when the state was last visited: the number
    /// in its DOM id (`state-<id>-<n>`).
    #[doc(hidden)]
    pub dom_counter: usize,
}

impl Node {
    pub fn label(&self) -> &str {
        self.descriptions.first().map_or(&self.id, String::as_str)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transition {
    /// The start node's index in [`State::nodes`].
    pub from: usize,
    /// The end node's index in [`State::nodes`].
    pub to: usize,
    pub label: String,
    /// Mermaid's item counter for the transition: its id is `edge<n>`.
    #[doc(hidden)]
    pub counter: usize,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct State {
    pub direction: Direction,
    pub nodes: Vec<Node>,
    pub transitions: Vec<Transition>,
    pub class_defs: Vec<ClassDef>,
    pub title: Option<String>,
    pub acc_title: Option<String>,
    pub acc_descr: Option<String>,
    pub hide_empty_description: bool,
    pub config: DiagramConfig,
}

impl State {
    pub fn node(&self, id: &str) -> Option<&Node> {
        self.nodes.iter().find(|node| node.id == id)
    }
}
