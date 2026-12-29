//! State diagrams.
//!
//! Ports `@mermaid-js/diagram-state`: `src/plugin.ts`, `src/theme/table.ts`, the config defaults
//! (`src/generated/config-defaults.ts`) and the model types of `src/parser/model.ts` here; the
//! lexer (`src/parser/{lexer,tokens,terminals,view}.ts`) in [`lexer`], the parser and the model
//! builder (`src/parser/{parser,cursor,model,regions,names,tables}.ts`) in [`parser`], the
//! layout (`src/layout/{prepare,layout,metrics,symbol-ends,curve}.ts`) in [`layout`] and the
//! render (`src/render/{render,shapes}.ts`) in [`render`].

mod ascii;
#[rustfmt::skip]
#[allow(clippy::all)]
mod generated;
mod layout;
mod lexer;
mod parser;
mod render;

use crate::v13::core::config::Plugin;
use crate::v13::core::embed::EmbeddedBlock;
use crate::v13::core::layout::types::Dir;
use crate::v13::core::theme::DiagramTable;

pub(crate) use ascii::ascii;
pub(crate) use parser::parse;
pub(crate) use render::render;

/// The state theme table (`theme/table.ts`).
pub(crate) static THEME: &DiagramTable = &generated::STATE_THEME;

/// The config side of the plugin (`configDefaults`).
pub(crate) const PLUGIN: Plugin = Plugin {
    section: generated::STATE_SECTION,
    defaults: Some(generated::state_config_defaults),
    layout: generated::STATE_LAYOUT,
};

/// `StateKind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StateKind {
    Plain,
    Choice,
    Fork,
    Join,
    Start,
    End,
    Composite,
    /// An embedded diagram block: `mermaid id["Title"] { … }`.
    Embed,
}

/// `StateNode`: one state.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct StateNode {
    pub(crate) id: String,
    pub(crate) ast: String,
    pub(crate) kind: StateKind,
    /// The label lines as written; empty: the label is the id.
    pub(crate) descriptions: Vec<String>,
    /// The indexes of the descriptions written as a markdown string.
    pub(crate) markdown: Vec<usize>,
    pub(crate) parent: Option<String>,
    pub(crate) classes: Vec<String>,
    pub(crate) styles: Vec<String>,
    pub(crate) dir: Option<Dir>,
    /// A block's title; empty when it has none.
    pub(crate) title: String,
}

/// `StateRegion`: the part of a composite between `--` separators.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct StateRegion {
    pub(crate) id: String,
    pub(crate) ast: String,
    pub(crate) parent: String,
    pub(crate) dir: Option<Dir>,
}

/// `StateTransition`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct StateTransition {
    pub(crate) id: String,
    pub(crate) ast: String,
    pub(crate) from: String,
    pub(crate) to: String,
    pub(crate) label: String,
}

/// `StateNote`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct StateNote {
    pub(crate) ast: String,
    pub(crate) target: String,
    pub(crate) left: bool,
    pub(crate) text: String,
}

/// `StateClass` (its declarations; v12's text styles are not drawn).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct StateClass {
    pub(crate) id: String,
    pub(crate) styles: Vec<String>,
}

/// `StateLink`: `click <state> "url" "tooltip"`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct StateLink {
    pub(crate) id: String,
    pub(crate) url: String,
    pub(crate) tooltip: String,
}

/// `StateModel`.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct StateModel {
    pub(crate) direction: Dir,
    pub(crate) states: Vec<StateNode>,
    pub(crate) regions: Vec<StateRegion>,
    pub(crate) transitions: Vec<StateTransition>,
    pub(crate) notes: Vec<StateNote>,
    pub(crate) classes: Vec<StateClass>,
    pub(crate) links: Vec<StateLink>,
    pub(crate) title: Option<String>,
    pub(crate) acc_title: String,
    pub(crate) acc_descr: String,
    /// The embedded diagram blocks, in source order; each is a state too.
    pub(crate) embeds: Vec<EmbeddedBlock>,
}

#[cfg(test)]
mod tests {
    use crate::RenderOptions;

    #[test]
    fn hostile_sources_never_panic() {
        let long_note = format!("stateDiagram\nnote left of A\n{}", "x ".repeat(20_000));
        let deep = format!(
            "stateDiagram\n{}A\n{}",
            "state S {\n".repeat(300),
            "}\n".repeat(300)
        );
        let many = format!("stateDiagram\n{}", "A --> B\n".repeat(6000));
        let directions = format!("stateDiagram\n{}", "direction ".repeat(5000));
        let markers = format!("stateDiagram\nstate {}", "<<fork>>".repeat(3000));
        let sources = [
            "stateDiagram",
            "stateDiagram\n",
            "stateDiagram-v2\n[*]",
            "stateDiagram-v2\n[*] -->",
            "stateDiagram\nstate",
            "stateDiagram\nstate \"",
            "stateDiagram\nstate \"a\" as",
            "stateDiagram\nstate a {",
            "stateDiagram\n}",
            "stateDiagram\nstate a b {\n}",
            "stateDiagram\nnote",
            "stateDiagram\nnote left of",
            "stateDiagram\nnote left of A",
            "stateDiagram\nnote \"x\" as",
            "stateDiagram\nclassDef",
            "stateDiagram\nclassDef default fill:red",
            "stateDiagram\nclass",
            "stateDiagram\nstyle",
            "stateDiagram\nscale 3",
            "stateDiagram\naccDescr {",
            "stateDiagram\nclick",
            "stateDiagram\nclick A href",
            "stateDiagram\nA@{ view: collapsed }",
            "stateDiagram\nmermaid x {\n",
            "stateDiagram\nmermaid x[\"t\"] {\npie\n}\n",
            "stateDiagram\nstate X {\n--\n}",
            "stateDiagram\nstate X {\nA\n--\nB\n--\nC\n}\nX --> X",
            "stateDiagram\nstate X {\nX --> Y\n}",
            "stateDiagram\nA --> B : #amp; #59; #nope;",
            "stateDiagram\n%%{init: {}}%%\nA --> B %% c",
            "stateDiagram\ndirection",
            "stateDiagram\nstate f <<fork>>\nf --> g",
            "\u{feff}stateDiagram\n\u{2028}A",
            &long_note,
            &deep,
            &many,
            &directions,
            &markers,
        ];
        let options = RenderOptions::mermaid13();
        for src in sources {
            let _ = crate::render_with(src, &options);
        }
    }
}
