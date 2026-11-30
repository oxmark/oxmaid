//! Pie and donut charts (`pie`).

mod parser;
mod render;
mod theme;

pub use parser::parse;
pub use render::render;

use crate::config::DiagramConfig;

/// A labeled value in a pie chart.
#[derive(Debug, Clone, PartialEq)]
pub struct Section {
    pub label: String,
    pub value: f64,
}

/// A pie chart with its sections in declaration order.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Pie {
    pub sections: Vec<Section>,
    pub show_data: bool,
    pub title: Option<String>,
    pub acc_title: Option<String>,
    pub acc_descr: Option<String>,
    pub config: DiagramConfig,
}
