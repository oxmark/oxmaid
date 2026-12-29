//! # oxmaid
//!
//! A Rust port of [Mermaid](https://mermaid.js.org): text to SVG diagrams, or to text ones,
//! without a browser or JavaScript.
//!
//! [`render`] draws a diagram like Mermaid 13.0.0, in its `default` theme: the
//! Neo look for every diagram type. A `theme` in the diagram's configuration
//! picks another one. ZenUML diagrams, whose Mermaid 13 renderer is not ported
//! yet, are drawn as before.
//!
//! [`render_text`] draws it with characters instead, for a terminal or a log.
//!
//! The `mermaid12` Cargo feature, on by default, adds the Mermaid 12.4.1
//! renderer (`RenderOptions::mermaid12`) and `parse`, which exposes Mermaid
//! 12's typed models. [`detect`] recognizes diagram headers.
//!
//! ```
//! let svg = oxmaid::render("flowchart LR\n  A[Start] --> B{Ok?}\n  B -->|yes| C[End]").unwrap();
//! assert!(svg.starts_with("<svg"));
//! ```
#![forbid(unsafe_code)]
// The Mermaid 13 and ZenUML renderers use only part of the Mermaid 12 modules.
#![cfg_attr(not(feature = "mermaid12"), allow(dead_code, unused_imports))]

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
pub mod v13;
pub mod venn;
pub mod wardley;
pub mod xychart;
pub mod zenuml;

pub use error::{Error, ErrorKind};
pub use options::{MermaidVersion, RenderOptions, TextCharset, TextOptions, TextPadding, Theme};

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

/// Defines [`Diagram`] from the Mermaid 12 model and renderer of each type.
macro_rules! diagram {
    ($($kind:ident($model:ty) => $render:path,)*) => {
        /// A parsed diagram.
        #[derive(Debug, Clone, PartialEq)]
        #[non_exhaustive]
        pub enum Diagram {
            $($kind($model),)*
            /// A diagram parsed for [`MermaidVersion::V13`] by [`parse_with`].
            Mermaid13(v13::Diagram),
        }

        impl Diagram {
            pub fn kind(&self) -> DiagramKind {
                match self {
                    $(Diagram::$kind(_) => DiagramKind::$kind,)*
                    Diagram::Mermaid13(d) => d.kind(),
                }
            }

            /// Renders the diagram to SVG.
            ///
            /// It does not check [`RenderOptions::max_edges`]: see
            /// [`Self::check_limits`]. Nor does it check Mermaid 13's output
            /// limit: see [`Self::try_to_svg`].
            ///
            /// The diagram decides the Mermaid release, whatever
            /// [`RenderOptions::mermaid_version`] says: one parsed by `parse`
            /// renders like Mermaid 12, one parsed by [`parse_with`] under
            /// [`MermaidVersion::V13`] like Mermaid 13.
            pub fn to_svg(&self, options: &RenderOptions) -> String {
                match self {
                    $(Diagram::$kind(d) => $render(d, options),)*
                    Diagram::Mermaid13(d) => d.to_svg(options),
                }
            }
        }
    };
}

#[cfg(feature = "mermaid12")]
diagram! {
    Flowchart(flowchart::Flowchart) => flowchart::render,
    Sequence(sequence::SequenceDiagram) => sequence::render,
    ZenUml(zenuml::ZenUml) => zenuml::render,
    Class(class::ClassDiagram) => class::render,
    Wardley(wardley::Wardley) => wardley::render,
    Mindmap(mindmap::Mindmap) => mindmap::render,
    Agentflow(agentflow::Agentflow) => agentflow::render,
    EventModeling(event_modeling::EventModeling) => event_modeling::render,
    Block(block::Block) => block::render,
    Railroad(railroad::Railroad) => railroad::render,
    GitGraph(gitgraph::GitGraph) => gitgraph::render,
    UseCase(usecase::UseCase) => usecase::render,
    Cynefin(cynefin::Cynefin) => cynefin::render,
    Architecture(architecture::Architecture) => architecture::render,
    Ishikawa(ishikawa::Ishikawa) => ishikawa::render,
    C4(c4::C4) => c4::render,
    Treemap(treemap::Treemap) => treemap::render,
    Requirement(requirement::Requirement) => requirement::render,
    State(state::State) => state::render,
    Er(er::Er) => er::render,
    TreeView(tree_view::TreeView) => tree_view::render,
    Sankey(sankey::Sankey) => sankey::render,
    Gantt(gantt::Gantt) => gantt::render,
    Venn(venn::Venn) => venn::render,
    Timeline(timeline::Timeline) => timeline::render,
    Journey(journey::Journey) => journey::render,
    Kanban(kanban::Kanban) => kanban::render,
    XYChart(xychart::XYChart) => xychart::render,
    Radar(radar::Radar) => radar::render,
    Quadrant(quadrant_chart::Quadrant) => quadrant_chart::render,
    Packet(packet::Packet) => packet::render,
    Info(info::Info) => info::render,
    Pie(pie::Pie) => pie::render,
}

// ZenUML has no Mermaid 13 renderer yet: it is always there.
#[cfg(not(feature = "mermaid12"))]
diagram! {
    ZenUml(zenuml::ZenUml) => zenuml::render,
}

impl Diagram {
    /// The number of edges [`RenderOptions::max_edges`] counts in a Mermaid 12
    /// diagram. [`parse_with`] counts those of a [`Diagram::Mermaid13`].
    pub fn edge_count(&self) -> usize {
        match self {
            #[cfg(feature = "mermaid12")]
            Diagram::Flowchart(d) => d.edges.len(),
            #[cfg(feature = "mermaid12")]
            Diagram::Agentflow(d) => d.graph.edges.len(),
            #[cfg(feature = "mermaid12")]
            Diagram::Class(d) => d.relations.len(),
            #[cfg(feature = "mermaid12")]
            Diagram::State(d) => d.transitions.len(),
            #[cfg(feature = "mermaid12")]
            Diagram::Er(d) => d.relationships.len(),
            #[cfg(feature = "mermaid12")]
            Diagram::Requirement(d) => d.relationships.len(),
            #[cfg(feature = "mermaid12")]
            Diagram::UseCase(d) => d.relationships.len(),
            #[cfg(feature = "mermaid12")]
            Diagram::Block(d) => d.edges.len(),
            // Architecture's layout also pushes its unlinked nodes apart.
            #[cfg(feature = "mermaid12")]
            Diagram::Architecture(d) => {
                let nodes = d.groups.len() + d.services.len() + d.junctions.len();
                d.edges.len().max(nodes)
            }
            // Each node but the root hangs from a link.
            #[cfg(feature = "mermaid12")]
            Diagram::Mindmap(d) => d.nodes.len().saturating_sub(1),
            #[cfg(feature = "mermaid12")]
            Diagram::Sankey(d) => d.links.len(),
            #[cfg(feature = "mermaid12")]
            Diagram::C4(d) => d.relationships.len(),
            // Venn's layout fits every pair of sets, like an edge each.
            #[cfg(feature = "mermaid12")]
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
            Diagram::Mermaid13(d) => d.render(options),
            _ => Ok(self.to_svg(options)),
        }
    }

    /// Renders the diagram as text, for a terminal, a log or a code comment:
    /// see [`render_text`].
    ///
    /// Only a [`Diagram::Mermaid13`] has a text output: any other fails with
    /// [`ErrorKind::UnsupportedDiagram`]. A drawing over Mermaid 13's work or
    /// output limits fails with [`ErrorKind::LimitExceeded`].
    pub fn try_to_text(&self, text: &TextOptions, options: &RenderOptions) -> Result<String> {
        match self {
            Diagram::Mermaid13(d) => d.render_text(text, options),
            _ => Err(Error::new(
                ErrorKind::UnsupportedDiagram,
                0,
                0,
                format!("{:?} diagrams have no text output", self.kind()),
            )),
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

/// Parses a Mermaid source into Mermaid 12's typed model, without the size
/// limits of [`parse_with`]. [`Diagram::to_svg`] draws it like Mermaid 12.
#[cfg(feature = "mermaid12")]
pub fn parse(src: &str) -> Result<Diagram> {
    parse_limited(src, usize::MAX)
}

/// [`parse`], refusing more than `max_edges` edges while it reads where a
/// short source can ask for a huge graph. The caller still checks the total.
#[cfg(feature = "mermaid12")]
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
            "the JSON diagram needs Mermaid 13",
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

/// Parses and renders a Mermaid source as text, like Mermaid 13's `ascii`
/// format: lines drawn with box-drawing characters, without trailing spaces or
/// a final line break.
///
/// ```
/// let text = oxmaid::render_text("flowchart LR\n  A[Start] --> B[End]").unwrap();
/// assert_eq!(
///     text,
///     "┌───────┐      ┌─────┐\n\
///      │ Start ├─────►│ End │\n\
///      └───────┘      └─────┘"
/// );
/// ```
pub fn render_text(src: &str) -> Result<String> {
    render_text_with(src, &TextOptions::default(), &RenderOptions::default())
}

/// [`render_text`] with the charset, the padding and the width to fit. Of
/// `options`, only the limits and [`RenderOptions::now`] apply, under
/// [`MermaidVersion::V13`].
pub fn render_text_with(src: &str, text: &TextOptions, options: &RenderOptions) -> Result<String> {
    parse_with(src, options)?.try_to_text(text, options)
}

/// Parses a Mermaid source and checks it against
/// [`RenderOptions::max_text_size`] and [`RenderOptions::max_edges`]: the
/// [`Diagram`] it returns is safe to pass to [`Diagram::to_svg`] with the
/// same options.
///
/// Under [`MermaidVersion::V13`], the default, it parses the source as Mermaid
/// 13 does and returns [`Diagram::Mermaid13`], or [`Diagram::ZenUml`] for a
/// ZenUML diagram, which has no Mermaid 13 renderer yet.
pub fn parse_with(src: &str, options: &RenderOptions) -> Result<Diagram> {
    match options.mermaid_version {
        MermaidVersion::V13 if matches!(detect(src), Ok(DiagramKind::ZenUml)) => {
            check_text_size(src, options.max_text_size)?;
            zenuml::parse(src).map(Diagram::ZenUml)
        }
        MermaidVersion::V13 => v13::parse(src, options).map(Diagram::Mermaid13),
        #[cfg(feature = "mermaid12")]
        MermaidVersion::V12 => {
            check_text_size(src, options.max_text_size)?;
            let diagram = parse_limited(src, options.max_edges)?;
            diagram.check_limits(options)?;
            Ok(diagram)
        }
    }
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
