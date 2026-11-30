//! Mermaid Cynefin framework diagrams.

mod parser;
mod render;

pub use parser::parse;
pub use render::render;

use crate::config::DiagramConfig;
use std::collections::BTreeMap;

/// Cynefin domains, sample items, and directed transitions.
#[derive(Debug, Clone, PartialEq)]
pub struct Cynefin {
    pub domains: BTreeMap<Domain, Vec<String>>,
    pub transitions: Vec<Transition>,
    pub title: Option<String>,
    pub acc_title: Option<String>,
    pub acc_description: Option<String>,
    pub config: DiagramConfig,
}

/// The five domains of the Cynefin framework.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Domain {
    Complex,
    Complicated,
    Chaotic,
    Clear,
    Confusion,
}

/// A transition between two domains, optionally labeled.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transition {
    pub from: Domain,
    pub to: Domain,
    pub label: Option<String>,
}
