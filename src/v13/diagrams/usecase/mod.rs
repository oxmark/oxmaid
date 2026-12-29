//! UML use case diagrams.
//!
//! Ports `@mermaid-js/diagram-usecase`: `src/model.ts`, `src/plugin.ts` and the AST ids of
//! `src/parser/ast.ts` here, over the Mermaid 12 parser of this crate (`crate::usecase`), whose
//! model holds the same elements in the same order (`model.ts`: "as v12's usecase DB held it").
//! The layout (`src/layout/*.ts`) is in [`layout`], the render (`src/render/*.ts`) in
//! [`render`].

mod ascii;
#[rustfmt::skip]
#[allow(clippy::all)]
mod generated;
mod layout;
mod render;

use crate::usecase::{NodeKind, UseCase};
use crate::v13::core::config::Plugin;
use crate::v13::core::pipeline::{limit_error, Limits};
use crate::v13::core::preprocess::{diagram_start, is_space, Preprocessed};
use crate::v13::core::theme::DiagramTable;
use crate::v13::shared::parser::rule::escape_id;
use crate::Result;

pub(crate) use ascii::ascii;
pub(crate) use render::render;

/// The usecase theme table (`theme/table.ts`).
pub(crate) static THEME: &DiagramTable = &generated::USECASE_THEME;

/// The config side of the plugin.
pub(crate) const PLUGIN: Plugin = Plugin {
    section: generated::USECASE_SECTION,
    defaults: Some(generated::usecase_config_defaults),
    layout: generated::USECASE_LAYOUT,
};

/// `UsecaseModel`: Mermaid 12's model, with the AST id of each element's first mention.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct UsecaseModel {
    pub(crate) uc: UseCase,
    /// The AST id of each node of `uc.nodes` (`actor:A`, `usecase:A`, `note:<n>`, `json:P`).
    pub(crate) node_ast: Vec<String>,
    /// The AST id of each boundary (`boundary:B`).
    pub(crate) boundary_ast: Vec<String>,
    /// The AST id of each relationship: `rel:e1`, or `rel:A->B` then `rel:A->B@2`, …
    pub(crate) rel_ast: Vec<String>,
    /// The front-matter title.
    pub(crate) title: Option<String>,
    pub(crate) acc_title: String,
    pub(crate) acc_descr: String,
}

/// Parses a usecase diagram (the Mermaid 12 parser), then names its elements as the AST does.
pub(crate) fn parse(src: &str, pre: &Preprocessed, limits: &Limits) -> Result<UsecaseModel> {
    let at = diagram_start(src, pre).min(src.len());
    let uc = if src[at..].starts_with("usecase-beta") {
        crate::usecase::parse(src)?
    } else {
        // Mermaid 13's bare `usecase` header: Mermaid 12's parser reads it as `usecase-beta`.
        let end = at + "usecase".len().min(src.len() - at);
        crate::usecase::parse(&format!("{}-beta{}", &src[..end], &src[end..]))?
    };
    let nodes = uc.nodes.len() + uc.boundaries.len();
    if nodes > limits.max_nodes {
        return Err(limit_error(format!(
            "Too many actors, use cases, boundaries, JSON nodes and notes: {nodes} (maxNodes is {})",
            limits.max_nodes
        )));
    }
    if uc.relationships.len() > limits.max_edges {
        return Err(limit_error(format!(
            "Too many relationships: {} (maxEdges is {})",
            uc.relationships.len(),
            limits.max_edges
        )));
    }
    let mut notes = 0;
    let node_ast = uc
        .nodes
        .iter()
        .map(|n| match &n.kind {
            NodeKind::Actor(_) => format!("actor:{}", escape_id(&n.id)),
            NodeKind::Ellipse | NodeKind::Rectangle => format!("usecase:{}", escape_id(&n.id)),
            NodeKind::Note { .. } => {
                notes += 1;
                format!("note:{notes}")
            }
            NodeKind::Json { .. } => format!("json:{}", escape_id(&n.id)),
        })
        .collect();
    let boundary_ast = uc
        .boundaries
        .iter()
        .map(|b| format!("boundary:{}", escape_id(&b.id)))
        .collect();
    let mut seen: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    let rel_ast = uc
        .relationships
        .iter()
        .map(|r| {
            let base = if r.explicit_id {
                format!("rel:{}", escape_id(&r.id))
            } else {
                format!("rel:{}->{}", escape_id(&r.source), escape_id(&r.target))
            };
            let n = seen.entry(base.clone()).or_insert(0);
            *n += 1;
            if *n == 1 {
                base
            } else {
                format!("{base}@{n}")
            }
        })
        .collect();
    let title = pre.front_matter.as_ref().and_then(|f| f.title.clone());
    Ok(UsecaseModel {
        acc_title: uc.acc_title.clone().unwrap_or_default(),
        acc_descr: uc.acc_descr.clone().unwrap_or_default(),
        uc,
        node_ast,
        boundary_ast,
        rel_ast,
        title,
    })
}

/// `detectUsecase`: the body starts with `usecase` (or `usecase-beta`) and a space or its end.
pub(crate) fn is_usecase_header(src: &str, pre: &Preprocessed) -> bool {
    let at = diagram_start(src, pre).min(src.len());
    let rest = &src[at..];
    let rest = rest
        .strip_prefix("usecase-beta")
        .or_else(|| rest.strip_prefix("usecase"));
    rest.is_some_and(|r| r.chars().next().is_none_or(is_space))
}

/// `cls`: each class with its non-word characters removed, each after a space.
pub(crate) fn cls(names: &[String]) -> String {
    let mut out = String::new();
    for n in names {
        let c: String = n
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
            .collect();
        if !c.is_empty() {
            out.push(' ');
            out.push_str(&c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use crate::RenderOptions;

    #[test]
    fn hostile_sources_never_panic() {
        let options = RenderOptions::mermaid13();
        let chain: String = (0..3_000)
            .map(|i| format!("  a{i} --> a{}\n", i + 1))
            .collect();
        let chain = format!("usecase-beta\n{chain}");
        let notes: String = (0..500)
            .map(|i| format!("  note for A \"n{i}\"\n"))
            .collect();
        let notes = format!("usecase-beta\n  A\n{notes}");
        let nested = format!("usecase-beta\n  json P@{}\n", "[".repeat(10_000));
        let sources = [
            chain.as_str(),
            notes.as_str(),
            nested.as_str(),
            "usecase-beta",
            "usecase-beta\n  A --> A",
            "usecase-beta\n  systemBoundary B\n  end\n  A --> B",
            "usecase-beta\n  A(\"`x",
            "usecase-beta\n  json P@{ \"a\": }",
            "usecase-beta\n  A@{ business: true }\n  A --|> A",
            "usecase-beta\n  A -- \" \" --> B",
            "---\nconfig:\n  usecase:\n    nodeSpacing: -1\n    actorFontSize: x\n---\nusecase-beta\n  actor A\n  A --> B",
        ];
        for src in sources {
            let _ = crate::render_with(src, &options);
        }
    }
}
