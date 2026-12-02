//! `RectRow`: a row of the drawing, made of blocks grouped in stacks.

use super::{remove_item, BlockId, Packing, RowId, StackId};
use crate::elk::graph::ElkGraph;
use crate::elk::layered::p3order::abstract_barycenter_port_distributor::java_max;

/// `RectRow`.
#[derive(Clone, Debug)]
pub(crate) struct RectRow {
    /// Height of row, given by the highest stack.
    height: f64,
    /// Sum of this row's stack's widths.
    width: f64,
    y: f64,
    /// Spacing between two nodes (used for block and stack spacing).
    node_node_spacing: f64,
    /// This row's blocks.
    children: Vec<BlockId>,
    stacks: Vec<StackId>,
    potential_additional_width_to_get_last_block: f64,
}

impl Packing {
    /// `new RectRow(y, nodeNodeSpacing)`.
    pub fn new_rect_row(&mut self, y: f64, node_node_spacing: f64) -> RowId {
        self.rows.push(RectRow {
            height: 0.0,
            width: 0.0,
            y,
            node_node_spacing,
            children: Vec::new(),
            stacks: Vec::new(),
            potential_additional_width_to_get_last_block: 0.0,
        });
        RowId(self.rows.len() - 1)
    }

    /// `notifyAboutNodeChange()`: recomputes width and height from the blocks.
    pub fn rect_row_notify_about_node_change(&mut self, r: RowId) {
        let mut total_stack_width = 0.0;
        let mut new_max_height = f64::NEG_INFINITY;
        for (index, &child) in self[r].children.iter().enumerate() {
            total_stack_width += self[child].get_width()
                + if index > 0 {
                    self[r].node_node_spacing
                } else {
                    0.0
                };
            new_max_height = java_max(new_max_height, self[child].get_height());
        }
        self[r].width = total_stack_width;
        self[r].height = new_max_height;
    }

    /// `expand(width, additionalHeight)`: spreads the stacks over the width
    /// and the additional height.
    pub fn rect_row_expand(
        &mut self,
        g: &mut ElkGraph,
        r: RowId,
        width: f64,
        additional_height: f64,
    ) {
        let additional_width = width - self[r].width;
        let additional_width_per_stack = additional_width / self[r].stacks.len() as f64;
        for (index, stack) in self[r].stacks.clone().into_iter().enumerate() {
            let additional_height_for_stack =
                self[r].get_height() - self[stack].get_height() + additional_height;
            let (sx, sy) = (self[stack].get_x(), self[stack].get_y());
            self.stack_set_location(g, stack, sx + index as f64 * additional_width_per_stack, sy);
            self.stack_expand(
                g,
                stack,
                additional_width_per_stack,
                additional_height_for_stack,
            );
        }
    }

    /// `calculateBlockStacks()`.
    pub fn rect_row_calculate_block_stacks(&mut self, r: RowId) {
        let mut current_x = -1.0;
        for block in self[r].children.clone() {
            if self[block].get_x() != current_x {
                let (y, spacing) = (self[r].y, self[r].node_node_spacing);
                let bx = self[block].get_x();
                let s = self.new_block_stack(bx, y, spacing);
                self[r].stacks.push(s);
                self.stack_add_block(s, block);
                current_x = bx;
            } else {
                let s = *self[r].stacks.last().expect("stack");
                self.stack_add_block(s, block);
            }
        }
    }

    /// `addBlock(block)`.
    pub fn rect_row_add_block(&mut self, r: RowId, b: BlockId) {
        let (bw, bh) = (self[b].get_width(), self[b].get_height());
        let row = &mut self[r];
        row.height = java_max(row.height, bh);
        row.width += bw
            + if row.children.is_empty() {
                0.0
            } else {
                row.node_node_spacing
            };
        row.children.push(b);
    }

    /// `removeBlock(block)`.
    pub fn rect_row_remove_block(&mut self, r: RowId, b: BlockId) {
        let bw = self[b].get_width();
        remove_item(&mut self[r].children, &b);
        let row = &mut self[r];
        row.width -= bw
            + if row.children.is_empty() {
                0.0
            } else {
                row.node_node_spacing
            };
        // Double.MIN_VALUE
        let mut new_max_height = f64::from_bits(1);
        for &child in &self[r].children {
            new_max_height = java_max(new_max_height, self[child].get_height());
        }
        self[r].height = new_max_height;
    }

    /// `setY(y)`: moves the row with its stacks.
    pub fn rect_row_set_y(&mut self, g: &mut ElkGraph, r: RowId, y: f64) {
        let y_change = y - self[r].y;
        for stack in self[r].stacks.clone() {
            let (sx, sy) = (self[stack].get_x(), self[stack].get_y());
            self.stack_set_location(g, stack, sx, sy + y_change);
        }
        self[r].y = y;
    }
}

impl RectRow {
    pub fn get_first_block(&self) -> BlockId {
        self.children[0]
    }

    pub fn get_last_block(&self) -> BlockId {
        *self.children.last().expect("block")
    }

    pub fn get_number_of_assigned_blocks(&self) -> usize {
        self.children.len()
    }

    pub fn get_height(&self) -> f64 {
        self.height
    }

    pub fn set_height(&mut self, height: f64) {
        self.height = height;
    }

    pub fn get_width(&self) -> f64 {
        self.width
    }

    pub fn set_width(&mut self, width: f64) {
        self.width = width;
    }

    pub fn get_y(&self) -> f64 {
        self.y
    }

    pub fn get_children(&self) -> &[BlockId] {
        &self.children
    }

    pub fn get_stacks(&self) -> &[StackId] {
        &self.stacks
    }

    /// `getStacks().add(stack)`.
    pub fn add_stack(&mut self, stack: StackId) {
        self.stacks.push(stack);
    }

    pub fn get_potential_additional_width_to_get_last_block(&self) -> f64 {
        self.potential_additional_width_to_get_last_block
    }

    pub fn set_potential_additional_width_to_get_last_block(&mut self, v: f64) {
        self.potential_additional_width_to_get_last_block = v;
    }

    /// `resetStacks()`.
    pub fn reset_stacks(&mut self) {
        self.stacks = Vec::new();
    }
}
