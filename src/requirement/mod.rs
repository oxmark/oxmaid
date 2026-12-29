//! SysML requirement diagrams.

#[cfg(all(test, feature = "mermaid12"))]
mod elk_tests;
mod ink;
mod parser;
mod render;

use crate::config::DiagramConfig;
use crate::flowchart::Direction;

pub use parser::parse;
pub use render::render;

/// A parsed requirement diagram.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Requirement {
    pub direction: Direction,
    pub requirements: Vec<RequirementNode>,
    pub elements: Vec<Element>,
    pub relationships: Vec<Relationship>,
    pub classes: Vec<StyleClass>,
    pub title: Option<String>,
    pub acc_title: Option<String>,
    pub acc_descr: Option<String>,
    pub config: DiagramConfig,
}

/// The stereotype of a requirement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequirementType {
    Requirement,
    Functional,
    Interface,
    Performance,
    Physical,
    DesignConstraint,
}

impl RequirementType {
    pub fn label(self) -> &'static str {
        match self {
            Self::Requirement => "Requirement",
            Self::Functional => "Functional Requirement",
            Self::Interface => "Interface Requirement",
            Self::Performance => "Performance Requirement",
            Self::Physical => "Physical Requirement",
            Self::DesignConstraint => "Design Constraint",
        }
    }
}

/// A requirement's risk level.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Risk {
    Low,
    Medium,
    High,
}

impl Risk {
    pub fn label(self) -> &'static str {
        match self {
            Self::Low => "Low",
            Self::Medium => "Medium",
            Self::High => "High",
        }
    }
}

/// The method used to verify a requirement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verification {
    Analysis,
    Demonstration,
    Inspection,
    Test,
}

impl Verification {
    pub fn label(self) -> &'static str {
        match self {
            Self::Analysis => "Analysis",
            Self::Demonstration => "Demonstration",
            Self::Inspection => "Inspection",
            Self::Test => "Test",
        }
    }
}

/// The quoted or unquoted fields in one requirement declaration.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct RequirementNode {
    pub name: String,
    pub kind: RequirementType,
    pub id: Option<String>,
    pub text: Option<String>,
    pub risk: Option<Risk>,
    pub verification: Option<Verification>,
    pub style: NodeStyle,
}

/// A design or implementation element.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Element {
    pub name: String,
    pub kind: Option<String>,
    pub doc_ref: Option<String>,
    pub style: NodeStyle,
}

/// CSS classes and ordered declarations assigned to a node.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct NodeStyle {
    pub classes: Vec<String>,
    pub declarations: Vec<String>,
}

impl Default for NodeStyle {
    fn default() -> Self {
        Self {
            classes: vec!["default".into()],
            declarations: Vec::new(),
        }
    }
}

/// Named declarations from a classDef statement.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct StyleClass {
    pub name: String,
    pub declarations: Vec<String>,
}

/// A SysML relationship.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Relationship {
    pub source: String,
    pub target: String,
    pub kind: RelationshipType,
}

/// The available relationship stereotypes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RelationshipType {
    Contains,
    Copies,
    Derives,
    Satisfies,
    Verifies,
    Refines,
    Traces,
}

impl RelationshipType {
    pub fn label(self) -> &'static str {
        match self {
            Self::Contains => "contains",
            Self::Copies => "copies",
            Self::Derives => "derives",
            Self::Satisfies => "satisfies",
            Self::Verifies => "verifies",
            Self::Refines => "refines",
            Self::Traces => "traces",
        }
    }
}
