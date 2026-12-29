//! What the diagrams' text renderers share: `packages/shared/src/ascii`, without the styled
//! runs and the warnings about what text drops, which oxmaid does not return.

pub(crate) mod chart;
pub(crate) mod diagram;
pub(crate) mod embed;
pub(crate) mod graph;
pub(crate) mod outline;
pub(crate) mod sequence;
pub(crate) mod title;

pub(crate) use diagram::*;
pub(crate) use embed::*;
pub(crate) use graph::*;
pub(crate) use title::*;
