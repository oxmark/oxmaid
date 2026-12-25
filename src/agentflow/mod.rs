//! Agentflow diagrams (`agentflow`, or its alias `agentflow-beta`).

use std::collections::BTreeMap;

use crate::config::Value;
use crate::flowchart::{Flowchart, NodeShape};

mod parser;
mod render;

pub use parser::parse;
pub(crate) use parser::parse_limited;
pub(crate) use render::render;

/// Agentflow uses a flowchart graph with domain-specific kinds and metadata.
#[derive(Debug, Clone, PartialEq)]
pub struct Agentflow {
    pub graph: Flowchart,
    /// Agentflow node kinds keyed by source ID.
    pub kinds: BTreeMap<String, NodeKind>,
    /// Metadata for nodes, flows and explicitly named edges, keyed by source ID.
    pub metadata: BTreeMap<String, Value>,
    /// Nodes and flows declared inside a global block.
    pub global: Vec<String>,
    /// Agentflow's semantic edge classification, in graph edge order.
    pub edge_kinds: Vec<EdgeKind>,
    /// Affected node shapes are rendered as tasks.
    pub shape_diagnostics: Vec<ShapeDiagnostic>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeKind {
    Task,
    Tool,
    Input,
    Decision,
    Refdoc,
    Action,
    Connector,
}

impl NodeKind {
    fn name(self) -> &'static str {
        match self {
            Self::Task => "task",
            Self::Tool => "tool",
            Self::Input => "input",
            Self::Decision => "decision",
            Self::Refdoc => "refdoc",
            Self::Action => "action",
            Self::Connector => "connector",
        }
    }

    fn shape(self) -> NodeShape {
        match self {
            Self::Task | Self::Connector => NodeShape::Rounded,
            Self::Tool => NodeShape::Subroutine,
            Self::Input => NodeShape::LeanRight,
            Self::Decision => NodeShape::Diamond,
            Self::Refdoc => NodeShape::LinedDocument,
            Self::Action => NodeShape::Hexagon,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgeKind {
    Sequence,
    Reference,
    Failure,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShapeDiagnostic {
    pub node: String,
    pub shape: String,
    pub removed: bool,
}
