//! Mermaid GitGraph diagrams (`gitGraph`).

use crate::config::DiagramConfig;

mod parser;
mod render;
mod style;

pub use parser::parse;
pub use render::render;

/// Chronological direction of the commit history.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Direction {
    #[default]
    LeftRight,
    TopBottom,
    BottomTop,
}

/// The type of a commit and its default marker.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CommitType {
    #[default]
    Normal,
    Reverse,
    Highlight,
    Merge,
    CherryPick,
}

/// A commit with its graph parents and annotations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Commit {
    pub id: String,
    pub explicit_id: bool,
    pub message: String,
    pub sequence: usize,
    pub kind: CommitType,
    pub marker_override: Option<CommitType>,
    pub tags: Vec<String>,
    pub parents: Vec<String>,
    pub branch: String,
    /// Immediate source parent selected when cherry-picking a merge.
    pub cherry_pick_parent: Option<String>,
}

/// A named branch and its final head.
#[derive(Debug, Clone, PartialEq)]
pub struct Branch {
    pub name: String,
    pub order: f64,
    pub head: Option<String>,
}

/// A parsed GitGraph history.
#[derive(Debug, Clone, PartialEq)]
pub struct GitGraph {
    pub direction: Direction,
    pub title: Option<String>,
    pub acc_title: Option<String>,
    pub acc_descr: Option<String>,
    pub branches: Vec<Branch>,
    pub commits: Vec<Commit>,
    pub current_branch: String,
    pub config: DiagramConfig,
}
