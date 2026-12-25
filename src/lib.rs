//! # oxmaid
//!
//! A Rust port of [Mermaid](https://mermaid.js.org): text to SVG diagrams,
//! without a browser or JavaScript.
//!
//! Oxmaid targets Mermaid 12.4.1. [`detect`] recognizes diagram headers,
//! [`parse`] exposes typed models, and [`render`] produces SVG. Native
//! layouts and text measurement can differ from Mermaid's browser output.
//!
//! [`RenderOptions::mermaid13`] selects Mermaid 13.0.0's output instead
//! ([`MermaidVersion::V13`]), for the diagram types ported so far. It needs the
//! `mermaid13` Cargo feature, on by default.
//!
//! ```
//! let svg = oxmaid::render("flowchart LR\n  A[Start] --> B{Ok?}\n  B -->|yes| C[End]").unwrap();
//! assert!(svg.starts_with("<svg"));
//! ```
#![forbid(unsafe_code)]
// Some shared helpers serve the Mermaid 13 renderer only.
#![cfg_attr(not(feature = "mermaid13"), allow(dead_code, unused_imports))]

pub mod agentflow;
pub mod architecture;
pub mod block;
mod browser_math;
pub mod c4;
pub mod class;
mod color;
pub mod config;
mod config_keys;
mod containment;
mod css;
pub mod cynefin;
mod dagre;
mod doc;
mod dom;
mod elk;
pub mod er;
mod error;
pub mod event_modeling;
#[allow(dead_code)]
mod fdlibm;
pub mod flowchart;
mod font_metrics;
mod font_metrics_extra;
mod font_metrics_fallback;
mod font_metrics_svg;
pub mod gantt;
pub mod gitgraph;
mod grid;
pub mod info;
pub mod ishikawa;
mod jison;
pub mod journey;
mod jsmath;
pub mod kanban;
mod layered;
pub mod layout;
mod libm32;
pub mod mindmap;
mod options;
pub mod packet;
pub mod pie;
mod purify;
pub mod quadrant_chart;
pub mod radar;
pub mod railroad;
pub mod requirement;
mod rough;
mod ryu;
pub mod sankey;
pub mod sequence;
mod source;
pub mod state;
mod styles;
mod svg;
pub mod text;
mod theme;
pub mod timeline;
pub mod tree_view;
pub mod treemap;
pub mod usecase;
#[cfg(feature = "mermaid13")]
pub mod v13;
pub mod venn;
pub mod wardley;
pub mod xychart;
pub mod zenuml;

pub use error::{Error, ErrorKind};
pub use options::{MermaidVersion, RenderOptions, Theme};

pub type Result<T> = std::result::Result<T, Error>;

/// Diagram type recognized from the header.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum DiagramKind {
    Flowchart,
    Sequence,
    ZenUml,
    Class,
    Wardley,
    Mindmap,
    Agentflow,
    EventModeling,
    Block,
    Railroad,
    GitGraph,
    UseCase,
    Cynefin,
    Architecture,
    Ishikawa,
    C4,
    Treemap,
    Requirement,
    State,
    Er,
    TreeView,
    Sankey,
    Gantt,
    Venn,
    Timeline,
    Journey,
    Kanban,
    XYChart,
    Radar,
    Quadrant,
    Packet,
    Info,
    Pie,
    /// Mermaid 13's JSON diagram (`json`), which Mermaid 12 does not have.
    Json,
}

/// A parsed diagram.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Diagram {
    Flowchart(flowchart::Flowchart),
    Sequence(sequence::SequenceDiagram),
    ZenUml(zenuml::ZenUml),
    Class(class::ClassDiagram),
    Wardley(wardley::Wardley),
    Mindmap(mindmap::Mindmap),
    Agentflow(agentflow::Agentflow),
    EventModeling(event_modeling::EventModeling),
    Block(block::Block),
    Railroad(railroad::Railroad),
    GitGraph(gitgraph::GitGraph),
    UseCase(usecase::UseCase),
    Cynefin(cynefin::Cynefin),
    Architecture(architecture::Architecture),
    Ishikawa(ishikawa::Ishikawa),
    C4(c4::C4),
    Treemap(treemap::Treemap),
    Requirement(requirement::Requirement),
    State(state::State),
    Er(er::Er),
    TreeView(tree_view::TreeView),
    Sankey(sankey::Sankey),
    Gantt(gantt::Gantt),
    Venn(venn::Venn),
    Timeline(timeline::Timeline),
    Journey(journey::Journey),
    Kanban(kanban::Kanban),
    XYChart(xychart::XYChart),
    Radar(radar::Radar),
    Quadrant(quadrant_chart::Quadrant),
    Packet(packet::Packet),
    Info(info::Info),
    Pie(pie::Pie),
    /// A diagram parsed for [`MermaidVersion::V13`] by [`parse_with`].
    #[cfg(feature = "mermaid13")]
    Mermaid13(v13::Diagram),
}

impl Diagram {
    pub fn kind(&self) -> DiagramKind {
        match self {
            Diagram::Flowchart(_) => DiagramKind::Flowchart,
            Diagram::Sequence(_) => DiagramKind::Sequence,
            Diagram::ZenUml(_) => DiagramKind::ZenUml,
            Diagram::Class(_) => DiagramKind::Class,
            Diagram::Wardley(_) => DiagramKind::Wardley,
            Diagram::Mindmap(_) => DiagramKind::Mindmap,
            Diagram::Agentflow(_) => DiagramKind::Agentflow,
            Diagram::EventModeling(_) => DiagramKind::EventModeling,
            Diagram::Block(_) => DiagramKind::Block,
            Diagram::Railroad(_) => DiagramKind::Railroad,
            Diagram::GitGraph(_) => DiagramKind::GitGraph,
            Diagram::UseCase(_) => DiagramKind::UseCase,
            Diagram::Cynefin(_) => DiagramKind::Cynefin,
            Diagram::Architecture(_) => DiagramKind::Architecture,
            Diagram::Ishikawa(_) => DiagramKind::Ishikawa,
            Diagram::C4(_) => DiagramKind::C4,
            Diagram::Treemap(_) => DiagramKind::Treemap,
            Diagram::Requirement(_) => DiagramKind::Requirement,
            Diagram::State(_) => DiagramKind::State,
            Diagram::Er(_) => DiagramKind::Er,
            Diagram::TreeView(_) => DiagramKind::TreeView,
            Diagram::Sankey(_) => DiagramKind::Sankey,
            Diagram::Gantt(_) => DiagramKind::Gantt,
            Diagram::Venn(_) => DiagramKind::Venn,
            Diagram::Timeline(_) => DiagramKind::Timeline,
            Diagram::Journey(_) => DiagramKind::Journey,
            Diagram::Kanban(_) => DiagramKind::Kanban,
            Diagram::XYChart(_) => DiagramKind::XYChart,
            Diagram::Radar(_) => DiagramKind::Radar,
            Diagram::Quadrant(_) => DiagramKind::Quadrant,
            Diagram::Packet(_) => DiagramKind::Packet,
            Diagram::Info(_) => DiagramKind::Info,
            Diagram::Pie(_) => DiagramKind::Pie,
            #[cfg(feature = "mermaid13")]
            Diagram::Mermaid13(d) => d.kind(),
        }
    }

    /// The number of edges [`RenderOptions::max_edges`] counts.
    pub fn edge_count(&self) -> usize {
        match self {
            Diagram::Flowchart(d) => d.edges.len(),
            Diagram::Agentflow(d) => d.graph.edges.len(),
            Diagram::Class(d) => d.relations.len(),
            Diagram::State(d) => d.transitions.len(),
            Diagram::Er(d) => d.relationships.len(),
            Diagram::Requirement(d) => d.relationships.len(),
            Diagram::UseCase(d) => d.relationships.len(),
            Diagram::Block(d) => d.edges.len(),
            // Architecture's layout also pushes its unlinked nodes apart.
            Diagram::Architecture(d) => {
                let nodes = d.groups.len() + d.services.len() + d.junctions.len();
                d.edges.len().max(nodes)
            }
            // Each node but the root hangs from a link.
            Diagram::Mindmap(d) => d.nodes.len().saturating_sub(1),
            Diagram::Sankey(d) => d.links.len(),
            Diagram::C4(d) => d.relationships.len(),
            // Venn's layout fits every pair of sets, like an edge each.
            Diagram::Venn(d) => venn::fitted_pairs(d.regions.iter().map(|r| r.sets.as_slice())),
            _ => 0,
        }
    }

    /// Checks [`RenderOptions::max_edges`]. [`render_with`] calls it; call it
    /// before [`Self::to_svg`] when rendering a parsed untrusted diagram.
    pub fn check_limits(&self, options: &RenderOptions) -> Result<()> {
        check_edges(self.edge_count(), options.max_edges)
    }

    /// Renders the diagram to SVG, like [`Self::to_svg`], with Mermaid 13's
    /// last render step for a [`Diagram::Mermaid13`]: an SVG longer than
    /// 4,000,000 characters (UTF-16 code units, Mermaid's `maxOutputLength`)
    /// fails with [`ErrorKind::LimitExceeded`] instead of being returned. A
    /// Mermaid 12 diagram has no output limit and always renders.
    ///
    /// [`render_with`] renders through it.
    pub fn try_to_svg(&self, options: &RenderOptions) -> Result<String> {
        match self {
            #[cfg(feature = "mermaid13")]
            Diagram::Mermaid13(d) => d.render(options),
            _ => Ok(self.to_svg(options)),
        }
    }

    /// Renders the diagram to SVG.
    ///
    /// It does not check [`RenderOptions::max_edges`]: see
    /// [`Self::check_limits`]. Nor does it check Mermaid 13's output limit:
    /// see [`Self::try_to_svg`].
    ///
    /// The diagram decides the Mermaid release: one parsed by [`parse`] renders
    /// like Mermaid 12, one parsed by [`parse_with`] under
    /// [`MermaidVersion::V13`] like Mermaid 13, whatever
    /// [`RenderOptions::mermaid_version`] says.
    pub fn to_svg(&self, options: &RenderOptions) -> String {
        match self {
            #[cfg(feature = "mermaid13")]
            Diagram::Mermaid13(d) => d.to_svg(options),
            Diagram::Flowchart(f) => flowchart::render(f, options),
            Diagram::Sequence(d) => sequence::render(d, options),
            Diagram::ZenUml(d) => zenuml::render(d, options),
            Diagram::Class(d) => class::render(d, options),
            Diagram::Wardley(d) => wardley::render(d, options),
            Diagram::Mindmap(d) => mindmap::render(d, options),
            Diagram::Agentflow(d) => agentflow::render(d, options),
            Diagram::EventModeling(d) => event_modeling::render(d, options),
            Diagram::Block(d) => block::render(d, options),
            Diagram::Railroad(d) => railroad::render(d, options),
            Diagram::GitGraph(d) => gitgraph::render(d, options),
            Diagram::UseCase(d) => usecase::render(d, options),
            Diagram::Cynefin(d) => cynefin::render(d, options),
            Diagram::Architecture(d) => architecture::render(d, options),
            Diagram::Ishikawa(d) => ishikawa::render(d, options),
            Diagram::C4(d) => c4::render(d, options),
            Diagram::Treemap(d) => treemap::render(d, options),
            Diagram::Requirement(d) => requirement::render(d, options),
            Diagram::State(d) => state::render(d, options),
            Diagram::Er(d) => er::render(d, options),
            Diagram::TreeView(d) => tree_view::render(d, options),
            Diagram::Sankey(d) => sankey::render(d, options),
            Diagram::Gantt(d) => gantt::render(d, options),
            Diagram::Venn(d) => venn::render(d, options),
            Diagram::Timeline(d) => timeline::render(d, options),
            Diagram::Journey(d) => journey::render(d, options),
            Diagram::Kanban(d) => kanban::render(d, options),
            Diagram::XYChart(d) => xychart::render(d, options),
            Diagram::Radar(d) => radar::render(d, options),
            Diagram::Quadrant(d) => quadrant_chart::render(d, options),
            Diagram::Packet(d) => packet::render(d, options),
            Diagram::Info(d) => info::render(d, options),
            Diagram::Pie(d) => pie::render(d, options),
        }
    }
}

pub(crate) fn check_edges(edges: usize, max: usize) -> Result<()> {
    if edges > max {
        return Err(Error::new(
            ErrorKind::LimitExceeded,
            0,
            0,
            format!("Edge limit exceeded. {edges} edges found, but the limit is {max}."),
        ));
    }
    Ok(())
}

/// Detects the diagram type from its header.
pub fn detect(src: &str) -> Result<DiagramKind> {
    let first = source::first_line(src)
        .ok_or_else(|| Error::new(ErrorKind::Empty, 0, 0, "diagram is empty"))?;
    let keyword = first
        .text
        .split(|c: char| c.is_whitespace() || c == ';')
        .next()
        .unwrap_or("");
    let header = keyword.split_once("%%").map_or(keyword, |(name, _)| name);
    match keyword {
        "flowchart" | "graph" | "flowchart-elk" | "swimlane-beta" => Ok(DiagramKind::Flowchart),
        _ if header == "sequenceDiagram" => Ok(DiagramKind::Sequence),
        k if k.starts_with("zenuml") => Ok(DiagramKind::ZenUml),
        k if k.starts_with("wardley-beta") => Ok(DiagramKind::Wardley),
        k if k.starts_with("mindmap") => Ok(DiagramKind::Mindmap),
        // Mermaid 12.4 accepts `agentflow`; `agentflow-beta` stays an alias.
        "agentflow" | "agentflow-beta" => Ok(DiagramKind::Agentflow),
        "eventmodeling" => Ok(DiagramKind::EventModeling),
        k if k.starts_with("eventmodeling%%") => Ok(DiagramKind::EventModeling),
        "block" | "block-beta" => Ok(DiagramKind::Block),
        k if k.starts_with("block%%") || k.starts_with("block-beta%%") => Ok(DiagramKind::Block),
        "railroad-beta" | "railroad-ebnf-beta" | "railroad-abnf-beta" | "railroad-peg-beta" => {
            Ok(DiagramKind::Railroad)
        }
        k if k.starts_with("railroad-beta%%")
            || k.starts_with("railroad-ebnf-beta%%")
            || k.starts_with("railroad-abnf-beta%%")
            || k.starts_with("railroad-peg-beta%%") =>
        {
            Ok(DiagramKind::Railroad)
        }
        "gitGraph" => Ok(DiagramKind::GitGraph),
        k if k.starts_with("gitGraph:") || k.starts_with("gitGraph%%") => Ok(DiagramKind::GitGraph),
        "usecase-beta" => Ok(DiagramKind::UseCase),
        "cynefin-beta" => Ok(DiagramKind::Cynefin),
        k if k.starts_with("cynefin-beta:") || k.starts_with("cynefin-beta%%") => {
            Ok(DiagramKind::Cynefin)
        }
        "architecture-beta" => Ok(DiagramKind::Architecture),
        k if k.starts_with("architecture-beta%%") => Ok(DiagramKind::Architecture),
        _ if header.eq_ignore_ascii_case("ishikawa")
            || header.eq_ignore_ascii_case("ishikawa-beta") =>
        {
            Ok(DiagramKind::Ishikawa)
        }
        "C4Context" | "C4Container" | "C4Component" | "C4Dynamic" | "C4Deployment" => {
            Ok(DiagramKind::C4)
        }
        k if k.starts_with("C4Context%%")
            || k.starts_with("C4Container%%")
            || k.starts_with("C4Component%%")
            || k.starts_with("C4Dynamic%%")
            || k.starts_with("C4Deployment%%") =>
        {
            Ok(DiagramKind::C4)
        }
        "treemap" | "treemap-beta" => Ok(DiagramKind::Treemap),
        k if k.starts_with("treemap%%") || k.starts_with("treemap-beta%%") => {
            Ok(DiagramKind::Treemap)
        }
        "requirementDiagram" => Ok(DiagramKind::Requirement),
        k if k.starts_with("requirementDiagram%%") => Ok(DiagramKind::Requirement),
        "stateDiagram" | "stateDiagram-v2" => Ok(DiagramKind::State),
        k if k.starts_with("stateDiagram%%") || k.starts_with("stateDiagram-v2%%") => {
            Ok(DiagramKind::State)
        }
        "erDiagram" => Ok(DiagramKind::Er),
        k if k.starts_with("erDiagram%%") => Ok(DiagramKind::Er),
        "treeView-beta" => Ok(DiagramKind::TreeView),
        k if k.starts_with("treeView-beta%%") => Ok(DiagramKind::TreeView),
        "sankey" | "sankey-beta" => Ok(DiagramKind::Sankey),
        k if k.starts_with("sankey%%") || k.starts_with("sankey-beta%%") => Ok(DiagramKind::Sankey),
        "gantt" => Ok(DiagramKind::Gantt),
        k if k.starts_with("gantt%%") => Ok(DiagramKind::Gantt),
        "venn-beta" => Ok(DiagramKind::Venn),
        k if k.starts_with("venn-beta%%") => Ok(DiagramKind::Venn),
        "timeline" => Ok(DiagramKind::Timeline),
        k if k.starts_with("timeline%%") => Ok(DiagramKind::Timeline),
        "journey" => Ok(DiagramKind::Journey),
        k if k.starts_with("journey%%") => Ok(DiagramKind::Journey),
        "kanban" => Ok(DiagramKind::Kanban),
        k if k.starts_with("kanban%%") => Ok(DiagramKind::Kanban),
        "xychart" | "xychart-beta" => Ok(DiagramKind::XYChart),
        k if k.starts_with("xychart%%") || k.starts_with("xychart-beta%%") => {
            Ok(DiagramKind::XYChart)
        }
        "radar-beta" => Ok(DiagramKind::Radar),
        k if k.starts_with("radar-beta:") || k.starts_with("radar-beta%%") => {
            Ok(DiagramKind::Radar)
        }
        "quadrantChart" => Ok(DiagramKind::Quadrant),
        k if k.starts_with("quadrantChart%%") => Ok(DiagramKind::Quadrant),
        "packet" | "packet-beta" => Ok(DiagramKind::Packet),
        k if k.starts_with("packet%%") || k.starts_with("packet-beta") => Ok(DiagramKind::Packet),
        "info" => Ok(DiagramKind::Info),
        k if k.starts_with("info%%") => Ok(DiagramKind::Info),
        "pie" => Ok(DiagramKind::Pie),
        k if k.starts_with("pie%%") => Ok(DiagramKind::Pie),
        k if k.starts_with("classDiagram") => Ok(DiagramKind::Class),
        k => Err(Error::new(
            ErrorKind::UnknownDiagram,
            first.number,
            first.offset + 1,
            format!("unknown diagram type `{k}`"),
        )),
    }
}

/// Parses a Mermaid source, without the size limits of [`parse_with`].
pub fn parse(src: &str) -> Result<Diagram> {
    parse_limited(src, usize::MAX)
}

/// [`parse`], refusing more than `max_edges` edges while it reads where a
/// short source can ask for a huge graph. The caller still checks the total.
fn parse_limited(src: &str, max_edges: usize) -> Result<Diagram> {
    match detect(src)? {
        DiagramKind::Flowchart => flowchart::parse_limited(src, max_edges).map(Diagram::Flowchart),
        DiagramKind::Sequence => sequence::parse(src).map(Diagram::Sequence),
        DiagramKind::ZenUml => zenuml::parse(src).map(Diagram::ZenUml),
        DiagramKind::Class => class::parse(src).map(Diagram::Class),
        DiagramKind::Wardley => wardley::parse(src).map(Diagram::Wardley),
        DiagramKind::Mindmap => mindmap::parse(src).map(Diagram::Mindmap),
        DiagramKind::Agentflow => agentflow::parse_limited(src, max_edges).map(Diagram::Agentflow),
        DiagramKind::EventModeling => event_modeling::parse(src).map(Diagram::EventModeling),
        DiagramKind::Block => block::parse(src).map(Diagram::Block),
        DiagramKind::Railroad => railroad::parse(src).map(Diagram::Railroad),
        DiagramKind::GitGraph => gitgraph::parse(src).map(Diagram::GitGraph),
        DiagramKind::UseCase => usecase::parse(src).map(Diagram::UseCase),
        DiagramKind::Cynefin => cynefin::parse(src).map(Diagram::Cynefin),
        DiagramKind::Architecture => architecture::parse(src).map(Diagram::Architecture),
        DiagramKind::Ishikawa => ishikawa::parse(src).map(Diagram::Ishikawa),
        DiagramKind::C4 => c4::parse(src).map(Diagram::C4),
        DiagramKind::Treemap => treemap::parse(src).map(Diagram::Treemap),
        DiagramKind::Requirement => requirement::parse(src).map(Diagram::Requirement),
        DiagramKind::State => state::parse(src).map(Diagram::State),
        DiagramKind::Er => er::parse(src).map(Diagram::Er),
        DiagramKind::TreeView => tree_view::parse(src).map(Diagram::TreeView),
        DiagramKind::Sankey => sankey::parse(src).map(Diagram::Sankey),
        DiagramKind::Gantt => gantt::parse(src).map(Diagram::Gantt),
        DiagramKind::Venn => venn::parse(src).map(Diagram::Venn),
        DiagramKind::Timeline => timeline::parse(src).map(Diagram::Timeline),
        DiagramKind::Journey => journey::parse(src).map(Diagram::Journey),
        DiagramKind::Kanban => kanban::parse(src).map(Diagram::Kanban),
        DiagramKind::XYChart => xychart::parse(src).map(Diagram::XYChart),
        DiagramKind::Radar => radar::parse(src).map(Diagram::Radar),
        DiagramKind::Quadrant => quadrant_chart::parse(src).map(Diagram::Quadrant),
        DiagramKind::Packet => packet::parse(src).map(Diagram::Packet),
        DiagramKind::Info => info::parse(src).map(Diagram::Info),
        DiagramKind::Pie => pie::parse(src).map(Diagram::Pie),
        // `detect` follows Mermaid 12, which has no JSON diagram.
        DiagramKind::Json => Err(Error::new(
            ErrorKind::UnknownDiagram,
            0,
            0,
            "the JSON diagram needs Mermaid 13 (RenderOptions::mermaid13)",
        )),
    }
}

/// Parses and renders a Mermaid source to SVG with default options.
pub fn render(src: &str) -> Result<String> {
    static DEFAULTS: std::sync::OnceLock<RenderOptions> = std::sync::OnceLock::new();
    render_with(src, DEFAULTS.get_or_init(RenderOptions::default))
}

/// Parses and renders a Mermaid source to SVG.
///
/// Fails with [`ErrorKind::LimitExceeded`] when the source or its number of
/// edges exceeds [`RenderOptions::max_text_size`] or
/// [`RenderOptions::max_edges`], like Mermaid; under
/// [`MermaidVersion::V13`], also when the SVG exceeds Mermaid 13's output
/// limit (see [`Diagram::try_to_svg`]).
pub fn render_with(src: &str, options: &RenderOptions) -> Result<String> {
    parse_with(src, options)?.try_to_svg(options)
}

/// Parses a Mermaid source and checks it against
/// [`RenderOptions::max_text_size`] and [`RenderOptions::max_edges`]: the
/// [`Diagram`] it returns is safe to pass to [`Diagram::to_svg`] with the
/// same options. Use it instead of [`parse`] for untrusted sources.
///
/// Under [`MermaidVersion::V13`] it parses the source as Mermaid 13 does and
/// returns [`Diagram::Mermaid13`].
pub fn parse_with(src: &str, options: &RenderOptions) -> Result<Diagram> {
    #[cfg(feature = "mermaid13")]
    if options.mermaid_version == MermaidVersion::V13 {
        return v13::parse(src, options).map(Diagram::Mermaid13);
    }
    check_text_size(src, options.max_text_size)?;
    let diagram = parse_limited(src, options.max_edges)?;
    diagram.check_limits(options)?;
    Ok(diagram)
}

/// Mermaid's `maxTextSize` check, on the source without front matter,
/// directives and `%%` comments, in UTF-16 code units like JavaScript.
fn check_text_size(src: &str, max: usize) -> Result<()> {
    // Cheap exit: a UTF-16 length never exceeds the UTF-8 one.
    if src.len() <= max {
        return Ok(());
    }
    let mut lines = src.lines().peekable();
    // Front matter: `---` up to the next `---` line.
    if lines.peek().is_some_and(|l| l.trim_end() == "---") {
        lines.next();
        for l in lines.by_ref() {
            if l.trim_end() == "---" {
                break;
            }
        }
    }
    let size: usize = lines
        .filter(|l| !l.trim_start().starts_with("%%"))
        .map(|l| l.encode_utf16().count() + 1)
        .sum();
    if size > max {
        return Err(Error::new(
            ErrorKind::LimitExceeded,
            0,
            0,
            format!("Maximum text size in diagram exceeded ({size} > {max})"),
        ));
    }
    Ok(())
}
