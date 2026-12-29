//! Architecture diagrams.
//!
//! Ports `@mermaid-js/diagram-architecture`: `src/model.ts`, `src/plugin.ts`, `src/label.ts` and
//! `src/theme/table.ts` here, the parser (`src/parser/*.ts`) in [`parser`], the layout
//! (`src/layout/{layout,prepare,metrics,engine}.ts`) in [`layout`], the render
//! (`src/render/{render,edges,assets,paint}.ts`) in [`render`] and the built-in icons
//! (`src/render/builtins.ts`) in [`builtins`].

mod ascii;
mod builtins;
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

/// The architecture theme table (`theme/table.ts`).
pub(crate) static THEME: &DiagramTable = &generated::ARCHITECTURE_THEME;

/// The config side of the plugin.
pub(crate) const PLUGIN: Plugin = Plugin {
    section: generated::ARCHITECTURE_SECTION,
    defaults: Some(generated::architecture_config_defaults),
    layout: generated::ARCHITECTURE_LAYOUT,
};

/// `ArchitectureSide`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Side {
    L,
    R,
    T,
    B,
}

impl Side {
    pub(crate) fn horizontal(self) -> bool {
        matches!(self, Side::L | Side::R)
    }
}

/// `ArchitectureService`. `title` and `icon_text` carry their markdown flag.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Service {
    pub(crate) id: String,
    pub(crate) icon: Option<String>,
    pub(crate) icon_text: Option<(String, bool)>,
    pub(crate) title: Option<(String, bool)>,
    pub(crate) parent: Option<String>,
    pub(crate) ast: String,
}

/// `ArchitectureJunction`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Junction {
    pub(crate) id: String,
    pub(crate) parent: Option<String>,
    pub(crate) ast: String,
}

/// `ArchitectureGroup`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Group {
    pub(crate) id: String,
    pub(crate) icon: Option<String>,
    pub(crate) title: Option<(String, bool)>,
    pub(crate) parent: Option<String>,
    pub(crate) ast: String,
}

/// `ArchitectureEdge`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Edge {
    pub(crate) lhs_id: String,
    pub(crate) lhs_dir: Side,
    pub(crate) lhs_into: bool,
    pub(crate) lhs_group: bool,
    pub(crate) rhs_id: String,
    pub(crate) rhs_dir: Side,
    pub(crate) rhs_into: bool,
    pub(crate) rhs_group: bool,
    pub(crate) title: Option<(String, bool)>,
    pub(crate) ast: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AlignDirection {
    Row,
    Column,
}

/// `ArchitectureAlignment`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Alignment {
    pub(crate) direction: AlignDirection,
    pub(crate) members: Vec<String>,
}

/// `ArchitectureModel`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ArchitectureModel {
    pub(crate) groups: Vec<Group>,
    pub(crate) services: Vec<Service>,
    pub(crate) junctions: Vec<Junction>,
    pub(crate) edges: Vec<Edge>,
    pub(crate) alignments: Vec<Alignment>,
    pub(crate) acc_title: String,
    pub(crate) acc_descr: String,
}

/// `readArchitectureLabel`: a markdown string's backticks dropped, then core's label handler.
pub(crate) fn read_label(
    text: &str,
    markdown: bool,
    always: bool,
) -> crate::v13::core::text::LabelSource {
    let inner = if markdown {
        let mut c = text.chars();
        c.next();
        c.next_back();
        c.as_str()
    } else {
        text
    };
    crate::v13::core::text::label_source(inner, markdown, always)
}

#[cfg(test)]
mod tests {
    use crate::RenderOptions;

    /// Hostile sources neither panic nor hang: each renders or is rejected.
    #[test]
    fn hostile_sources_never_panic() {
        let options = RenderOptions::mermaid13();
        let mut deep = String::from("architecture-beta\ngroup g0\n");
        for i in 1..300 {
            deep.push_str(&format!("group g{i} in g{}\n", i - 1));
        }
        deep.push_str("service s in g299\n");
        let mut many = String::from("architecture-beta\n");
        for i in 0..400 {
            many.push_str(&format!("service s{i}\n"));
        }
        for i in 1..400 {
            many.push_str(&format!("s{}:R --> L:s{i}\n", i - 1));
        }
        let sources = [
            deep.as_str(),
            many.as_str(),
            "architecture-beta",
            "architecture-beta\nservice a\na:R -- L:a\n",
            "architecture-beta\nservice a[\n",
            "architecture-beta\nservice a(\n",
            "architecture-beta\nservice a \"x\n",
            "architecture-beta\nservice a \"`x`\"[\"`y`\"]\nservice b\na:L -[\"`z`\"]- R:b\n",
            "architecture-beta\ngroup g\nservice a in g\nservice b in g\na{group}:L -- R:b\n",
            "architecture-beta\nservice a\nservice b\na{group}:L -- R:b{group}\nalign row a a\n",
            "architecture-beta\nservice a\nalign column a\n",
            "architecture-beta\naccDescr {\nunclosed",
            "architecture-beta\nservice a in a\n",
        ];
        for src in sources {
            let _ = crate::render_with(src, &options);
        }
    }
}
