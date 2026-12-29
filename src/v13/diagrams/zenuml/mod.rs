//! ZenUML sequence diagrams.
//!
//! Ports `@mermaid-js/diagram-zenuml`: `src/model.ts` in [`model`], the lexer and the parser
//! (`src/parser/*.ts`) in [`lexer`] and [`parser`], `src/emoji.ts` in [`emoji`], the layout
//! (`src/layout/*.ts`) in [`layout`], the render (`src/render/**/*.ts`) in [`render`], the text
//! output (`src/ascii.ts`) with its layout in cells in [`ascii`](mod@ascii).

mod ascii;
mod emoji;
#[rustfmt::skip]
#[allow(clippy::all)]
mod generated;
mod layout;
mod lexer;
mod model;
mod parser;
mod render;

use crate::v13::core::config::Plugin;
use crate::v13::core::pipeline::{Limits, RenderContext};
use crate::v13::core::theme::DiagramTable;
use crate::Result;

pub(crate) use ascii::ascii;
pub(crate) use model::ZenumlModel;
pub(crate) use parser::parse;
pub(crate) use render::render;

/// The ZenUML theme table (`theme/table.ts`).
pub(crate) static THEME: &DiagramTable = &generated::ZENUML_THEME;

/// The config side of the plugin.
pub(crate) const PLUGIN: Plugin = Plugin {
    section: generated::ZENUML_SECTION,
    defaults: Some(generated::zenuml_config_defaults),
    layout: generated::ZENUML_LAYOUT,
};

/// The limits Mermaid checks while it lays the diagram out: a large diagram is laid out in the
/// context `ctx` gives.
pub(crate) fn check_limits<'a>(
    model: &ZenumlModel,
    limits: &Limits,
    ctx: impl FnOnce() -> RenderContext<'a>,
) -> Result<()> {
    layout::check_limits(model, limits, ctx)
}
