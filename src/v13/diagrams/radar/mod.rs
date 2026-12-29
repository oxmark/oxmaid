//! Radar charts.
//!
//! Ports `@mermaid-js/diagram-radar`: `src/model.ts`, `src/config.ts`, `src/plugin.ts` and
//! `src/theme/*.ts` here, the parser (`src/parser/*.ts`) in [`parser`], the layout
//! (`src/layout/*.ts`) in [`layout`], the render (`src/render/*.ts`) in [`render`].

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

/// The radar theme table.
pub(crate) static THEME: &DiagramTable = &generated::RADAR_THEME;

/// The config side of the plugin.
pub(crate) const PLUGIN: Plugin = Plugin {
    section: generated::RADAR_SECTION,
    defaults: Some(generated::radar_config_defaults),
    layout: generated::RADAR_LAYOUT,
};

/// `MAX_TICKS`.
pub(crate) const MAX_TICKS: f64 = 32.0;

/// `RadarAxis` and `RadarCurve`'s shared head.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Named {
    pub label: String,
    pub markdown: bool,
    pub ast_id: String,
}

/// `RadarCurve`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RadarCurve {
    pub head: Named,
    pub entries: Vec<f64>,
}

/// `RadarOptions`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RadarOptions {
    pub show_legend: bool,
    pub ticks: f64,
    pub max: Option<f64>,
    pub min: f64,
    pub polygon: bool,
}

/// `RadarModel`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RadarModel {
    pub axes: Vec<Named>,
    pub curves: Vec<RadarCurve>,
    pub options: RadarOptions,
    pub title: Option<String>,
    pub title_ast_id: Option<String>,
    pub acc_title: String,
    pub acc_descr: String,
}

/// `largestEntry`.
pub(crate) fn largest_entry(curves: &[RadarCurve]) -> f64 {
    let mut max = f64::NEG_INFINITY;
    for c in curves {
        for &v in &c.entries {
            if v > max {
                max = v;
            }
        }
    }
    if max == f64::NEG_INFINITY {
        0.0
    } else {
        max
    }
}
