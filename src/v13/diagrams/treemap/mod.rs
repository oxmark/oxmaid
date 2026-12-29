//! Treemaps.
//!
//! Ports `@mermaid-js/diagram-treemap`: `src/model.ts`, `src/options.ts`, `src/config.ts`,
//! `src/sum.ts`, `src/plugin.ts` and `src/theme/*.ts` here, the lexer and parser
//! (`src/parser/*.ts`) in [`parser`], d3's squarified tiling (`src/layout/tiles.ts`) in
//! [`tiles`], the layout (`src/layout/{layout,text,metrics}.ts`) in [`layout`], the value
//! format (`src/format/*.ts`) in [`format`], the render (`src/render/*.ts`) in [`render`].

mod ascii;
mod format;
#[rustfmt::skip]
#[allow(clippy::all)]
mod generated;
mod layout;
mod parser;
mod render;
mod tiles;

use crate::v13::core::config::Plugin;
use crate::v13::core::theme::DiagramTable;

pub(crate) use ascii::ascii;
pub(crate) use parser::parse;
pub(crate) use render::render;

/// The treemap theme table.
pub(crate) static THEME: &DiagramTable = &generated::TREEMAP_THEME;

/// The config side of the plugin.
pub(crate) const PLUGIN: Plugin = Plugin {
    section: generated::TREEMAP_SECTION,
    defaults: Some(generated::treemap_config_defaults),
    layout: generated::TREEMAP_LAYOUT,
};

/// `TreemapNode`: one row of the tree, in an arena.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TreemapNode {
    pub section: bool,
    /// The name between the quotes (a markdown name keeps its backticks).
    pub name: String,
    pub markdown: bool,
    /// A leaf's value (`parseFloat`, so maybe NaN).
    pub value: Option<f64>,
    pub class_selector: Option<String>,
    /// Indices of the rows under a section.
    pub children: Vec<usize>,
    pub ast_id: String,
}

/// `TreemapClass`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TreemapClass {
    pub name: String,
    pub styles: Vec<String>,
}

/// `TreemapModel`.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct TreemapModel {
    pub nodes: Vec<TreemapNode>,
    /// The rows at the top, in source order.
    pub roots: Vec<usize>,
    pub classes: Vec<TreemapClass>,
    pub title: Option<String>,
    pub title_ast_id: Option<String>,
    pub acc_title: String,
    pub acc_descr: String,
}
