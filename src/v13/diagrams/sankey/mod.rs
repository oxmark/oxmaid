//! Sankey diagrams: flows between nodes, from CSV rows.
//!
//! Ports `@mermaid-js/diagram-sankey`: `src/model.ts`, `src/config.ts` and `src/plugin.ts`
//! here, the parser (`src/parser/*.ts`) in [`parser`], d3-sankey (`src/layout/d3-sankey.ts`) in
//! [`d3`], the layout (`src/layout/{layout,metrics,types}.ts`) in [`layout`], the render
//! (`src/render/*.ts`) in [`render`]. Sankey has no theme table of its own.

mod ascii;
mod d3;
#[rustfmt::skip]
#[allow(clippy::all)]
mod generated;
mod layout;
mod parser;
mod render;

use crate::v13::core::config::Plugin;

pub(crate) use ascii::ascii;
pub(crate) use parser::parse;
pub(crate) use render::render;

/// The config side of the plugin.
pub(crate) const PLUGIN: Plugin = Plugin {
    section: generated::SANKEY_SECTION,
    defaults: Some(generated::sankey_config_defaults),
    layout: generated::SANKEY_LAYOUT,
};

/// `SankeyNode`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SankeyNode {
    /// The name.
    pub id: String,
    /// `node:<name>`.
    pub ast: String,
    /// A quoted markdown string (`"`…`"`).
    pub markdown: bool,
}

/// `SankeyLink`, its ends as node indices.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SankeyLink {
    pub source: usize,
    pub target: usize,
    /// The value drawn: v12's `parseFloat`, or 0 when not finite and non-negative.
    pub flow: f64,
    pub ast: String,
}

/// `SankeyModel`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SankeyModel {
    pub nodes: Vec<SankeyNode>,
    pub links: Vec<SankeyLink>,
    /// The front-matter title (the accessible name).
    pub title: Option<String>,
}
