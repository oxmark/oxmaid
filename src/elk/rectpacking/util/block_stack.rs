//! `BlockStack`: blocks stacked on top of each other in a row.

use super::{BlockId, Packing, StackId};
use crate::elk::graph::ElkGraph;
use crate::elk::layered::p3order::abstract_barycenter_port_distributor::java_max;

/// `BlockStack`.
#[derive(Clone, Debug)]
pub(crate) struct BlockStack {
    blocks: Vec<BlockId>,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    node_node_spacing: f64,
}

impl Packing {
    /// `new BlockStack(x, y, nodeNodeSpacing)`.
    pub fn new_block_stack(&mut self, x: f64, y: f64, node_node_spacing: f64) -> StackId {
        self.stacks.push(BlockStack {
            blocks: Vec::new(),
            x,
            y,
            width: 0.0,
            height: 0.0,
            node_node_spacing,
        });
        StackId(self.stacks.len() - 1)
    }

    /// `addBlock(block)`.
    pub fn stack_add_block(&mut self, s: StackId, b: BlockId) {
        self[b].set_stack(s);
        let (bw, bh) = (self[b].get_width(), self[b].get_height());
        let stack = &mut self[s];
        stack.width = java_max(stack.width, bw);
        stack.height += bh
            + if stack.blocks.is_empty() {
                0.0
            } else {
                stack.node_node_spacing
            };
        stack.blocks.push(b);
    }

    /// `updateDimension()`: recomputes the size from the blocks.
    pub fn stack_update_dimension(&mut self, s: StackId) {
        let mut height = 0.0;
        let mut width = 0.0;
        for (index, &b) in self[s].blocks.iter().enumerate() {
            width = java_max(width, self[b].get_width());
            height += self[b].get_height()
                + if index > 0 {
                    self[s].node_node_spacing
                } else {
                    0.0
                };
        }
        self[s].height = height;
        self[s].width = width;
    }

    /// `setLocation(x, y)`: moves the stack with its blocks.
    pub fn stack_set_location(&mut self, g: &mut ElkGraph, s: StackId, x: f64, y: f64) {
        let x_diff = x - self[s].x;
        let y_diff = y - self[s].y;
        for b in self[s].blocks.clone() {
            let (bx, by) = (self[b].get_x(), self[b].get_y());
            self.block_set_location(g, b, bx + x_diff, by + y_diff);
        }
        self[s].x = x;
        self[s].y = y;
    }

    /// `getWidthForFixedHeight(height)`: the smallest width at which the
    /// blocks fit in the height.
    pub fn stack_get_width_for_fixed_height(
        &mut self,
        g: &mut ElkGraph,
        s: StackId,
        height: f64,
    ) -> f64 {
        // One element special case.
        if self[s].blocks.len() == 1 {
            let b = self[s].blocks[0];
            return self.block_get_width_for_target_height(g, b, height);
        }
        // Try some kind of binary search between the widest block length and the minWidth.
        let min_width = self.stack_get_minimum_width(s);
        let mut upper_bound = self[s].width;
        let mut lower_bound = min_width;
        let mut viable_width = self[s].width;
        let mut new_width = (upper_bound - lower_bound) / 2.0 + lower_bound;
        while lower_bound + 1.0 < upper_bound {
            let mut total_height = 0.0;
            for b in self[s].blocks.clone() {
                total_height += self.block_get_height_for_target_width(g, b, new_width);
            }
            if total_height < height {
                viable_width = new_width;
                upper_bound = new_width;
            } else {
                lower_bound = new_width;
            }
            new_width = (upper_bound - lower_bound) / 2.0 + lower_bound;
        }
        viable_width
    }

    /// `placeRectsIn(targetWidth)`: places the blocks below each other in the
    /// width.
    pub fn stack_place_rects_in(&mut self, g: &mut ElkGraph, s: StackId, target_width: f64) {
        let mut current_y = self[s].y;
        let mut current_height = 0.0;
        let mut current_width = 0.0;
        let x = self[s].x;
        let spacing = self[s].node_node_spacing;
        for b in self[s].blocks.clone() {
            self.block_set_location(g, b, x, current_y);
            self.block_place_rects_in(g, b, target_width);
            current_width = java_max(current_width, self[b].get_width());
            current_y += self[b].get_height() + spacing;
            current_height = current_y;
        }
        self[s].width = current_width;
        self[s].height = current_height;
    }

    /// `expand(additionalWidth, additionalHeight)`.
    pub fn stack_expand(
        &mut self,
        g: &mut ElkGraph,
        s: StackId,
        additional_width: f64,
        additional_height: f64,
    ) {
        let additional_height_per_block = additional_height / self[s].blocks.len() as f64;
        let stack_width = self[s].width;
        for (index, b) in self[s].blocks.clone().into_iter().enumerate() {
            let (bx, by) = (self[b].get_x(), self[b].get_y());
            self.block_set_location(g, b, bx, by + index as f64 * additional_height_per_block);
            let bw = self[b].get_width();
            self.block_expand(
                g,
                b,
                stack_width - bw + additional_width,
                additional_height_per_block,
            );
        }
    }

    /// `getMinimumWidth()`.
    fn stack_get_minimum_width(&self, s: StackId) -> f64 {
        let mut min_width = 0.0;
        for &b in &self[s].blocks {
            min_width = java_max(min_width, self[b].get_min_width());
        }
        min_width
    }
}

impl BlockStack {
    pub fn get_blocks(&self) -> &[BlockId] {
        &self.blocks
    }

    pub fn get_x(&self) -> f64 {
        self.x
    }

    pub fn get_y(&self) -> f64 {
        self.y
    }

    pub fn get_width(&self) -> f64 {
        self.width
    }

    pub fn set_width(&mut self, width: f64) {
        self.width = width;
    }

    pub fn get_height(&self) -> f64 {
        self.height
    }

    pub fn set_height(&mut self, height: f64) {
        self.height = height;
    }
}
