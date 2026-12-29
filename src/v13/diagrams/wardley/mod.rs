//! Wardley maps.
//!
//! Ports `@mermaid-js/diagram-wardley`: `src/model.ts`, `src/plugin.ts` and `src/config.ts`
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

/// The wardley theme table (`theme/table.ts`).
pub(crate) static THEME: &DiagramTable = &generated::WARDLEY_THEME;

/// The config side of the plugin.
pub(crate) const PLUGIN: Plugin = Plugin {
    section: generated::WARDLEY_SECTION,
    defaults: Some(generated::wardley_config_defaults),
    layout: generated::WARDLEY_LAYOUT,
};

/// `WardleyLabel`: a text as drawn, and whether it is markdown.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Label {
    pub text: String,
    pub markdown: bool,
}

impl Label {
    pub(crate) fn plain(text: impl Into<String>) -> Label {
        Label {
            text: text.into(),
            markdown: false,
        }
    }
}

/// `WardleyStrategy`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Strategy {
    Build,
    Buy,
    Outsource,
    Market,
}

impl Strategy {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Strategy::Build => "build",
            Strategy::Buy => "buy",
            Strategy::Outsource => "outsource",
            Strategy::Market => "market",
        }
    }
}

/// `WardleyFlow`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Flow {
    Forward,
    Backward,
    Bidirectional,
}

/// `WardleyNodeClass`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NodeClass {
    Anchor,
    Component,
    PipelineComponent,
}

impl NodeClass {
    pub(crate) fn name(self) -> &'static str {
        match self {
            NodeClass::Anchor => "anchor",
            NodeClass::Component => "component",
            NodeClass::PipelineComponent => "pipeline-component",
        }
    }
}

/// `WardleyNode`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Node {
    pub id: String,
    pub label: String,
    pub drawn: Label,
    pub x: f64,
    pub y: f64,
    pub class: NodeClass,
    pub label_offset_x: Option<f64>,
    pub label_offset_y: Option<f64>,
    pub inertia: bool,
    pub strategy: Option<Strategy>,
    pub in_pipeline: bool,
    pub is_pipeline_parent: bool,
    pub ast: String,
}

/// `WardleyLink`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Link {
    pub source: String,
    pub target: String,
    pub dashed: bool,
    pub drawn: Option<Label>,
    pub flow: Option<Flow>,
    pub ast: String,
}

/// `WardleyTrend`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Trend {
    pub node: String,
    pub target_x: f64,
    pub target_y: f64,
    pub ast: String,
}

/// `WardleyPipeline`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Pipeline {
    pub node: String,
    pub components: Vec<String>,
    pub ast: String,
}

/// A note, an annotation or an accelerator: a text at a place.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Placed {
    pub name: String,
    pub drawn: Label,
    pub x: f64,
    pub y: f64,
    pub ast: String,
    /// An annotation's number.
    pub number: f64,
}

/// `WardleyEvolution`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Evolution {
    pub stages: Vec<String>,
    pub drawn: Vec<Label>,
    pub boundaries: Vec<f64>,
    pub ast: String,
}

/// `WardleyModel`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct WardleyModel {
    pub nodes: Vec<Node>,
    pub links: Vec<Link>,
    pub trends: Vec<Trend>,
    pub pipelines: Vec<Pipeline>,
    pub notes: Vec<Placed>,
    pub annotations: Vec<Placed>,
    pub annotations_box: Option<(f64, f64, String)>,
    pub accelerators: Vec<Placed>,
    pub deaccelerators: Vec<Placed>,
    pub evolution: Option<Evolution>,
    pub size: Option<(f64, f64)>,
    pub drawn_title: Option<Label>,
    pub title_ast: Option<String>,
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
        for src in [
            "wardley",
            "wardley-beta\nsize [0, 0]",
            "wardley-beta\nanchor A [2.0, 0.5]",
            "wardley-beta\ncomponent A [0.5, 0.5]\npipeline A {\n}",
            "wardley-beta\ncomponent A [0.5, 0.5]\npipeline A {\ncomponent B [0.2]\n",
            "wardley-beta\ncomponent A [0.5, 0.5] label [-1, -2] (market) inertia\nA -> A\nA +'x'<> B; lbl\nevolve A 0.9\nevolve B 0.9",
            "wardley-beta\nevolution a@0.5 -> b@2.0/c\nannotations [0.1, 0.1]\nannotation 1, [0.2, 0.2] \"\"\nnote \"`**x**`\" [0.3, 0.3]",
            "wardley-beta\naccelerator X [0.5, 0.5]\ndeaccelerator Y [0.5, 0.5]\n\"😀\" -> 'q'",
            "---\nconfig:\n  wardley-beta:\n    padding: 1e9\n    nodeRadius: 0\n    showGrid: 1\n---\nwardley\ncomponent A [0.0, 0.0]",
        ] {
            let _ = crate::render_with(src, &options);
        }
    }
}
