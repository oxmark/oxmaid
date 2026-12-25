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
///
/// [`V12`](Self::V12), the default, renders like Mermaid 12.4.1. [`V13`](Self::V13)
/// renders like Mermaid 13.0.0 in Node with `deterministic: true` and the
/// plugins of `@mermaid-js/mermaid-max` (hand-drawn look, ELK, grid and
/// tidy-tree layouts): text is measured with Mermaid 13's own font tables, so
/// the output does not depend on a browser. Mermaid 13 is a rewrite whose SVG
/// differs from Mermaid 12's for every diagram type, and its renderer is being
/// ported type by type: until a type is ported, [`parse_with`](crate::parse_with)
/// and [`render_with`](crate::render_with) reject it with
/// [`ErrorKind::UnsupportedDiagram`](crate::ErrorKind::UnsupportedDiagram) under
/// `V13`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum MermaidVersion {
    /// Mermaid 12.4.1.
    #[default]
    V12,
    /// Mermaid 13.0.0. Needs the `mermaid13` Cargo feature (on by default).
    #[cfg(feature = "mermaid13")]
    V13,
}

/// SVG rendering options.
///
/// All renderers use [`Self::id_prefix`]. The font, spacing, padding and theme
/// fields apply to classic flowcharts (`config.look: classic`). Neo flowcharts,
/// sequence diagrams and class diagrams use their own drawing defaults and
/// supported source configuration.
///
/// Under [`MermaidVersion::V13`], only [`Self::id_prefix`], the limits and
/// [`Self::now`] apply: fonts, spacing and colours come from the diagram's
/// configuration (front matter and directives), as in Mermaid 13. Start from
/// [`RenderOptions::mermaid13`] for Mermaid 13's defaults.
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
    /// Largest accepted number of edges (Mermaid: `maxEdges`, 500).
    ///
    /// Mermaid checks it for flowcharts and agentflows only. Oxmaid also
    /// applies it to the relations of class, state, ER, requirement, use
    /// case, block, architecture and C4 diagrams, whose layout cost grows the
    /// same way, and counts as edges the nodes of mindmaps and architecture
    /// diagrams, the links of Sankey diagrams and the pairs of sets of Venn
    /// diagrams: 32 sets at most by default, in Mermaid 13 too, where a pair
    /// weighs like ten edges. Swimlane flowcharts accept 500 links like
    /// Mermaid, but their router grows with the cube of the links: 500 dense
    /// links take most of a minute.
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
            max_edges: 500,
            mermaid_version: MermaidVersion::V12,
            now: None,
        }
    }
}

impl RenderOptions {
    /// Mermaid 13's defaults: [`MermaidVersion::V13`], and 5,000 edges at
    /// most (Mermaid 13's `maxEdges`).
    #[cfg(feature = "mermaid13")]
    pub fn mermaid13() -> Self {
        Self {
            max_edges: 5_000,
            mermaid_version: MermaidVersion::V13,
            ..Self::default()
        }
    }
}
