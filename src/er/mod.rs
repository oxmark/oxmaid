//! Entity Relationship diagrams (`erDiagram`).

use crate::config::DiagramConfig;
pub use crate::flowchart::Direction;
use std::collections::BTreeMap;

mod geometry;
mod parser;
mod render;
mod style;

pub use parser::parse;
pub use render::render;

/// A column within an entity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attribute {
    pub data_type: String,
    pub name: String,
    pub keys: Vec<String>,
    pub comment: Option<String>,
}

/// An entity with its displayed alias, attributes and style assignments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entity {
    pub name: String,
    pub alias: Option<String>,
    pub attributes: Vec<Attribute>,
    pub classes: Vec<String>,
    pub styles: Vec<String>,
}

/// Cardinality at one end of a relationship.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cardinality {
    ExactlyOne,
    ZeroOrOne,
    OneOrMore,
    ZeroOrMore,
    Parent,
}

/// A relationship with endpoint cardinalities in source order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Relationship {
    pub from: String,
    pub to: String,
    pub from_cardinality: Cardinality,
    pub to_cardinality: Cardinality,
    pub identifying: bool,
    pub label: String,
}

/// A named grouping of entities and nested subgraphs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Subgraph {
    pub id: String,
    pub title: String,
    pub direction: Option<Direction>,
    pub members: Vec<String>,
    pub classes: Vec<String>,
    pub styles: Vec<String>,
}

/// A parsed Entity Relationship diagram.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Er {
    pub entities: Vec<Entity>,
    pub relationships: Vec<Relationship>,
    pub subgraphs: Vec<Subgraph>,
    pub class_defs: BTreeMap<String, Vec<String>>,
    pub direction: Direction,
    pub title: Option<String>,
    pub acc_title: Option<String>,
    pub acc_descr: Option<String>,
    pub config: DiagramConfig,
}
