//! Wardley maps (`wardley-beta`).

mod parser;
mod render;

use crate::config::DiagramConfig;
pub use parser::parse;
pub use render::render;

/// A positioned Wardley map.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Wardley {
    pub title: Option<String>,
    pub acc_title: Option<String>,
    pub acc_descr: Option<String>,
    pub config: DiagramConfig,
    pub size: Option<(f64, f64)>,
    pub stages: Vec<Stage>,
    pub nodes: Vec<Node>,
    pub links: Vec<Link>,
    pub trends: Vec<Trend>,
    pub pipelines: Vec<Pipeline>,
    pub notes: Vec<Note>,
    pub annotations_box: Option<Position>,
    pub annotations: Vec<Annotation>,
    pub forces: Vec<Force>,
}

/// A node position in normalized percentage units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Position {
    pub evolution: f64,
    pub visibility: f64,
}

#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Stage {
    pub name: String,
    /// The right boundary of this stage, expressed as a fraction of the plot width.
    pub boundary: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeKind {
    Anchor,
    Component,
    PipelineComponent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Strategy {
    Build,
    Buy,
    Outsource,
    Market,
}

#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Node {
    pub id: String,
    pub label: String,
    pub position: Position,
    pub kind: NodeKind,
    pub label_offset: Option<(f64, f64)>,
    pub strategy: Option<Strategy>,
    pub inertia: bool,
    pub pipeline_parent: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flow {
    Forward,
    Backward,
    Bidirectional,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Link {
    pub source: String,
    pub target: String,
    pub dashed: bool,
    pub flow: Option<Flow>,
    pub label: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Trend {
    pub node: String,
    pub target: Position,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Pipeline {
    pub parent: String,
    pub components: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Note {
    pub text: String,
    pub position: Position,
}

#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Annotation {
    pub number: f64,
    pub text: String,
    pub position: Position,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ForceKind {
    Accelerator,
    Deaccelerator,
}

#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Force {
    pub name: String,
    pub position: Position,
    pub kind: ForceKind,
}
