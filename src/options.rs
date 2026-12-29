/// Rendering colors. Defaults follow Mermaid's `default` theme.
#[derive(Debug, Clone, PartialEq)]
pub struct Theme {
    pub node_fill: String,
    pub node_stroke: String,
    pub line: String,
    pub text: String,
    pub edge_label_background: String,
    pub cluster_fill: String,
    pub cluster_stroke: String,
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            node_fill: "#ECECFF".into(),
            node_stroke: "#9370DB".into(),
            line: "#333333".into(),
            text: "#333333".into(),
            edge_label_background: "#E8E8E8".into(),
            cluster_fill: "#FFFFDE".into(),
            cluster_stroke: "#AAAA33".into(),
        }
    }
}

/// The Mermaid release whose output oxmaid reproduces.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum MermaidVersion {
    /// Mermaid 12.4.1. Needs the `mermaid12` Cargo feature (on by default).
    #[cfg(feature = "mermaid12")]
    V12,
    /// Mermaid 13.0.0, the default, in Node with `deterministic: true` and the
    /// plugins of `@mermaid-js/mermaid-max` (hand-drawn look, ELK, grid and
    /// tidy-tree layouts): text is measured with Mermaid 13's own font tables,
    /// so the output does not depend on a browser.
    ///
    /// Mermaid 13 has no `look` setting: the theme carries the look. Its
    /// `default` theme draws every diagram type in the Neo look, and `classic`
    /// is the default theme of Mermaid 12.
    #[default]
    V13,
}

/// The characters text output is drawn with (Mermaid 13's `ascii.charset`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum TextCharset {
    /// Box-drawing characters and arrows: `┌──┐`, `─►`.
    #[default]
    Unicode,
    /// Lines, corners and arrows in plain ASCII: `+--+`, `->`. Labels keep
    /// their own characters.
    Ascii,
}

/// The room around the labels of text output (Mermaid 13's `ascii.padding`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum TextPadding {
    #[default]
    Compact,
    /// A blank line above and below each label, and wider gaps.
    Roomy,
}

/// Options of the text output, [`render_text_with`](crate::render_text_with).
///
/// A field left at `None` follows the diagram's own configuration (`ascii` in
/// its front matter or directives), then Mermaid 13's default.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TextOptions {
    pub charset: Option<TextCharset>,
    pub padding: Option<TextPadding>,
    /// The columns to fit, in terminal cells. The drawing is laid out narrower
    /// where its type allows it, and never cropped: it can still be wider.
    pub max_width: Option<usize>,
}

/// SVG rendering options.
///
/// Under [`MermaidVersion::V13`], only [`Self::id_prefix`], the limits and
/// [`Self::now`] apply: fonts, spacing and colours come from the diagram's
/// configuration (front matter and directives), as in Mermaid 13.
///
/// Under Mermaid 12, the font, spacing, padding and theme fields apply to
/// classic flowcharts (`config.look: classic`). Neo flowcharts, sequence
/// diagrams and class diagrams use their own drawing defaults and supported
/// source configuration.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderOptions {
    pub font_family: String,
    pub font_size: f64,
    /// Space between two nodes of the same rank (Mermaid: `nodeSpacing`).
    pub node_spacing: f64,
    /// Space between two ranks (Mermaid: `rankSpacing`).
    pub rank_spacing: f64,
    /// Margin around the diagram.
    pub padding: f64,
    /// Prefix of SVG `id`s; change it when several diagrams share a page.
    pub id_prefix: String,
    pub theme: Theme,
    /// Largest accepted source, in UTF-16 code units, not counting front
    /// matter, directives and comments (Mermaid: `maxTextSize`, 50,000).
    /// [`render_with`](crate::render_with) fails with
    /// [`ErrorKind::LimitExceeded`](crate::ErrorKind::LimitExceeded) above it.
    pub max_text_size: usize,
    /// Largest accepted number of edges (Mermaid: `maxEdges`): 5,000 like
    /// Mermaid 13, and 500 in `RenderOptions::mermaid12` like Mermaid 12.
    ///
    /// Under [`MermaidVersion::V13`], where the layout cost of an edge grows
    /// much faster than the diagram, only 500 are accepted, or a tenth of this
    /// limit when that is more: the links of diagrams laid out by ELK,
    /// `swimlane` or `compass` (each node of a mindmap and each box of a JSON diagram hangs
    /// from one) and the pairs of sets of Venn diagrams (32 sets).
    ///
    /// Mermaid 12 checks the limit for flowcharts and agentflows only. Oxmaid
    /// also applies it to the relations of class, state, ER, requirement, use
    /// case, block, architecture and C4 diagrams, whose layout cost grows the
    /// same way, and counts as edges the nodes of mindmaps and architecture
    /// diagrams, the links of Sankey diagrams and the pairs of sets of Venn
    /// diagrams. Its swimlane router grows with the cube of the links: 500
    /// dense links take most of a minute.
    pub max_edges: usize,
    /// The Mermaid release to reproduce.
    pub mermaid_version: MermaidVersion,
    /// The instant Gantt charts take as today, in milliseconds since the Unix
    /// epoch (Mermaid 13's `now` render option). `None` reads the system
    /// clock. Only [`MermaidVersion::V13`] renders read it.
    pub now: Option<i64>,
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self {
            font_family: "\"trebuchet ms\", verdana, arial, sans-serif".into(),
            font_size: 16.0,
            node_spacing: 50.0,
            rank_spacing: 50.0,
            padding: 8.0,
            id_prefix: "oxmaid".into(),
            theme: Theme::default(),
            max_text_size: 50_000,
            max_edges: 5_000,
            mermaid_version: MermaidVersion::V13,
            now: None,
        }
    }
}

impl RenderOptions {
    /// Mermaid 12.4.1's defaults: [`MermaidVersion::V12`], and 500 edges at
    /// most.
    #[cfg(feature = "mermaid12")]
    pub fn mermaid12() -> Self {
        Self {
            max_edges: 500,
            mermaid_version: MermaidVersion::V12,
            ..Self::default()
        }
    }

    /// Mermaid 13's defaults, which are also [`Self::default`]'s.
    pub fn mermaid13() -> Self {
        Self::default()
    }
}
