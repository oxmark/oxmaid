//! `shared/src/svg`: the root document, edge routes and markers, edge labels, node paint and
//! icons.

pub(crate) mod arrowheads;
pub(crate) mod document;
pub(crate) mod graph;
pub(crate) mod icons;
pub(crate) mod node_paint;
pub(crate) mod route;
pub(crate) mod unknown_icon;

#[cfg(test)]
mod tests;
