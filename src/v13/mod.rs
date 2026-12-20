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
use self::diagrams::{gitgraph, info, ishikawa, pie, railroad, treeview};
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
    GitGraph(gitgraph::GitModel),
    Railroad(railroad::RailroadModel),
    Ishikawa(ishikawa::IshikawaModel),
    TreeView(treeview::TreeViewModel),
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
            Model::GitGraph(_) => Some(gitgraph::THEME),
            Model::Railroad(_) => Some(railroad::THEME),
            Model::Ishikawa(_) => None,
            Model::TreeView(_) => Some(treeview::THEME),
        };
        let ctx = RenderContext::new(&self.config, table, options);
        match &self.model {
            Model::Info(m) => info::render(m, &ctx, &self.config),
            Model::Pie(m) => pie::render(m, &ctx),
            Model::GitGraph(m) => gitgraph::render(m, &ctx),
            Model::Railroad(m) => railroad::render(m, &ctx),
            Model::Ishikawa(m) => ishikawa::render(m, &ctx),
            Model::TreeView(m) => treeview::render(m, &ctx),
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
        DiagramKind::GitGraph => gitgraph::PLUGIN,
        DiagramKind::Railroad => railroad::PLUGIN,
        DiagramKind::Ishikawa => ishikawa::PLUGIN,
        DiagramKind::TreeView => treeview::PLUGIN,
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
        DiagramKind::GitGraph => Model::GitGraph(gitgraph::parse(src, &pre, &config, &limits)?),
        DiagramKind::Railroad => Model::Railroad(railroad::parse(src, &pre, &limits)?),
        DiagramKind::Ishikawa => Model::Ishikawa(ishikawa::parse(src, &pre, &limits)?),
        DiagramKind::TreeView => Model::TreeView(treeview::parse(src, &pre, &limits)?),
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
                // Mermaid 13 also detects the bare railroad headers, in any case.
                _ if preprocess(src).is_ok_and(|pre| railroad::is_railroad_header(src, &pre)) => {
                    Ok(DiagramKind::Railroad)
                }
                // Mermaid 13 detects `ishikawa` and `ishikawa-beta` before any word boundary.
                _ if preprocess(src).is_ok_and(|pre| ishikawa::is_ishikawa_header(src, &pre)) => {
                    Ok(DiagramKind::Ishikawa)
                }
                // Mermaid 13 also detects the bare `treeView` header.
                _ if preprocess(src).is_ok_and(|pre| treeview::is_treeview_header(src, &pre)) => {
                    Ok(DiagramKind::TreeView)
                }
                _ => Err(e),
            }
        }
        other => other,
    }
}

#[cfg(test)]
mod robustness {
    use crate::RenderOptions;

    /// Hostile sources neither panic nor hang: each renders or is rejected.
    #[test]
    fn hostile_sources_never_panic() {
        let options = RenderOptions::mermaid13();
        let bodies = [
            "pie",
            "pie showData",
            "pie\n\"a\": 1\n\"a\": 2",
            "pie\n\"é\\\": 1",
            "pie\n\"a\" : -1",
            "pie\n\"a\" : 1e400",
            "pie\n\"a\" : 99999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999",
            "pie\n\"a\" : 00",
            "pie\n\"a\" : 1.2.3",
            "pie\n\"`**a**`\" : 1\n\"``\":2",
            "pie title\n\"a\":0",
            "pie\naccDescr {\nunclosed",
            "pie\naccDescr {\n  a\n\n  b\n}\n\"x\":1",
            "pie\n\"😀👍🏽\u{200d}\" : 1",
            "pie\n%%{init: {\"pie\": {\"textPosition\": \"x\", \"donutHole\": 0.5}}}%%\n\"a\":1",
            "info showInfo\ntitle  t\naccTitle: x",
            "info\n---\n",
            "info\n%%{",
            "info é",
        ];
        for body in bodies {
            for src in [
                body.to_string(),
                format!("---\ntitle: T\nconfig:\n  theme: dark\n  themeVariables:\n    pie1: \"#f00\"\n---\n{body}"),
                format!("%%{{init: {{\"theme\": \"forest\", \"pie\": {{\"legendPosition\": \"top\"}}}}}}%%\n{body}"),
            ] {
                let _ = crate::render_with(&src, &options);
            }
        }
    }

    /// A source at the size limit renders in linear time.
    #[test]
    fn large_pie_renders() {
        let mut src = String::from("pie\n");
        let mut i = 0;
        while src.len() < 49_000 {
            src.push_str(&format!("\"slice {i}\" : {}\n", i % 7 + 1));
            i += 1;
        }
        let svg = crate::render_with(&src, &RenderOptions::mermaid13()).unwrap();
        assert!(svg.contains("slice 1"));
    }
}
