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

/// SVG rendering options.
///
/// All renderers use [`Self::id_prefix`]. The font, spacing, padding and theme
/// fields apply to classic flowcharts (`config.look: classic`). Neo flowcharts,
/// sequence diagrams and class diagrams use their own drawing defaults and
/// supported source configuration.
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
    /// same way. It counts each pair of sets of a Venn diagram (32 sets at
    /// most by default), as its layout costs more. Swimlane flowcharts accept
    /// 500 links like Mermaid, but their router grows with the cube of the
    /// links: 500 dense links take several seconds.
    pub max_edges: usize,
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
        }
    }
}
