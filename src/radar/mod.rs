//! Radar charts (`radar-beta`).

use crate::config::DiagramConfig;

mod parser;
mod render;

pub use parser::parse;
pub use render::render;

/// An axis in declaration order.
#[derive(Debug, Clone, PartialEq)]
pub struct Axis {
    pub name: String,
    pub label: String,
}

/// A plotted series. Named entries are stored in axis declaration order.
#[derive(Debug, Clone, PartialEq)]
pub struct Curve {
    pub name: String,
    pub label: String,
    pub entries: Vec<f64>,
}

/// Shape of the grid and its plotted series.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Graticule {
    Circle,
    Polygon,
}

/// Controls specified in the Radar source.
#[derive(Debug, Clone, PartialEq)]
pub struct Options {
    pub show_legend: bool,
    pub ticks: f64,
    pub max: Option<f64>,
    pub min: f64,
    pub graticule: Graticule,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            show_legend: true,
            ticks: 5.0,
            max: None,
            min: 0.0,
            graticule: Graticule::Circle,
        }
    }
}

/// A parsed Radar chart.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Radar {
    pub title: Option<String>,
    pub acc_title: Option<String>,
    pub acc_descr: Option<String>,
    pub axes: Vec<Axis>,
    pub curves: Vec<Curve>,
    pub options: Options,
    pub config: DiagramConfig,
}
