//! User Journey charts (`journey`).

use crate::config::DiagramConfig;

mod metrics;
mod parser;
mod render;

pub use parser::parse;
pub use render::render;

/// A task in a user journey.
#[derive(Debug, Clone, PartialEq)]
pub struct Task {
    pub label: String,
    /// Index into the journey's section declarations, if the task has one.
    pub section: Option<usize>,
    /// The declared score, if it can be represented as a finite number.
    pub score: Option<f64>,
    pub actors: Vec<String>,
}

/// A parsed user journey.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Journey {
    pub title: Option<String>,
    pub acc_title: Option<String>,
    pub acc_descr: Option<String>,
    pub sections: Vec<String>,
    pub tasks: Vec<Task>,
    pub config: DiagramConfig,
}
