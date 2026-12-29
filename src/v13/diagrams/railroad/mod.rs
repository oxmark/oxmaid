//! Railroad diagrams, in their four notations (IR, EBNF, ABNF, PEG).
//!
//! Ports `@mermaid-js/diagram-railroad`: `src/model.ts`, `src/plugin.ts`, `src/config.ts` and
//! `src/theme/table.ts` here, the parsers (`src/parser/**/*.ts`) in [`parser`], the layout
//! (`src/layout/{layout,geometry,metrics,text}.ts`) in [`layout`], the render
//! (`src/render/*.ts`) in [`render`].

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
pub(crate) use parser::{is_railroad_header, parse};
pub(crate) use render::render;

/// The railroad theme table (`theme/table.ts`).
pub(crate) static THEME: &DiagramTable = &generated::RAILROAD_THEME;

/// The config side of the plugin.
pub(crate) const PLUGIN: Plugin = Plugin {
    section: generated::RAILROAD_SECTION,
    defaults: Some(generated::railroad_config_defaults),
    layout: generated::RAILROAD_LAYOUT,
};

/// `RailroadNotation`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Notation {
    Ir,
    Ebnf,
    Abnf,
    Peg,
}

impl Notation {
    /// The v12 diagram type that reads it (`aria-roledescription`).
    fn name(self) -> &'static str {
        match self {
            Notation::Ir => "railroad",
            Notation::Ebnf => "railroadEbnf",
            Notation::Abnf => "railroadAbnf",
            Notation::Peg => "railroadPeg",
        }
    }
}

/// `RailroadNodeKind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NodeKind {
    Terminal,
    Nonterminal,
    Sequence,
    Choice,
    Optional,
    Repetition,
    Special,
}

impl NodeKind {
    fn name(self) -> &'static str {
        match self {
            NodeKind::Terminal => "terminal",
            NodeKind::Nonterminal => "nonterminal",
            NodeKind::Sequence => "sequence",
            NodeKind::Choice => "choice",
            NodeKind::Optional => "optional",
            NodeKind::Repetition => "repetition",
            NodeKind::Special => "special",
        }
    }
}

/// `RailroadNode`: one node type for the seven kinds.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Node {
    pub kind: NodeKind,
    pub ast: String,
    /// A terminal's value, a nonterminal's name or a special's text.
    pub text: String,
    /// A repetition's `min`.
    pub min: f64,
    /// A special made from tokens (PEG's predicates and `.`).
    pub literal: bool,
    /// A sequence's elements, a choice's alternatives, or the one element.
    pub children: Vec<Node>,
}

/// `RailroadRule`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Rule {
    pub name: String,
    pub ast: String,
    pub definition: Node,
}

/// `RailroadModel`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RailroadModel {
    pub notation: Notation,
    pub rules: Vec<Rule>,
    pub acc_title: String,
    pub acc_descr: String,
}

#[cfg(test)]
mod tests {
    use crate::RenderOptions;

    /// Hostile sources neither panic nor hang: each renders or is rejected.
    ///
    /// Like Mermaid, the parser reads groups nested 500 deep. Unoptimized
    /// builds need about 4 MB of stack for that, more than a test thread's
    /// 2 MB, so the cases run on a thread with a main thread's 8 MB.
    #[test]
    fn hostile_sources_never_panic() {
        std::thread::Builder::new()
            .stack_size(8 << 20)
            .spawn(hostile_sources)
            .unwrap()
            .join()
            .unwrap();
    }

    fn hostile_sources() {
        let options = RenderOptions::mermaid13();
        let deep_groups = format!(
            "railroad-ebnf-beta\na = {}\"x\"{} ;",
            "(".repeat(3000),
            ")".repeat(3000)
        );
        let deep_calls = format!(
            "railroad-beta\na = {}terminal(\"x\"){} ;",
            "optional(".repeat(300),
            ")".repeat(300)
        );
        let bodies = [
            "railroad-beta",
            "railroad",
            "RAILROAD-BETA\na = terminal(\"x\") ;",
            "railroad-beta\na = terminal(\"x\\",
            "railroad-beta\nchoice = terminal(\"x\") ;",
            "railroad-ebnf-beta\na = ? ; b = c ;",
            "railroad-ebnf-beta\na = (* never closed",
            "railroad-abnf-beta\na = %x ;",
            "railroad-abnf-beta\na = 99999999999999999999*\"x\" ;",
            "railroad-peg-beta\nA <- #amp; ;",
            "railroad-peg-beta\nA <- &&B ;",
            "railroad-beta\na = special(\"\") ;\nb = terminal(\"\\t\") ;",
            deep_groups.as_str(),
            deep_calls.as_str(),
        ];
        for body in bodies {
            for src in [
                body.to_string(),
                format!("---\nconfig:\n  railroad:\n    padding: -1\n    fontFamily: \"x;y\"\n    lineColor: red\n---\n{body}"),
            ] {
                let _ = crate::render_with(&src, &options);
            }
        }
    }
}
