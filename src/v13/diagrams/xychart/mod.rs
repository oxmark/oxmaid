//! XY charts.
//!
//! Ports `@mermaid-js/diagram-xychart`: `src/model.ts`, `src/config.ts`, `src/plugin.ts` and
//! `src/theme/*.ts` here, the lexer, parser and builder (`src/parser/*.ts`) in [`parser`], the
//! layout (`src/layout/*.ts`) in [`layout`] and its collision avoidance (`layout/clear.ts`) in
//! [`clear`], the render (`src/render/*.ts`) in [`render`].

mod ascii;
mod clear;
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

/// The XY chart theme table.
pub(crate) static THEME: &DiagramTable = &generated::XYCHART_THEME;

/// The config side of the plugin.
pub(crate) const PLUGIN: Plugin = Plugin {
    section: generated::XYCHART_SECTION,
    defaults: Some(generated::xychart_config_defaults),
    layout: generated::XYCHART_LAYOUT,
};

/// An x axis's data: categories (trimmed, duplicates kept) or a range.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum XData {
    Band(Vec<String>),
    Linear(f64, f64),
}

/// `XyChartXAxis`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct XAxis {
    pub title: String,
    pub data: XData,
    pub ast: Option<String>,
}

/// `XyChartYAxis`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct YAxis {
    pub title: String,
    pub min: f64,
    pub max: f64,
    pub ast: Option<String>,
}

/// `XyChartDatum`: a category, or a number as text, and its value.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Datum {
    pub x: String,
    pub y: Option<f64>,
}

/// `XyChartPlot`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Plot {
    pub ast: String,
    pub bar: bool,
    pub name: String,
    pub index: usize,
    pub data: Vec<Datum>,
    /// A line's point labels, when one is non-empty.
    pub point_labels: Option<Vec<String>>,
}

/// `XyChartModel`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct XyChartModel {
    /// `Some(true)` for `horizontal`, `Some(false)` for `vertical`.
    pub horizontal: Option<bool>,
    pub title: Option<String>,
    pub title_ast: Option<String>,
    pub acc_title: String,
    pub acc_descr: String,
    pub x_axis: XAxis,
    pub y_axis: YAxis,
    pub plots: Vec<Plot>,
    /// The texts written as a quoted markdown string, with their backticks.
    pub markdown_strings: Vec<String>,
}
