//! `SelfLoopEdge`: a self loop edge.

use crate::elk::layered::graph::{Arena, EdgeId};
use crate::elk::layered::props::EdgeLabelsInline;

/// `SelfLoopEdge`. Ports and the hyper loop are indices into the holder.
#[derive(Clone, Debug)]
pub(crate) struct SelfLoopEdge {
    pub l_edge: EdgeId,
    pub sl_hyper_loop: Option<usize>,
    pub sl_source: usize,
    pub sl_target: usize,
}

impl SelfLoopEdge {
    /// `isInline()`.
    pub fn is_inline(&self, a: &Arena) -> bool {
        a[self.l_edge]
            .labels
            .iter()
            .any(|&l| a[l].props.get::<EdgeLabelsInline>())
    }
}
