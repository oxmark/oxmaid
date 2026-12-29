//! The port of `@mermaid-js/core`: what every diagram type is drawn with.
//!
//! - [`preprocess`]: front matter and directives;
//! - [`config`]: the resolved config of a render;
//! - [`theme`]: built-in themes, `themeVariables`, the root style's CSS variables;
//! - [`text`]: the table measurer, label reading, wrapping and layout;
//! - [`surrogates`]: the lone surrogates a JavaScript string may hold;
//! - [`svg`]: the SVG writer, number formatting, escaping, style checks, paths;
//! - [`embed`]: embedded diagram blocks;
//! - [`pipeline`]: the render context, limits and errors.
//!
//! - [`layout`]: the graph layout engines (layered, tree, compass, line hops).

pub(crate) mod ascii;
pub(crate) mod config;
pub(crate) mod embed;
pub(crate) mod layout;
pub(crate) mod parser_kit;
pub(crate) mod pipeline;
pub(crate) mod preprocess;
pub(crate) mod surrogates;
pub(crate) mod svg;
pub(crate) mod text;
pub(crate) mod theme;
