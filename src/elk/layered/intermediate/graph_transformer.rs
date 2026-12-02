//! `GraphTransformer`: rotates or mirrors the graph so that the layered
//! phases always see a left-to-right layout, and back.

use crate::elk::layered::graph::{Arena, GraphId};

/// The transformer's direction (`GraphTransformer.Mode`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mode {
    ToInternalLtr,
    ToInputDirection,
}

/// `GraphTransformer.process`.
pub(crate) fn process(_a: &mut Arena, _g: GraphId, mode: Mode) {
    todo!("GraphTransformer {mode:?}")
}
