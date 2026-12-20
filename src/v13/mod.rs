//! The Mermaid 13 renderer ([`MermaidVersion::V13`](crate::MermaidVersion::V13)).
//!
//! Mermaid 13.0.0 is a rewrite of Mermaid: a DOM-free core
//! (`@mermaid-js/core`, `@mermaid-js/shared`) and one package per diagram
//! type (`@mermaid-js/diagram-*`). This module ports it with the same split,
//! so that each Rust file maps to the TypeScript it reproduces:
//!
//! - `core/` and `shared/` hold the ports of those two packages (preprocessing,
//!   configuration, themes, text measurement, SVG writing, layouts);
//! - `diagrams/<type>/` holds the port of `@mermaid-js/diagram-<type>`.
//!
//! The reference output is Mermaid 13.0.0 rendered in Node through
//! `@mermaid-js/mermaid-max` with `deterministic: true`
//! (`tools/conformance/v13`), checked byte for byte by
//! `tests/svg13_conformance.rs`.
//!
//! A diagram type that is not ported yet is rejected with
//! [`ErrorKind::UnsupportedDiagram`].

// The core and shared toolkits are ported whole: parts no ported diagram uses yet wait for
// the diagram ports that need them.
#[allow(dead_code, unused_imports)]
pub(crate) mod core;
pub(crate) mod diagrams;
#[allow(dead_code, unused_imports)]
pub(crate) mod shared;

use self::core::config::{Map, Plugin, Site};
use self::core::pipeline::{check_source, syntax_error, Limits, RenderContext};
use self::core::preprocess::preprocess;
use self::diagrams::{info, pie};
use crate::{DiagramKind, Error, ErrorKind, RenderOptions, Result};

/// A diagram parsed as Mermaid 13 parses it, ready to render.
///
/// Every check that can fail runs in [`crate::parse_with`], as rendering
/// cannot report an error: a source Mermaid 13 rejects at render time (for
/// example a Gantt chart whose dates cannot be scheduled) is rejected there.
#[derive(Debug, Clone, PartialEq)]
pub struct Diagram {
    kind: DiagramKind,
    config: Map,
    model: Model,
}

/// The parsed model of each ported diagram type.
#[derive(Debug, Clone, PartialEq)]
enum Model {
    Info(info::InfoModel),
    Pie(pie::PieModel),
}

impl Diagram {
    /// The diagram type.
    pub fn kind(&self) -> DiagramKind {
        self.kind
    }

    pub(crate) fn to_svg(&self, options: &RenderOptions) -> String {
        let table = match &self.model {
            Model::Info(_) => None,
            Model::Pie(_) => Some(pie::THEME),
        };
        let ctx = RenderContext::new(&self.config, table, options);
        match &self.model {
            Model::Info(m) => info::render(m, &ctx, &self.config),
            Model::Pie(m) => pie::render(m, &ctx),
        }
    }
}

/// Parses `src` as Mermaid 13 does.
pub(crate) fn parse(src: &str, options: &RenderOptions) -> Result<Diagram> {
    let limits = Limits::of(options);
    check_source(src, &limits)?;
    let pre = preprocess(src).map_err(|e| syntax_error(src, e.at, e.message))?;
    let kind = detect(src)?;
    let plugin: Plugin = match kind {
        DiagramKind::Info => info::PLUGIN,
        DiagramKind::Pie => pie::PLUGIN,
        _ => {
            return Err(Error::new(
                ErrorKind::UnsupportedDiagram,
                0,
                0,
                format!("{kind:?} diagrams are not ported to Mermaid 13 yet"),
            ))
        }
    };
    let config = Site::new(&plugin).resolve(&pre);
    let model = match kind {
        DiagramKind::Info => Model::Info(info::parse(src, &pre)?),
        _ => Model::Pie(pie::parse(src, &pre, &limits)?),
    };
    Ok(Diagram {
        kind,
        config,
        model,
    })
}

/// Mermaid 13's diagram detection: Mermaid 12's, plus the JSON diagram.
fn detect(src: &str) -> Result<DiagramKind> {
    match crate::detect(src) {
        Err(e) if e.kind() == ErrorKind::UnknownDiagram => {
            let first = crate::source::first_line(src).map(|l| l.text.trim());
            match first {
                Some("json" | "json-beta") => Ok(DiagramKind::Json),
                _ => Err(e),
            }
        }
        other => other,
    }
}
