//! Architecture diagrams (`architecture-beta`).

mod cyto;
mod fcose;
pub(crate) mod icons;
mod inter;
mod layout;
mod parser;
mod render;

pub use parser::parse;
pub use render::render;

use crate::config::DiagramConfig;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    pub id: String,
    pub icon: Option<String>,
    pub title: Option<String>,
    pub parent: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Icon {
    Named(String),
    Text(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Service {
    pub id: String,
    pub icon: Option<Icon>,
    pub title: Option<String>,
    pub parent: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Junction {
    pub id: String,
    pub parent: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Direction {
    Left,
    Right,
    Top,
    Bottom,
}

impl Direction {
    pub(crate) fn horizontal(self) -> bool {
        matches!(self, Self::Left | Self::Right)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Port {
    pub node: String,
    pub direction: Direction,
    /// Attach the edge to the boundary of the node's group.
    pub group: bool,
    /// Shows an arrowhead pointing into this port.
    pub arrow: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edge {
    pub from: Port,
    pub to: Port,
    pub title: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlignmentDirection {
    Row,
    Column,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alignment {
    pub direction: AlignmentDirection,
    pub members: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Architecture {
    pub groups: Vec<Group>,
    pub services: Vec<Service>,
    pub junctions: Vec<Junction>,
    pub edges: Vec<Edge>,
    pub alignments: Vec<Alignment>,
    /// Ids of the services and junctions in declaration order.
    pub node_order: Vec<String>,
    pub title: Option<String>,
    pub acc_title: Option<String>,
    pub acc_descr: Option<String>,
    pub config: DiagramConfig,
}
