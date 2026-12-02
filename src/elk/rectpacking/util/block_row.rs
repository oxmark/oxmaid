//! `BlockRow`: a row of rectangles inside a block.

use super::{remove_item, BlockRowId, Packing};
use crate::elk::core::util::elk_util::translate_aligned;
use crate::elk::graph::{ElkGraph, ElkIndex};
use crate::elk::layered::p3order::abstract_barycenter_port_distributor::java_max;
use crate::elk::math::KVector;

/// `BlockRow`.
#[derive(Clone, Debug)]
pub(crate) struct BlockRow {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    node_node_spacing: f64,
    rects: Vec<ElkIndex>,
}

impl Packing {
    /// `new BlockRow(x, y, nodeNodeSpacing)`.
    pub fn new_block_row(&mut self, x: f64, y: f64, node_node_spacing: f64) -> BlockRowId {
        self.block_rows.push(BlockRow {
            x,
            y,
            width: 0.0,
            height: 0.0,
            node_node_spacing,
            rects: Vec::new(),
        });
        BlockRowId(self.block_rows.len() - 1)
    }

    /// `addRectangle(rect)`: places the rectangle at the end of the row.
    pub fn block_row_add_rectangle(&mut self, g: &mut ElkGraph, r: BlockRowId, rect: ElkIndex) {
        let row = &mut self[r];
        let node = &mut g.nodes[rect as usize];
        node.x = row.x
            + row.width
            + if row.rects.is_empty() {
                0.0
            } else {
                row.node_node_spacing
            };
        node.y = row.y;
        row.height = java_max(row.height, node.height);
        row.width += node.width
            + if row.rects.is_empty() {
                0.0
            } else {
                row.node_node_spacing
            };
        row.rects.push(rect);
    }

    /// `removeRectangle(rect, update)`.
    pub fn block_row_remove_rectangle(
        &mut self,
        g: &mut ElkGraph,
        r: BlockRowId,
        rect: ElkIndex,
        update: bool,
    ) {
        remove_item(&mut self[r].rects, &rect);
        if update {
            self.block_row_update_row(g, r);
        }
    }

    /// `updateRow()`: re-places the rectangles and recomputes the size.
    pub fn block_row_update_row(&mut self, g: &mut ElkGraph, r: BlockRowId) {
        let row = &mut self[r];
        let mut width = 0.0;
        let mut height = 0.0;
        for &rect in &row.rects {
            let node = &mut g.nodes[rect as usize];
            node.x = row.x + width;
            node.y = row.y;
            width += node.width + row.node_node_spacing;
            height = java_max(height, node.height + row.node_node_spacing);
        }
        row.width = width - row.node_node_spacing;
        row.height = height - row.node_node_spacing;
    }

    /// `expand(widthForRow, additionalHeightForRow, index)`: widens the
    /// rectangles to fill the row.
    pub fn block_row_expand(
        &mut self,
        g: &mut ElkGraph,
        r: BlockRowId,
        width_for_row: f64,
        additional_height_for_row: f64,
        index: usize,
    ) {
        let row = &mut self[r];
        let additional_width_for_rect = (width_for_row - row.width) / row.rects.len() as f64;
        row.height += additional_height_for_row;
        row.width = width_for_row;
        let height = row.height;
        for (i, rect) in row.rects.clone().into_iter().enumerate() {
            let node = &mut g.nodes[rect as usize];
            let old_width = node.width;
            let old_height = node.height;
            node.x += i as f64 * additional_width_for_rect;
            node.y += index as f64 * additional_height_for_row;
            node.width += additional_width_for_rect;
            node.height = height;
            let new_width = node.width;
            let new_height = node.height;
            translate_aligned(
                g,
                rect,
                KVector::new(new_width, new_height),
                KVector::new(old_width, old_height),
            );
        }
    }
}

impl BlockRow {
    pub fn get_y(&self) -> f64 {
        self.y
    }

    pub fn set_y(&mut self, y: f64) {
        self.y = y;
    }

    pub fn get_width(&self) -> f64 {
        self.width
    }

    pub fn get_height(&self) -> f64 {
        self.height
    }

    pub fn get_nodes(&self) -> &[ElkIndex] {
        &self.rects
    }

    pub fn get_x(&self) -> f64 {
        self.x
    }

    pub fn set_x(&mut self, x: f64) {
        self.x = x;
    }
}
