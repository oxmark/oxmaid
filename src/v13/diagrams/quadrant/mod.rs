//! Quadrant charts.
//!
//! Ports `@mermaid-js/diagram-quadrant`: `src/model.ts`, `src/config.ts`, `src/plugin.ts` and
//! `src/theme/*.ts` here, the lexer and parser (`src/parser/*.ts`) in [`parser`], the layout
//! (`src/layout/*.ts`) in [`layout`], the render (`src/render/*.ts`) in [`render`].

mod ascii;
#[rustfmt::skip]
#[allow(clippy::all)]
mod generated;
mod layout;
mod parser;
mod render;

use std::collections::HashMap;

use crate::v13::core::config::Plugin;
use crate::v13::core::theme::DiagramTable;

pub(crate) use ascii::ascii;
pub(crate) use parser::parse;
pub(crate) use render::render;

/// The quadrant theme table.
pub(crate) static THEME: &DiagramTable = &generated::QUADRANTCHART_THEME;

/// The config side of the plugin.
pub(crate) const PLUGIN: Plugin = Plugin {
    section: generated::QUADRANTCHART_SECTION,
    defaults: Some(generated::quadrantchart_config_defaults),
    layout: generated::QUADRANTCHART_LAYOUT,
};

/// `QuadrantText`: a label as written.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct QuadrantText {
    pub text: String,
    pub markdown: bool,
    /// The text ends with the arrow of an axis's trailing `-->`.
    pub trailing_arrow: bool,
}

/// `QuadrantStyles`, validated.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Styles {
    pub radius: Option<f64>,
    pub color: Option<String>,
    pub stroke_color: Option<String>,
    pub stroke_width: Option<f64>,
}

/// `QuadrantPoint`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct QuadrantPoint {
    pub ast: String,
    pub label: QuadrantText,
    pub class_name: Option<String>,
    /// The coordinates as lexed.
    pub x: String,
    pub y: String,
    pub styles: Styles,
}

/// `QuadrantAxis`.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct QuadrantAxis {
    pub ast: String,
    pub start: Option<QuadrantText>,
    pub end: Option<QuadrantText>,
}

/// `QuadrantModel`.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct QuadrantModel {
    pub title: Option<String>,
    pub title_ast: Option<String>,
    pub acc_title: String,
    pub acc_descr: String,
    /// `quadrant-1` first: the label and its AST id.
    pub quadrants: [Option<(String, QuadrantText)>; 4],
    pub x_axis: Option<QuadrantAxis>,
    pub y_axis: Option<QuadrantAxis>,
    pub points: Vec<QuadrantPoint>,
    /// The last `classDef` of each name wins.
    pub classes: HashMap<String, Styles>,
}
