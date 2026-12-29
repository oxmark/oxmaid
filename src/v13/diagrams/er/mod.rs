//! Entity relationship diagrams.
//!
//! Ports `@mermaid-js/diagram-er`: `src/plugin.ts` and the model of `src/parser/model.ts` here,
//! the lexer (`src/parser/{lexer,view,tokens}.ts`) in [`lexer`], the parser and the model
//! builder (`src/parser/{parser,model}.ts`) in [`parser`], the layout
//! (`src/layout/{prepare,ends,size-keys,name-wrap,layout}.ts`) in [`layout`] and the render
//! (`src/render/{render,edges}.ts`) in [`render`]. SVG only.

mod ascii;
#[rustfmt::skip]
#[allow(clippy::all)]
mod generated;
mod layout;
mod lexer;
mod parser;
mod render;

use crate::v13::core::config::Plugin;
use crate::v13::core::theme::DiagramTable;

pub(crate) use ascii::ascii;
pub(crate) use parser::parse;
pub(crate) use render::render;

/// The config side of the plugin.
pub(crate) const PLUGIN: Plugin = Plugin {
    section: generated::ER_SECTION,
    defaults: Some(generated::er_config_defaults),
    layout: generated::ER_LAYOUT,
};

/// `theme`: ER's theme table.
pub(crate) static THEME: &DiagramTable = &generated::ER_THEME;

/// `ErCardinality`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Cardinality {
    ZeroOrOne,
    ZeroOrMore,
    OneOrMore,
    OnlyOne,
    MdParent,
}

impl Cardinality {
    fn is_zero(self) -> bool {
        matches!(self, Cardinality::ZeroOrOne | Cardinality::ZeroOrMore)
    }
}

/// `ErDirection`.
pub(crate) use crate::v13::core::layout::types::Dir;

/// `ErAttribute`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Attribute {
    pub id: String,
    pub ty: String,
    pub name: String,
    pub keys: Vec<String>,
    pub comment: String,
    pub comment_markdown: bool,
}

/// `ErEntity`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Entity {
    pub id: String,
    pub name: String,
    pub name_markdown: bool,
    pub alias: String,
    pub alias_markdown: bool,
    pub attributes: Vec<Attribute>,
    pub classes: Vec<String>,
    pub styles: Vec<String>,
}

/// `ErEnd`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct End {
    pub name: String,
    pub cardinality: Cardinality,
}

/// `ErRelationship`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Relationship {
    pub id: String,
    pub from: End,
    pub to: End,
    pub identifying: bool,
    pub label: String,
    pub label_markdown: bool,
}

/// `ErSubgraph`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Subgraph {
    pub id: String,
    pub name: String,
    pub title: String,
    pub title_markdown: bool,
    pub members: Vec<String>,
    pub direction: Option<Dir>,
    pub classes: Vec<String>,
    pub styles: Vec<String>,
}

/// `ErClass`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Class {
    pub name: String,
    pub styles: Vec<String>,
}

/// `ErModel`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ErModel {
    pub direction: Dir,
    pub entities: Vec<Entity>,
    pub relationships: Vec<Relationship>,
    pub subgraphs: Vec<Subgraph>,
    pub classes: Vec<Class>,
    pub title: Option<String>,
    pub acc_title: String,
    pub acc_descr: String,
}
