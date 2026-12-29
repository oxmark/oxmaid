//! Requirement diagrams.
//!
//! Ports `@mermaid-js/diagram-requirement`: `src/plugin.ts`, `src/model.ts` and `src/limits.ts`
//! here, the lexer (`src/parser/{lexer,tokens}.ts` on the shared state lexer) in [`lexer`], the
//! parser and the model builder (`src/parser/{parser,builder,boxes,ids,markdown,syntax}.ts`) in
//! [`parser`], the layout (`src/layout/{prepare,metrics,curve,layout}.ts`) in [`layout`] and the
//! render (`src/render/{render,markers}.ts`) in [`render`]. SVG only.

mod ascii;
#[rustfmt::skip]
#[allow(clippy::all)]
mod generated;
mod layout;
mod lexer;
mod parser;
mod render;

use crate::v13::core::config::Plugin;
use crate::v13::core::layout::types::Dir;
use crate::v13::core::theme::DiagramTable;

pub(crate) use ascii::ascii;
pub(crate) use parser::parse;
pub(crate) use render::render;

/// The config side of the plugin.
pub(crate) const PLUGIN: Plugin = Plugin {
    section: generated::REQUIREMENT_SECTION,
    defaults: Some(generated::requirement_config_defaults),
    layout: generated::REQUIREMENT_LAYOUT,
};

/// `theme`: the requirement diagram's theme table.
pub(crate) static THEME: &DiagramTable = &generated::REQUIREMENT_THEME;

/// A drawn text of a box that may be a markdown string (`MarkdownField`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MarkdownField {
    Name,
    RequirementId,
    Text,
    Type,
    DocRef,
}

/// What requirements and elements share (`RequirementBox`), with the requirement's or the
/// element's own fields.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct BoxDef {
    pub ast: String,
    pub name: String,
    pub classes: Vec<String>,
    pub styles: Vec<String>,
    pub slot: usize,
    pub markdown: Vec<MarkdownField>,
    pub fields: Fields,
}

/// A requirement's or an element's fields.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Fields {
    Requirement {
        kind: &'static str,
        requirement_id: String,
        text: String,
        risk: &'static str,
        verify_method: &'static str,
    },
    Element {
        ty: String,
        doc_ref: String,
    },
}

/// `Relation`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Relation {
    pub ast: String,
    pub kind: &'static str,
    pub src: String,
    pub dst: String,
    pub from: Option<String>,
    pub to: Option<String>,
}

/// `RequirementModel`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RequirementModel {
    pub requirements: Vec<BoxDef>,
    pub elements: Vec<BoxDef>,
    pub relations: Vec<Relation>,
    pub direction: Dir,
    pub acc_title: String,
    pub acc_descr: String,
    pub title: Option<String>,
}
