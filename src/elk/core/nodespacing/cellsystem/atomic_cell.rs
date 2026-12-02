//! `AtomicCell`: a cell without children, with a minimum content area size.

use super::cell::{CellId, CellKind, CellSystem};
use crate::elk::math::KVector;

/// `AtomicCell`.
#[derive(Clone, Debug, Default)]
pub(crate) struct AtomicCell {
    pub minimum_content_area_size: KVector,
}

impl CellSystem {
    /// `new AtomicCell()`.
    pub fn new_atomic_cell(&mut self) -> CellId {
        self.add(CellKind::Atomic(AtomicCell::default()))
    }

    /// `AtomicCell.setMinimumContentAreaSize(size, includesPadding)`.
    pub fn set_minimum_content_area_size(
        &mut self,
        c: CellId,
        size: KVector,
        includes_padding: bool,
    ) {
        let padding = self[c].padding;
        let cell = self.atomic_mut(c);
        if includes_padding {
            cell.minimum_content_area_size.x = size.x - padding.left - padding.right;
            cell.minimum_content_area_size.y = size.y - padding.top - padding.bottom;
        } else {
            cell.minimum_content_area_size = size;
        }
    }
}
