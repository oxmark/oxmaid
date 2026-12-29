//! Pie and donut charts.
//!
//! Ports `@mermaid-js/diagram-pie`: `src/model.ts`, `src/plugin.ts` and `src/theme/table.ts`
//! here, the parser (`src/parser/*.ts`) in [`parser`], the layout (`src/layout/*.ts`,
//! `src/shares.ts`) in [`layout`], the render (`src/render/*.ts`) in [`render`].

mod ascii;
#[rustfmt::skip]
#[allow(clippy::all)]
mod generated;
mod layout;
mod parser;
mod render;

use crate::v13::core::config::Plugin;
use crate::v13::core::theme::DiagramTable;

pub(crate) use ascii::ascii;
pub(crate) use parser::parse;
pub(crate) use render::render;

/// The pie theme table (`theme/table.ts`).
pub(crate) static THEME: &DiagramTable = &generated::PIE_THEME;

/// The config side of the plugin.
pub(crate) const PLUGIN: Plugin = Plugin {
    section: generated::PIE_SECTION,
    defaults: Some(generated::pie_config_defaults),
    layout: generated::PIE_LAYOUT,
};

/// `PieSection`: one section the chart draws (negative, too large and repeated ones are
/// left out).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PieSection {
    pub label: String,
    /// The label is a markdown string (`"`…`"`).
    pub markdown: bool,
    pub value: f64,
    pub ast_id: String,
}

/// `PieModel`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PieModel {
    pub show_data: bool,
    pub sections: Vec<PieSection>,
    pub title: Option<String>,
    pub acc_title: String,
    pub acc_descr: String,
}
