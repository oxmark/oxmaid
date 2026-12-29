//! Mindmaps.
//!
//! Ports `@mermaid-js/diagram-mindmap`: `src/model.ts`, `src/plugin.ts` and `src/theme/table.ts`
//! here, the parser (`src/parser/*.ts`) in [`parser`], the layout (`src/layout/*.ts`) in
//! [`layout`], the render (`src/render/*.ts`) in [`render`].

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

/// The mindmap theme table (`theme/table.ts`).
pub(crate) static THEME: &DiagramTable = &generated::MINDMAP_THEME;

/// The config side of the plugin.
pub(crate) const PLUGIN: Plugin = Plugin {
    section: generated::MINDMAP_SECTION,
    defaults: Some(generated::mindmap_config_defaults),
    layout: generated::MINDMAP_LAYOUT,
};

/// `MINDMAP_SECTIONS`: the number of non-root sections.
pub(crate) const SECTIONS: usize = 11;

/// `MindmapShape`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Shape {
    Default,
    Rect,
    Rounded,
    Circle,
    Cloud,
    Bang,
    Hexagon,
}

impl Shape {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Shape::Default => "default",
            Shape::Rect => "rect",
            Shape::Rounded => "rounded",
            Shape::Circle => "circle",
            Shape::Cloud => "cloud",
            Shape::Bang => "bang",
            Shape::Hexagon => "hexagon",
        }
    }
}

/// `MindmapNode`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct MindmapNode {
    /// `n:<id>` or `n:<id>@k`.
    pub(crate) ast: String,
    /// v12's `nodeId`: the id as written, or the label of a node written without one.
    pub(crate) id: String,
    pub(crate) label: String,
    /// The label was a markdown string.
    pub(crate) markdown: bool,
    pub(crate) shape: Shape,
    /// v12's `level`: the indent width less the root's.
    pub(crate) level: usize,
    pub(crate) depth: usize,
    pub(crate) parent: Option<usize>,
    pub(crate) children: Vec<usize>,
    pub(crate) classes: Vec<String>,
    /// The `::icon(…)` text as written.
    pub(crate) icon: Option<String>,
    pub(crate) section: Option<usize>,
}

/// `MindmapModel`: the nodes in source order, the root first.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct MindmapModel {
    pub(crate) nodes: Vec<MindmapNode>,
}

#[cfg(test)]
mod tests {
    use crate::RenderOptions;

    /// Hostile sources neither panic nor hang: each renders or is rejected.
    #[test]
    fn hostile_sources_never_panic() {
        let options = RenderOptions::mermaid13();
        let mut deep = String::from("mindmap\n");
        for i in 0..300 {
            deep.push_str(&" ".repeat(i + 1));
            deep.push_str("n\n");
        }
        let mut wide = String::from("mindmap\nroot\n");
        for _ in 0..12_000 {
            wide.push_str("  f\n");
        }
        let sources = [
            deep.as_str(),
            wide.as_str(),
            "mindmap",
            "mindmap\n",
            "mindmap\n:::a",
            "mindmap\n::icon(x)",
            "mindmap\nroot\n  ::icon()\n",
            "mindmap\nroot((\n",
            "mindmap\nroot[\"`a\"]\n",
            "mindmap\nroot\nroot2",
            "mindmap\n  root\n a",
            "mindmap\nroot{{}}\n",
            "mindmap\nroot))x((\n  a)b(\n  c(-d-)\n",
            "mindmap\n\troot\n\t\t#35;#quot;\n",
            "mindmap\nroot\n  \u{2028}x\n",
        ];
        for src in sources {
            let _ = crate::render_with(src, &options);
        }
    }
}
