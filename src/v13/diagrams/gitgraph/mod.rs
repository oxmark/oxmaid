//! Git graphs.
//!
//! Ports `@mermaid-js/diagram-gitgraph`: `src/model.ts`, `src/plugin.ts` and `src/theme/table.ts`
//! here, the parser (`src/parser/{lexer,tokens,parser,build,convert}.ts`) in [`parser`], the
//! layout (`src/layout/*.ts`) in [`layout`], the render (`src/render/*.ts`) in [`render`].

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

/// The gitGraph theme table (`theme/table.ts`).
pub(crate) static THEME: &DiagramTable = &generated::GITGRAPH_THEME;

/// The config side of the plugin.
pub(crate) const PLUGIN: Plugin = Plugin {
    section: generated::GITGRAPH_SECTION,
    defaults: Some(generated::gitgraph_config_defaults),
    layout: generated::GITGRAPH_LAYOUT,
};

/// `GitDirection`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Direction {
    LR,
    TB,
    BT,
}

/// `GitCommitType` (and `GitWrittenType`, its first three).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CommitType {
    Normal,
    Reverse,
    Highlight,
    Merge,
    CherryPick,
}

/// `GitCommit`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct GitCommit {
    pub id: String,
    pub custom_id: bool,
    pub message: String,
    pub seq: usize,
    pub kind: CommitType,
    /// A merge's `type:`.
    pub custom_type: Option<CommitType>,
    pub tags: Vec<String>,
    pub parents: Vec<String>,
    pub branch: String,
    pub ast_id: String,
}

/// `GitBranch`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct GitBranch {
    pub name: String,
    pub order: f64,
    pub ast_id: Option<String>,
}

/// `GitModel` (the parts the layout and render read).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct GitModel {
    pub direction: Direction,
    /// By `seq`.
    pub commits: Vec<GitCommit>,
    /// In drawing order.
    pub branches: Vec<GitBranch>,
    pub title: Option<String>,
    pub acc_title: String,
    pub acc_descr: String,
}

#[cfg(test)]
mod tests {
    use crate::RenderOptions;

    /// Hostile sources neither panic nor hang: each renders or is rejected.
    #[test]
    fn hostile_sources_never_panic() {
        let options = RenderOptions::mermaid13();
        let bodies = [
            "gitGraph",
            "gitGraph:",
            "gitGraph BT:\ncommit id:\"a\"\ncommit id:\"a\"\ncommit id:\"a\"",
            "gitGraph\ncommit id:\"a\"\nbranch b\ncommit id:\"a\"\ncheckout main\nmerge b",
            "gitGraph\ncommit\nbranch x\ncherry-pick id:\"0-9e3779b\"",
            "gitGraph\ncommit id:\"1-3c6ef36\"\ncommit\ncommit",
            "gitGraph TB:\ncommit tag:\"\" tag:\"&amp;\"\nbranch \"a\\nb\" order: 3\ncommit",
            "gitGraph\ncommit\nbranch b\ncommit\ncheckout main\nmerge b\ncherry-pick id:\"x\"",
            "gitGraph\n  commit id: \"%>@#\"\n  branch titled\n",
            "gitGraph\n10.5",
            "gitGraph\ncommit msg: \"unclosed",
            "gitGraph LR\ncommit",
            "gitGraph\ntitle   \naccTitle: x\naccDescr {\n a\n}\ncommit",
        ];
        for body in bodies {
            for src in [
                body.to_string(),
                format!("---\ntitle: T\nconfig:\n  theme: redux\n  gitGraph:\n    parallelCommits: true\n    mainBranchOrder: 2\n---\n{body}"),
                format!("%%{{init: {{\"theme\": \"forest\", \"gitGraph\": {{\"showBranches\": false, \"rotateCommitLabel\": false, \"mainBranchName\": \"\"}}}}}}%%\n{body}"),
            ] {
                let _ = crate::render_with(&src, &options);
            }
        }
    }

    /// Many commits and branches render in linear time; the SVG is past Mermaid 13's output
    /// limit, so `render_with` refuses it, as Mermaid 13 does (`LIMIT`).
    #[test]
    fn large_graph_renders() {
        let mut src = String::from("gitGraph\n");
        let mut i = 0;
        while src.len() < 49_000 {
            if i % 10 == 0 {
                src.push_str(&format!("branch b{i}\n"));
            }
            src.push_str("commit\n");
            i += 1;
        }
        let options = RenderOptions::mermaid13();
        let svg = crate::parse_with(&src, &options).unwrap().to_svg(&options);
        assert!(svg.contains("b10"));
        let err = crate::render_with(&src, &options).unwrap_err();
        assert_eq!(err.kind(), crate::ErrorKind::LimitExceeded);
    }
}
