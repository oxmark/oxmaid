//! Kanban boards.
//!
//! Ports `@mermaid-js/diagram-kanban`: `src/model.ts`, `src/plugin.ts`, `src/priority.ts` and
//! `src/theme/{table,columns}.ts` here, the parser (`src/parser/*.ts` over the shared
//! indentation-tree lexer and parser, `shared/src/parser/tree-{lexer,parser}.ts`) in [`parser`],
//! the layout (`src/layout/*.ts`) in [`layout`], the render (`src/render/*.ts`) in [`render`].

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

/// The kanban theme table (`theme/table.ts`).
pub(crate) static THEME: &DiagramTable = &generated::KANBAN_THEME;

/// The config side of the plugin.
pub(crate) const PLUGIN: Plugin = Plugin {
    section: generated::KANBAN_SECTION,
    defaults: Some(generated::kanban_config_defaults),
    layout: generated::KANBAN_LAYOUT,
};

/// `KanbanItem`: a column or a card.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct KanbanItem {
    /// `n:<id>` or `n:<id>@k`.
    pub(crate) ast: String,
    /// The label (the text in the shape, the id, or `@{ label }`).
    pub(crate) label: String,
    /// The label was a markdown string (`["`…`"]`), held without its wrapper.
    pub(crate) markdown: bool,
    pub(crate) ticket: Option<String>,
    pub(crate) assigned: Option<String>,
    /// `@{ priority }` when it was a YAML string; any other value is never drawn.
    pub(crate) priority: Option<String>,
    /// The last of `@{ icon }` and `::icon(…)`.
    pub(crate) icon: Option<String>,
    /// The words of the last `:::` line.
    pub(crate) classes: Vec<String>,
}

/// `KanbanColumn`: its item and its cards, indexes into [`KanbanModel::items`].
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct KanbanColumn {
    pub(crate) item: usize,
    pub(crate) cards: Vec<usize>,
}

/// `KanbanModel`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct KanbanModel {
    pub(crate) items: Vec<KanbanItem>,
    pub(crate) columns: Vec<KanbanColumn>,
    pub(crate) acc_title: String,
    pub(crate) acc_descr: String,
}

/// `BAR_PRIORITIES`: the priorities a card draws a bar for.
pub(crate) fn is_bar_priority(p: &str) -> bool {
    matches!(p, "Very High" | "High" | "Low" | "Very Low")
}

#[cfg(test)]
mod tests {
    use crate::RenderOptions;

    #[test]
    fn hostile_sources_never_panic() {
        let options = RenderOptions::mermaid13();
        let wide = format!("kanban\n{}", "  c\n    card\n".repeat(6_000));
        let columns: String = (0..5_000).map(|i| format!("  c{i}\n")).collect();
        let columns = format!("kanban\n{columns}");
        let open = format!("kanban\n  a[{}", "x(".repeat(10_000));
        let data = format!("kanban\n  a@{{ ticket: \"{}", "\n  ".repeat(10_000));
        let acc = format!("kanban\n{}", "  accDescr {\n".repeat(10_000));
        let sources = [
            wide.as_str(),
            columns.as_str(),
            open.as_str(),
            data.as_str(),
            acc.as_str(),
            "kanban",
            "kanban\n  :::x",
            "kanban\n  ::icon(",
            "kanban\n  a[\"`x",
            "kanban\n  a@{",
            "kanban\n  a@{ x: [}",
            "kanban\n  a@{ ^ }",
            "kanban\n  a\n:::\nb",
            "kanban\n  a[x}\n  b]",
            "kanban\n  a\u{2028}b",
            "kanban\n  a@{ label: [1, [2, null]], icon: {a: 1}, priority: 3 }",
        ];
        for src in sources {
            let _ = crate::render_with(src, &options);
        }
    }
}
