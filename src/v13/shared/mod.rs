//! The port of `@mermaid-js/shared`: what several diagram types share (root `<svg>`, common
//! parser values, layout boxes and graph pieces, node shapes, edge routes and markers, config
//! readers, the ellipsis and the palette-slot rules).

pub(crate) mod config;
pub(crate) mod layout;
pub(crate) mod parser;
pub(crate) mod shapes;
pub(crate) mod svg;
pub(crate) mod text;
pub(crate) mod theme;
