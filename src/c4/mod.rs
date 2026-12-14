//! Mermaid C4 context, container, component, dynamic and deployment diagrams.

use std::collections::BTreeMap;

use crate::config::DiagramConfig;

pub(crate) mod bold_metrics;
pub(crate) mod label;
mod parser;
pub(crate) mod path_bounds;
mod render;

pub use parser::parse;
pub use render::render;

/// The C4 diagram header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Context,
    Container,
    Component,
    Dynamic,
    Deployment,
}

/// The semantic kind of a diagram element.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ElementKind {
    Person,
    System,
    Container,
    Component,
}

/// The built-in shape requested by a declaration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    Person,
    Rounded,
    Database,
    Queue,
    Component,
}

/// A person, system, container or component.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Element {
    pub alias: String,
    pub label: String,
    pub kind: ElementKind,
    pub shape: Shape,
    pub external: bool,
    pub boundary: Option<String>,
    /// Optional attributes and applied element styling.
    pub attributes: BTreeMap<String, String>,
}

/// The macro that introduced a boundary or deployment node.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoundaryKind {
    Generic,
    Enterprise,
    System,
    Container,
    Deployment,
    DeploymentLeft,
    DeploymentRight,
}

impl BoundaryKind {
    pub fn is_deployment(self) -> bool {
        matches!(
            self,
            Self::Deployment | Self::DeploymentLeft | Self::DeploymentRight
        )
    }
}

/// A group drawn around its child elements or nested groups.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Boundary {
    pub alias: String,
    pub label: String,
    pub boundary: Option<String>,
    pub kind: BoundaryKind,
    /// Type, optional attributes and applied styling.
    pub attributes: BTreeMap<String, String>,
}

/// The declared relationship macro.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RelationshipKind {
    Forward,
    Both,
    Back,
    Up,
    Down,
    Left,
    Right,
}

/// A directed or bidirectional dependency.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Relationship {
    pub from: String,
    pub to: String,
    pub label: String,
    pub kind: RelationshipKind,
    /// The source index from `RelIndex`, when supplied.
    pub index: Option<String>,
    pub attributes: BTreeMap<String, String>,
}

/// C4 grid overrides from `UpdateLayoutConfig`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Layout {
    pub shapes_in_row: Option<usize>,
    pub boundaries_in_row: Option<usize>,
}

/// A parsed C4 diagram.
#[derive(Debug, Clone, PartialEq)]
pub struct C4 {
    pub kind: Kind,
    pub title: Option<String>,
    pub acc_descr: Option<String>,
    pub elements: Vec<Element>,
    pub boundaries: Vec<Boundary>,
    pub relationships: Vec<Relationship>,
    pub layout: Layout,
    pub config: DiagramConfig,
}
