//! UML use case diagrams.

mod json;
mod parser;
mod render;
mod style;

use std::collections::BTreeMap;

use crate::config::DiagramConfig;
use crate::flowchart::Direction;

pub use parser::parse;
pub use render::render;

/// A parsed use case diagram.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct UseCase {
    pub direction: Direction,
    pub nodes: Vec<Node>,
    pub boundaries: Vec<Boundary>,
    pub relationships: Vec<Relationship>,
    pub class_defs: BTreeMap<String, Vec<String>>,
    pub title: Option<String>,
    pub acc_title: Option<String>,
    pub acc_descr: Option<String>,
    pub config: DiagramConfig,
}

/// Text with its source label syntax.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Label {
    pub text: String,
    pub markdown: bool,
}

/// An actor, use case, note, or JSON table.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Node {
    pub id: String,
    pub label: Label,
    pub kind: NodeKind,
    pub business: bool,
    pub stereotype: Option<String>,
    pub boundary: Option<String>,
    pub style: ElementStyle,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NodeKind {
    Actor(ActorKind),
    Ellipse,
    Rectangle,
    Note { target: String },
    Json { rows: Vec<JsonRow> },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActorKind {
    Normal,
    Hollow,
    Awesome,
    Icon(String),
}

/// A system boundary and its direct members.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Boundary {
    pub id: String,
    pub label: Label,
    pub package: bool,
    pub members: Vec<String>,
    pub style: ElementStyle,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsonRow {
    pub key: String,
    pub accessible_key: String,
    pub value: String,
}

/// Class assignments and explicit style declarations.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ElementStyle {
    pub classes: Vec<String>,
    pub declarations: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RelationshipKind {
    Association,
    Include,
    Extend,
    Generalization,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Marker {
    Point,
    Circle,
    Cross,
    Extension,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Animation {
    Fast,
    Slow,
}

/// One connection, with marker positions relative to its written endpoints.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Relationship {
    pub id: String,
    pub explicit_id: bool,
    pub source: String,
    pub target: String,
    pub kind: RelationshipKind,
    pub start_marker: Option<Marker>,
    pub end_marker: Option<Marker>,
    pub label: Option<Label>,
    pub min_len: usize,
    pub animation: Option<Animation>,
    pub style: ElementStyle,
}
