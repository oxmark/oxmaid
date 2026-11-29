//! XY charts with bar and line plots (`xychart` and `xychart-beta`).

mod parser;
mod render;

pub use parser::parse;
pub use render::render;

use crate::config::DiagramConfig;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Orientation {
    #[default]
    Vertical,
    Horizontal,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Domain {
    Categories(Vec<String>),
    Range { min: f64, max: f64 },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Axis {
    pub title: String,
    pub domain: Domain,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlotKind {
    Line,
    Bar,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Position {
    Category(String),
    Number(f64),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Point {
    pub x: Position,
    pub y: f64,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Plot {
    pub kind: PlotKind,
    pub title: String,
    pub points: Vec<Point>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct XYChart {
    pub orientation: Orientation,
    pub x_axis: Axis,
    pub y_axis: Axis,
    pub title: String,
    pub acc_title: String,
    pub acc_descr: String,
    pub plots: Vec<Plot>,
    pub config: DiagramConfig,
}
