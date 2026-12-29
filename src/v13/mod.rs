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
//! ZenUML is not ported yet: [`crate::parse_with`] draws it with the Mermaid 12
//! renderer.

pub(crate) mod core;
pub(crate) mod diagrams;
#[cfg(test)]
pub(crate) mod kit_replay;
pub(crate) mod layout;
pub(crate) mod plugins;
pub(crate) mod shared;

use self::core::config::{Map, Plugin, Site};
use self::core::pipeline::{check_output, check_source, syntax_error, Limits, RenderContext};
use self::core::preprocess::preprocess;
use self::core::theme::DiagramTable;
use self::diagrams::{
    agentflow, architecture, block, c4, class, cynefin, er, eventmodeling, flowchart, gantt,
    gitgraph, info, ishikawa, journey, json, kanban, mindmap, packet, pie, quadrant, radar,
    railroad, requirement, sankey, sequence, state, timeline, treemap, treeview, usecase, venn,
    wardley, xychart,
};
use crate::{DiagramKind, Error, ErrorKind, RenderOptions, Result, TextOptions};

/// A diagram parsed as Mermaid 13 parses it, ready to render.
///
/// Every check that can fail runs in [`crate::parse_with`], as rendering
/// cannot report an error: a source Mermaid 13 rejects at render time (for
/// example a Gantt chart whose dates cannot be scheduled) is rejected there.
#[derive(Debug, Clone, PartialEq)]
pub struct Diagram {
    kind: DiagramKind,
    config: std::sync::Arc<Map>,
    /// The front matter's title, which text output prints over the drawing.
    title: Option<String>,
    model: Model,
}

/// The parsed model of each ported diagram type.
#[derive(Debug, Clone, PartialEq)]
enum Model {
    Info(info::InfoModel),
    Pie(pie::PieModel),
    Sequence(sequence::SequenceModel),
    Packet(packet::PacketModel),
    Radar(radar::RadarModel),
    Sankey(sankey::SankeyModel),
    Quadrant(Box<quadrant::QuadrantModel>),
    Treemap(treemap::TreemapModel),
    XyChart(Box<xychart::XyChartModel>),
    Cynefin(cynefin::CynefinModel),
    Wardley(Box<wardley::WardleyModel>),
    Journey(journey::JourneyModel),
    Timeline(timeline::TimelineModel),
    Venn(venn::VennModel),
    Gantt(Box<gantt::GanttModel>),
    GitGraph(gitgraph::GitModel),
    Railroad(railroad::RailroadModel),
    Ishikawa(ishikawa::IshikawaModel),
    TreeView(treeview::TreeViewModel),
    Flowchart(Box<flowchart::FlowModel>),
    Agentflow(Box<agentflow::AgentflowModel>),
    Json(Box<json::JsonModel>),
    Class(Box<class::ClassModel>),
    State(Box<state::StateModel>),
    Er(er::ErModel),
    Requirement(requirement::RequirementModel),
    Kanban(kanban::KanbanModel),
    UseCase(Box<usecase::UsecaseModel>),
    Block(Box<block::BlockModel>),
    C4(Box<c4::C4Model>),
    C4Beta(Box<c4::beta::Model>),
    Mindmap(mindmap::MindmapModel),
    Architecture(architecture::ArchitectureModel),
    EventModeling(eventmodeling::EventModel),
}

impl Diagram {
    /// The diagram type.
    pub fn kind(&self) -> DiagramKind {
        self.kind
    }

    /// The diagram type's theme table.
    fn theme_table(&self) -> Option<&'static DiagramTable> {
        match &self.model {
            Model::Info(_) => None,
            Model::Pie(_) => Some(pie::THEME),
            Model::Sequence(_) => Some(sequence::THEME),
            Model::Packet(_) => Some(packet::THEME),
            Model::Radar(_) => Some(radar::THEME),
            Model::Sankey(_) => None,
            Model::Quadrant(_) => Some(quadrant::THEME),
            Model::Treemap(_) => Some(treemap::THEME),
            Model::XyChart(_) => Some(xychart::THEME),
            Model::Cynefin(_) => Some(cynefin::THEME),
            Model::Wardley(_) => Some(wardley::THEME),
            Model::Journey(_) => Some(journey::THEME),
            Model::Timeline(_) => Some(timeline::THEME),
            Model::Venn(_) => Some(venn::THEME),
            Model::Gantt(_) => Some(gantt::THEME),
            Model::GitGraph(_) => Some(gitgraph::THEME),
            Model::Railroad(_) => Some(railroad::THEME),
            Model::Ishikawa(_) => None,
            Model::TreeView(_) => Some(treeview::THEME),
            Model::Flowchart(_) => Some(flowchart::THEME),
            Model::Agentflow(_) => Some(agentflow::THEME),
            Model::Json(_) => Some(json::THEME),
            Model::Class(_) => Some(class::THEME),
            Model::State(_) => Some(state::THEME),
            Model::Er(_) => Some(er::THEME),
            Model::Requirement(_) => Some(requirement::THEME),
            Model::Kanban(_) => Some(kanban::THEME),
            Model::UseCase(_) => Some(usecase::THEME),
            Model::Block(_) => Some(block::THEME),
            Model::C4(_) | Model::C4Beta(_) => Some(c4::THEME),
            Model::Mindmap(_) => Some(mindmap::THEME),
            Model::Architecture(_) => Some(architecture::THEME),
            Model::EventModeling(_) => Some(eventmodeling::THEME),
        }
    }

    /// The text output (`drawAscii`): the diagram laid out in character cells, drawn by its
    /// type's `ascii` hook, then `checkOutput`.
    pub(crate) fn render_text(
        &self,
        text: &TextOptions,
        options: &RenderOptions,
    ) -> Result<String> {
        let title = self.title.as_deref();
        let ctx = RenderContext::for_text(&self.config, self.theme_table(), options, text, title);
        let out = match &self.model {
            Model::Info(m) => info::ascii(m, &ctx)?,
            Model::Pie(m) => pie::ascii(m, &ctx)?,
            Model::Packet(m) => packet::ascii(m, &ctx)?,
            Model::Radar(m) => radar::ascii(m, &ctx)?,
            Model::Flowchart(m) => flowchart::ascii(m, &ctx)?,
            Model::Agentflow(m) => agentflow::ascii(m, &ctx)?,
            Model::State(m) => state::ascii(m, &ctx)?,
            Model::Class(m) => class::ascii(m, &ctx)?,
            Model::Er(m) => er::ascii(m, &ctx)?,
            Model::Requirement(m) => requirement::ascii(m, &ctx)?,
            Model::UseCase(m) => usecase::ascii(m, &ctx)?,
            Model::Mindmap(m) => mindmap::ascii(m, &ctx)?,
            Model::Ishikawa(m) => ishikawa::ascii(m, &ctx)?,
            Model::TreeView(m) => treeview::ascii(m, &ctx)?,
            Model::Journey(m) => journey::ascii(m, &ctx)?,
            Model::Timeline(m) => timeline::ascii(m, &ctx)?,
            Model::Cynefin(m) => cynefin::ascii(m, &ctx)?,
            Model::Venn(m) => venn::ascii(m, &ctx)?,
            Model::Quadrant(m) => quadrant::ascii(m, &ctx)?,
            Model::Sankey(m) => sankey::ascii(m, &ctx)?,
            Model::GitGraph(m) => gitgraph::ascii(m, &ctx)?,
            Model::XyChart(m) => xychart::ascii(m, &ctx)?,
            Model::Wardley(m) => wardley::ascii(m, &ctx)?,
            Model::Gantt(m) => gantt::ascii(m, &ctx)?,
            Model::Railroad(m) => railroad::ascii(m, &ctx)?,
            Model::EventModeling(m) => eventmodeling::ascii(m, &ctx)?,
            Model::Kanban(m) => kanban::ascii(m, &ctx)?,
            Model::Treemap(m) => treemap::ascii(m, &ctx)?,
            Model::Json(m) => json::ascii(m, &ctx)?,
            Model::Sequence(m) => sequence::ascii(m, &ctx)?,
            Model::Block(m) => block::ascii(m, &ctx)?,
            Model::Architecture(m) => architecture::ascii(m, &ctx)?,
            Model::C4(m) => c4::ascii(m, &ctx)?,
            Model::C4Beta(m) => c4::beta::ascii(m, &ctx)?,
        };
        check_output(&out, "text", &Limits::of(options))?;
        Ok(out)
    }

    /// The SVG, then `checkOutput`: [`to_svg`](Self::to_svg) with Mermaid 13's last render
    /// step, a `LIMIT` error for an SVG over `maxOutputLength` (4,000,000 characters).
    pub(crate) fn render(&self, options: &RenderOptions) -> Result<String> {
        let svg = self.to_svg(options);
        check_output(&svg, "SVG", &Limits::of(options))?;
        Ok(svg)
    }

    /// The SVG, whatever its length: the output limit is [`render`](Self::render)'s.
    pub(crate) fn to_svg(&self, options: &RenderOptions) -> String {
        let table = self.theme_table();
        let ctx = RenderContext::new(&self.config, table, options);
        match &self.model {
            Model::Info(m) => info::render(m, &ctx, &self.config),
            Model::Pie(m) => pie::render(m, &ctx),
            Model::Sequence(m) => sequence::render(m, &ctx),
            Model::Packet(m) => packet::render(m, &ctx),
            Model::Radar(m) => radar::render(m, &ctx),
            Model::Sankey(m) => sankey::render(m, &ctx),
            Model::Quadrant(m) => quadrant::render(m, &ctx),
            Model::Treemap(m) => treemap::render(m, &ctx),
            Model::XyChart(m) => xychart::render(m, &ctx),
            Model::Cynefin(m) => cynefin::render(m, &ctx),
            Model::Wardley(m) => wardley::render(m, &ctx),
            Model::Journey(m) => journey::render(m, &ctx),
            Model::Timeline(m) => timeline::render(m, &ctx),
            Model::Venn(m) => venn::render(m, &ctx),
            Model::Gantt(m) => gantt::render(m, &ctx),
            Model::GitGraph(m) => gitgraph::render(m, &ctx),
            Model::Railroad(m) => railroad::render(m, &ctx),
            Model::Ishikawa(m) => ishikawa::render(m, &ctx),
            Model::TreeView(m) => treeview::render(m, &ctx),
            Model::Flowchart(m) => flowchart::render(m, &ctx),
            Model::Agentflow(m) => agentflow::render(m, &ctx),
            Model::Json(m) => json::render(m, &ctx),
            Model::Class(m) => class::render(m, &ctx),
            Model::State(m) => state::render(m, &ctx),
            Model::Er(m) => er::render(m, &ctx),
            Model::Requirement(m) => requirement::render(m, &ctx),
            Model::Kanban(m) => kanban::render(m, &ctx),
            Model::UseCase(m) => usecase::render(m, &ctx),
            Model::Block(m) => block::render(m, &ctx),
            Model::C4(m) => c4::render(m, &ctx),
            Model::C4Beta(m) => c4::beta::render(m, &ctx),
            Model::Mindmap(m) => mindmap::render(m, &ctx),
            Model::Architecture(m) => architecture::render(m, &ctx),
            Model::EventModeling(m) => eventmodeling::render(m, &ctx),
        }
    }
}

/// Parses `src` as Mermaid 13 does.
pub(crate) fn parse(src: &str, options: &RenderOptions) -> Result<Diagram> {
    let mut limits = Limits::of(options);
    check_source(src, &limits)?;
    let pre = preprocess(src).map_err(|e| syntax_error(src, e.at, e.message))?;
    let kind = detect(src)?;
    let plugin: Plugin = match kind {
        DiagramKind::Info => info::PLUGIN,
        DiagramKind::Pie => pie::PLUGIN,
        DiagramKind::Sequence => sequence::PLUGIN,
        DiagramKind::Packet => packet::PLUGIN,
        DiagramKind::Radar => radar::PLUGIN,
        DiagramKind::Sankey => sankey::PLUGIN,
        DiagramKind::Quadrant => quadrant::PLUGIN,
        DiagramKind::Treemap => treemap::PLUGIN,
        DiagramKind::XYChart => xychart::PLUGIN,
        DiagramKind::Cynefin => cynefin::PLUGIN,
        DiagramKind::Wardley => wardley::PLUGIN,
        DiagramKind::Journey => journey::PLUGIN,
        DiagramKind::Timeline => timeline::PLUGIN,
        DiagramKind::Venn => venn::PLUGIN,
        DiagramKind::Gantt => gantt::PLUGIN,
        DiagramKind::GitGraph => gitgraph::PLUGIN,
        DiagramKind::Railroad => railroad::PLUGIN,
        DiagramKind::Ishikawa => ishikawa::PLUGIN,
        DiagramKind::TreeView => treeview::PLUGIN,
        DiagramKind::Flowchart => flowchart::PLUGIN,
        DiagramKind::Agentflow => agentflow::PLUGIN,
        DiagramKind::Json => json::PLUGIN,
        DiagramKind::Class => class::PLUGIN,
        DiagramKind::State => state::PLUGIN,
        DiagramKind::Er => er::PLUGIN,
        DiagramKind::Requirement => requirement::PLUGIN,
        DiagramKind::Kanban => kanban::PLUGIN,
        DiagramKind::UseCase => usecase::PLUGIN,
        DiagramKind::Block => block::PLUGIN,
        DiagramKind::C4 => c4::PLUGIN,
        DiagramKind::Mindmap => mindmap::PLUGIN,
        DiagramKind::Architecture => architecture::PLUGIN,
        DiagramKind::EventModeling => eventmodeling::PLUGIN,
        _ => {
            return Err(Error::new(
                ErrorKind::UnsupportedDiagram,
                0,
                0,
                format!("{kind:?} diagrams are not ported to Mermaid 13 yet"),
            ))
        }
    };
    // The `swimlane` type reads its own section over flowchart's, `c4-beta` over c4's (D534).
    let chain = match kind {
        DiagramKind::Flowchart => flowchart::site_chain(src, &pre),
        DiagramKind::C4 => c4::beta::is_header(src, &pre).then_some(("c4beta", None)),
        _ => None,
    };
    let config = Site::resolve_for(&plugin, chain, &pre);
    let costly_layout = lays_out_a_graph(kind) && layout::is_costly(&config);
    if costly_layout {
        limits.max_edges = limits.costly_edges();
    }
    let model = match kind {
        DiagramKind::Info => Model::Info(info::parse(src, &pre)?),
        DiagramKind::Sequence => Model::Sequence(sequence::parse(src, &pre, &limits)?),
        DiagramKind::Packet => Model::Packet(packet::parse(src, &pre, &config, &limits)?),
        DiagramKind::Radar => Model::Radar(radar::parse(src, &pre, &limits)?),
        DiagramKind::Sankey => Model::Sankey(sankey::parse(src, &pre, &limits)?),
        DiagramKind::Quadrant => Model::Quadrant(Box::new(quadrant::parse(src, &pre, &limits)?)),
        DiagramKind::Treemap => Model::Treemap(treemap::parse(src, &pre, &limits)?),
        DiagramKind::XYChart => Model::XyChart(Box::new(xychart::parse(src, &pre, &limits)?)),
        DiagramKind::Cynefin => Model::Cynefin(cynefin::parse(src, &pre, &limits)?),
        DiagramKind::Wardley => Model::Wardley(Box::new(wardley::parse(src, &pre, &limits)?)),
        DiagramKind::Journey => Model::Journey(journey::parse(src, &pre, &limits)?),
        DiagramKind::Timeline => Model::Timeline(timeline::parse(src, &pre, &limits)?),
        DiagramKind::Venn => Model::Venn(venn::parse(src, &pre, &limits)?),
        DiagramKind::Gantt => {
            Model::Gantt(Box::new(gantt::parse(src, &pre, &limits, options.now)?))
        }
        DiagramKind::GitGraph => Model::GitGraph(gitgraph::parse(src, &pre, &config, &limits)?),
        DiagramKind::Railroad => Model::Railroad(railroad::parse(src, &pre, &limits)?),
        DiagramKind::Ishikawa => Model::Ishikawa(ishikawa::parse(src, &pre, &limits)?),
        DiagramKind::TreeView => Model::TreeView(treeview::parse(src, &pre, &limits)?),
        DiagramKind::Flowchart => {
            Model::Flowchart(Box::new(flowchart::parse(src, &pre, &config, &limits)?))
        }
        DiagramKind::Agentflow => {
            Model::Agentflow(Box::new(agentflow::parse(src, &pre, &config, &limits)?))
        }
        DiagramKind::Json => Model::Json(Box::new(json::parse(src, &pre)?)),
        DiagramKind::Class => Model::Class(Box::new(class::parse(src, &pre, &limits)?)),
        DiagramKind::State => Model::State(Box::new(state::parse(src, &pre, &limits)?)),
        DiagramKind::Er => Model::Er(er::parse(src, &pre, &limits)?),
        DiagramKind::Requirement => Model::Requirement(requirement::parse(src, &pre, &limits)?),
        DiagramKind::Kanban => Model::Kanban(kanban::parse(src, &pre, &limits)?),
        DiagramKind::UseCase => Model::UseCase(Box::new(usecase::parse(src, &pre, &limits)?)),
        DiagramKind::Block => Model::Block(Box::new(block::parse(src, &pre, &limits)?)),
        DiagramKind::C4 if c4::beta::is_header(src, &pre) => {
            Model::C4Beta(Box::new(c4::beta::parse(src, &pre, &limits)?))
        }
        DiagramKind::C4 => Model::C4(Box::new(c4::parse(src, &pre, &limits)?)),
        DiagramKind::Mindmap => Model::Mindmap(mindmap::parse(src, &pre, &config, &limits)?),
        DiagramKind::Architecture => Model::Architecture(architecture::parse(src, &pre, &limits)?),
        DiagramKind::EventModeling => Model::EventModeling(eventmodeling::parse(src, &limits)?),
        _ => Model::Pie(pie::parse(src, &pre, &limits)?),
    };
    if costly_layout {
        // Mermaid does not count the links of these trees.
        let links = match &model {
            Model::Mindmap(m) => m.nodes.len().saturating_sub(1),
            Model::Json(m) => json::link_count(m, &config),
            _ => 0,
        };
        crate::check_edges(links, limits.max_edges)?;
    } else if let Model::Json(m) = &model {
        // Mermaid does not count these either.
        crate::check_edges(json::alias_count(m, &config), limits.max_edges)?;
    }
    Ok(Diagram {
        kind,
        config,
        title: pre.front_matter.and_then(|f| f.title),
        model,
    })
}

/// Whether the layout that `config.layout` names lays the diagram out.
fn lays_out_a_graph(kind: DiagramKind) -> bool {
    matches!(
        kind,
        DiagramKind::Flowchart
            | DiagramKind::Agentflow
            | DiagramKind::Class
            | DiagramKind::State
            | DiagramKind::Er
            | DiagramKind::Requirement
            | DiagramKind::UseCase
            | DiagramKind::Architecture
            | DiagramKind::Mindmap
            | DiagramKind::Json
    )
}

/// Mermaid 13's diagram detection: Mermaid 12's, plus the JSON diagram.
fn detect(src: &str) -> Result<DiagramKind> {
    match crate::detect(src) {
        Err(e) if e.kind() == ErrorKind::UnknownDiagram => {
            let first = crate::source::first_line(src).map(|l| l.text.trim());
            match first {
                // `json`, `json-beta`, `yaml` or `yaml-beta` where the diagram starts.
                _ if preprocess(src).is_ok_and(|pre| json::is_header(src, &pre)) => {
                    Ok(DiagramKind::Json)
                }
                // `c4-beta`, a C4 diagram with its own syntax.
                _ if preprocess(src).is_ok_and(|pre| c4::beta::is_header(src, &pre)) => {
                    Ok(DiagramKind::C4)
                }
                // `detectRadar`: bare `radar` (D946), not followed by a name character.
                Some(l)
                    if l.strip_prefix("radar").is_some_and(|r| {
                        !r.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-')
                    }) =>
                {
                    Ok(DiagramKind::Radar)
                }
                // Mermaid 13 also detects the bare railroad headers, in any case.
                _ if preprocess(src).is_ok_and(|pre| railroad::is_railroad_header(src, &pre)) => {
                    Ok(DiagramKind::Railroad)
                }
                // Mermaid 13 detects `ishikawa` and `ishikawa-beta` before any word boundary.
                _ if preprocess(src).is_ok_and(|pre| ishikawa::is_ishikawa_header(src, &pre)) => {
                    Ok(DiagramKind::Ishikawa)
                }
                // Mermaid 13 also detects the bare `swimlane` header (a flowchart, D946).
                _ if preprocess(src).is_ok_and(|pre| flowchart::is_swimlane_header(src, &pre)) => {
                    Ok(DiagramKind::Flowchart)
                }
                // Mermaid 13 also detects the bare `treeView` header.
                _ if preprocess(src).is_ok_and(|pre| treeview::is_treeview_header(src, &pre)) => {
                    Ok(DiagramKind::TreeView)
                }
                // Mermaid 13 also detects the bare `usecase` header.
                _ if preprocess(src).is_ok_and(|pre| usecase::is_usecase_header(src, &pre)) => {
                    Ok(DiagramKind::UseCase)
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
