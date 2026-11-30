//! Mermaid quadrant charts.

mod parser;
mod render;

pub use parser::parse;
pub use render::render;

use crate::config::DiagramConfig;
use std::collections::BTreeMap;

/// A quadrant chart with labels and points in the unit square.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Quadrant {
    pub title: String,
    pub acc_title: String,
    pub acc_description: String,
    /// The negative endpoint is first, the positive endpoint second.
    pub x_axis: [String; 2],
    /// The negative endpoint is first, the positive endpoint second.
    pub y_axis: [String; 2],
    /// Quadrants, starting at the top right and going counterclockwise.
    pub quadrants: [String; 4],
    pub points: Vec<Point>,
    pub classes: BTreeMap<String, PointStyle>,
    pub config: DiagramConfig,
}

/// One labeled point in the chart.
#[derive(Debug, Clone, PartialEq)]
pub struct Point {
    pub label: String,
    pub x: f64,
    pub y: f64,
    pub class: Option<String>,
    pub style: PointStyle,
}

/// Optional overrides for the appearance of a point.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PointStyle {
    pub radius: Option<u32>,
    pub color: Option<String>,
    pub stroke_color: Option<String>,
    pub stroke_width: Option<u32>,
}
