//! `Block`: rectangles of similar height packed in rows inside a row of the
//! drawing.

use super::{remove_item, BlockId, BlockRowId, Packing, RowId, StackId};
use crate::elk::graph::{ElkGraph, ElkIndex};
use crate::elk::layered::p3order::abstract_barycenter_port_distributor::{java_max, java_min};
use crate::elk::math::ElkRectangle;

/// `Block`.
#[derive(Clone, Debug)]
pub(crate) struct Block {
    smallest_rect_width: f64,
    /// Minimal width + spacing. All rectangles are in one column.
    min_width: f64,
    /// Current width + spacing.
    width: f64,
    /// Minimal height + spacing. All rectangles are in one row.
    min_height: f64,
    /// Smallest rect height + spacing.
    smallest_rect_height: f64,
    average_height: f64,
    /// Maximum height + spacing. All rectangles are in one column.
    max_height: f64,
    /// Current height + spacing.
    height: f64,
    /// Rectangles contained in this block.
    children: Vec<ElkIndex>,
    /// The rectangles in children assigned to rows.
    rows: Vec<BlockRowId>,
    x: f64,
    y: f64,
    /// The row this block is assigned to.
    parent_row: RowId,
    /// The stack the block belongs to.
    stack: Option<StackId>,
    node_node_spacing: f64,
    /// Whether the current block has a fixed position and size.
    fixed: bool,
    /// Whether the current block has a fixed position.
    position_fixed: bool,
}

impl Packing {
    /// `new Block(xCoord, yCoord, parentRow, nodeNodeSpacing)`.
    pub fn new_block(
        &mut self,
        x_coord: f64,
        y_coord: f64,
        parent_row: RowId,
        node_node_spacing: f64,
    ) -> BlockId {
        self.blocks.push(Block {
            smallest_rect_width: f64::INFINITY,
            min_width: 0.0,
            width: 0.0,
            min_height: 0.0,
            smallest_rect_height: f64::INFINITY,
            average_height: 0.0,
            max_height: 0.0,
            height: 0.0,
            children: Vec::new(),
            rows: Vec::new(),
            x: x_coord,
            y: y_coord,
            parent_row,
            stack: None,
            node_node_spacing,
            fixed: false,
            position_fixed: false,
        });
        BlockId(self.blocks.len() - 1)
    }

    /// `addChild(rect)`: adds the rectangle to the last row of the block.
    pub fn block_add_child(&mut self, g: &mut ElkGraph, b: BlockId, rect: ElkIndex) {
        if self[b].rows.is_empty() {
            let (x, y, spacing) = (self[b].x, self[b].y, self[b].node_node_spacing);
            let r = self.new_block_row(x, y, spacing);
            self[b].rows.push(r);
        }
        self[b].children.push(rect);
        let last = *self[b].rows.last().expect("block row");
        self.block_row_add_rectangle(g, last, rect);
        self.block_adjust_size_add(g, b, rect);
    }

    /// `addChildInNewRow(rect)`.
    pub fn block_add_child_in_new_row(&mut self, g: &mut ElkGraph, b: BlockId, rect: ElkIndex) {
        self[b].children.push(rect);
        let last_row = self.block_get_last_row(b);
        let y = self[last_row].get_y() + self[last_row].get_height() + self[b].node_node_spacing;
        let (x, spacing) = (self[b].x, self[b].node_node_spacing);
        let r = self.new_block_row(x, y, spacing);
        self[b].rows.push(r);
        let last = self.block_get_last_row(b);
        self.block_row_add_rectangle(g, last, rect);
        self.block_adjust_size_add(g, b, rect);
    }

    /// `removeChild(rect)`.
    pub fn block_remove_child(&mut self, g: &mut ElkGraph, b: BlockId, rect: ElkIndex) {
        remove_item(&mut self[b].children, &rect);
        for row in self[b].rows.clone() {
            if self[row].get_nodes().contains(&rect) {
                self.block_row_remove_rectangle(g, row, rect, true);
                if self[row].get_nodes().is_empty() {
                    remove_item(&mut self[b].rows, &row);
                }
                break;
            }
        }
        self.block_adjust_size_after_remove(g, b);
    }

    /// `setLocation(xCoord, yCoord)`: moves the block with its children.
    pub fn block_set_location(&mut self, g: &mut ElkGraph, b: BlockId, x_coord: f64, y_coord: f64) {
        let (x, y) = (self[b].x, self[b].y);
        self.block_adjust_childrens_x_and_y(g, b, x_coord - x, y_coord - y);
        for row in self[b].rows.clone() {
            let r = &mut self[row];
            r.set_x(r.get_x() + x_coord - x);
            r.set_y(r.get_y() + y_coord - y);
        }
        self[b].x = x_coord;
        self[b].y = y_coord;
    }

    /// `adjustChildrensXandY(xChange, yChange)`.
    fn block_adjust_childrens_x_and_y(
        &self,
        g: &mut ElkGraph,
        b: BlockId,
        x_change: f64,
        y_change: f64,
    ) {
        for &rect in &self[b].children {
            let node = &mut g.nodes[rect as usize];
            node.x += x_change;
            node.y += y_change;
        }
    }

    /// `adjustSizeAdd(rect)`: updates the block's size after adding `rect`.
    fn block_adjust_size_add(&mut self, g: &ElkGraph, b: BlockId, rect: ElkIndex) {
        let last_row = self.block_get_last_row(b);
        let width_of_last_row = self[last_row].get_width();
        let (rw, rh) = (g.nodes[rect as usize].width, g.nodes[rect as usize].height);
        let block = &mut self[b];
        let first = block.children.len() == 1;
        let spacing = block.node_node_spacing;
        block.smallest_rect_width = java_min(block.smallest_rect_width, rw);
        block.width = java_max(block.width, width_of_last_row);
        block.min_width = java_max(block.min_width, rw + if first { 0.0 } else { spacing });
        block.smallest_rect_height = java_min(block.smallest_rect_height, rh);
        block.max_height += rh + if first { 0.0 } else { spacing };
        block.min_height = java_max(block.min_height, rh);
        let rows = block.rows.clone();
        let mut total_height = if !rows.is_empty() {
            (rows.len() - 1) as f64 * spacing
        } else {
            0.0
        };
        for r in rows {
            total_height += self[r].get_height();
        }
        let block = &mut self[b];
        block.height = total_height;
        let n = block.children.len() as f64;
        block.average_height = block.max_height / n - spacing * ((n - 1.0) / n);
        let parent_row = block.parent_row;
        self.rect_row_notify_about_node_change(parent_row);
    }

    /// `getWidthForTargetHeight(height)`: the smallest width in which the
    /// rectangles fit without exceeding the height.
    pub fn block_get_width_for_target_height(
        &mut self,
        g: &mut ElkGraph,
        b: BlockId,
        height: f64,
    ) -> f64 {
        // Check whether the block would just fit if all rectangles are drawn below each other.
        if self[b].max_height <= height {
            return self[b].min_width;
        }
        // Check if the minimal width of the block is enough.
        let min_width = self[b].min_width;
        if self.block_place_rects_in_wh(g, b, min_width, height, false) {
            return self[b].min_width;
        }
        // Binary search between minWidth and width.
        let mut upper_bound = self[b].width;
        let mut lower_bound = self[b].min_width;
        let mut viable_width = self[b].width;
        let mut new_width = (upper_bound - lower_bound) / 2.0 + lower_bound;
        while lower_bound + 1.0 < upper_bound {
            if self.block_place_rects_in_wh(g, b, new_width, height, false) {
                viable_width = new_width;
                upper_bound = new_width;
            } else {
                lower_bound = new_width;
            }
            new_width = (upper_bound - lower_bound) / 2.0 + lower_bound;
        }
        viable_width
    }

    /// `getHeightForTargetWidth(width)`: the block's height if placed in
    /// that width.
    pub fn block_get_height_for_target_width(
        &mut self,
        g: &mut ElkGraph,
        b: BlockId,
        width: f64,
    ) -> f64 {
        self.block_place_rects_in_bounds(g, b, width, false).height
    }

    /// `placeRectsIn(width, placeRects)`: the bounds of the block if its
    /// rectangles are placed in the width; places them if asked.
    fn block_place_rects_in_bounds(
        &mut self,
        g: &mut ElkGraph,
        b: BlockId,
        width: f64,
        place_rects: bool,
    ) -> ElkRectangle {
        let spacing = self[b].node_node_spacing;
        let (bx, by) = (self[b].x, self[b].y);
        // Next x coordinate at which a rect shall be placed in a blockrow
        let mut current_x = 0.0;
        // Next y coordinate at which a rect shall be placed in a blockrow
        let mut current_y = by;
        let mut current_width: f64 = 0.0;
        let mut current_height = 0.0;
        let mut max_height_in_row: f64 = 0.0;
        let mut width_in_row = 0.0;
        let mut row = 0;
        if place_rects {
            self[b].rows.clear();
            let r = self.new_block_row(bx, by, spacing);
            self[b].rows.push(r);
        }
        // Current index in row.
        let mut index = 0;
        for rect in self[b].children.clone() {
            let (rw, rh) = (g.nodes[rect as usize].width, g.nodes[rect as usize].height);
            if current_x + rw + if index > 0 { spacing } else { 0.0 } > width
                && max_height_in_row > 0.0
            {
                // Case new row
                current_x = 0.0;
                current_y += max_height_in_row + spacing;
                current_width = java_max(current_width, width_in_row);
                current_height += max_height_in_row + spacing;
                max_height_in_row = 0.0;
                width_in_row = 0.0;
                if place_rects {
                    row += 1;
                    let r = self.new_block_row(bx, current_y, spacing);
                    self[b].rows.push(r);
                }
                // Reset current index in row
                index = 0;
            }
            width_in_row += rw + if index > 0 { spacing } else { 0.0 };
            max_height_in_row = java_max(max_height_in_row, rh);
            if place_rects {
                let r = self[b].rows[row];
                self.block_row_add_rectangle(g, r, rect);
            }
            current_x += rw + if index > 0 { spacing } else { 0.0 };
            index += 1;
        }
        current_width = java_max(current_width, width_in_row);
        current_height += max_height_in_row;
        if place_rects {
            self[b].width = current_width;
            self[b].height = current_height;
            let parent_row = self[b].parent_row;
            self.rect_row_notify_about_node_change(parent_row);
        }
        ElkRectangle::new(bx, by, current_width, current_height)
    }

    /// `placeRectsIn(width, height, placeRects)`: whether the rectangles fit
    /// in the width and height.
    fn block_place_rects_in_wh(
        &mut self,
        g: &mut ElkGraph,
        b: BlockId,
        width: f64,
        height: f64,
        place_rects: bool,
    ) -> bool {
        let bounds = self.block_place_rects_in_bounds(g, b, width, place_rects);
        bounds.width <= width && bounds.height <= height
    }

    /// `placeRectsIn(width)`: places the rectangles in the width; returns
    /// whether the size changed.
    pub fn block_place_rects_in(&mut self, g: &mut ElkGraph, b: BlockId, width: f64) -> bool {
        let old_width = self[b].width;
        let old_height = self[b].height;
        let bounds = self.block_place_rects_in_bounds(g, b, width, true);
        bounds.width != old_width || bounds.height != old_height
    }

    /// `adjustSizeAfterRemove()`: recomputes the size of the block.
    fn block_adjust_size_after_remove(&mut self, g: &ElkGraph, b: BlockId) {
        // Calculate new width and height
        let mut new_width: f64 = 0.0;
        let mut new_height = 0.0;
        // Delete empty rows and calculate new width and height.
        let mut rows_to_delete = Vec::new();
        let spacing = self[b].node_node_spacing;
        for (index, &row) in self[b].rows.iter().enumerate() {
            if self[row].get_nodes().is_empty() {
                rows_to_delete.push(row);
            } else {
                new_width = java_max(new_width, self[row].get_width());
                new_height += self[row].get_height() + if index > 0 { spacing } else { 0.0 };
            }
        }
        self[b].rows.retain(|r| !rows_to_delete.contains(r));
        let block = &mut self[b];
        block.height = new_height;
        block.width = new_width;
        // Calculate new smallest/biggest rectangle, minimum/maximum width/height.
        block.min_width = 0.0;
        block.min_height = 0.0;
        block.max_height = 0.0;
        block.smallest_rect_height = f64::INFINITY;
        block.smallest_rect_width = f64::INFINITY;
        for &rect in &block.children {
            let node = &g.nodes[rect as usize];
            block.smallest_rect_width = java_min(block.smallest_rect_width, node.width);
            block.min_width = java_max(block.min_width, node.width);
            block.min_height = java_max(block.min_height, node.height);
            block.smallest_rect_height = java_min(block.smallest_rect_height, node.height);
            block.max_height += node.height + spacing;
        }
        let n = block.children.len() as f64;
        block.average_height = block.max_height / n - spacing * ((n - 1.0) / n);
        let parent_row = block.parent_row;
        self.rect_row_notify_about_node_change(parent_row);
    }

    /// `expand(additionalWidthPerBlock, additionalHeightForBlock)`:
    /// distributes the additional space to the rows of the block.
    pub fn block_expand(
        &mut self,
        g: &mut ElkGraph,
        b: BlockId,
        additional_width_per_block: f64,
        additional_height_for_block: f64,
    ) {
        let block = &mut self[b];
        let width_for_row = block.width + additional_width_per_block;
        block.width += additional_width_per_block;
        block.height += additional_height_for_block;
        let additional_height_for_row = additional_height_for_block / block.rows.len() as f64;
        for (index, row) in block.rows.clone().into_iter().enumerate() {
            self.block_row_expand(g, row, width_for_row, additional_height_for_row, index);
        }
    }

    /// `resetBlock()`: recomputes the size of this block.
    pub fn block_reset(&mut self, g: &ElkGraph, b: BlockId) {
        self.block_adjust_size_after_remove(g, b);
    }

    /// `getLastRowNewX()`: where the next rect would be added to the last row.
    pub fn block_get_last_row_new_x(&self, b: BlockId) -> f64 {
        let last_row = self.block_get_last_row(b);
        self[last_row].get_x() + self[last_row].get_width()
    }

    /// `getLastRowY()`.
    pub fn block_get_last_row_y(&self, b: BlockId) -> f64 {
        let last_row = self.block_get_last_row(b);
        self[last_row].get_y()
    }

    /// `getLastRow()`.
    pub fn block_get_last_row(&self, b: BlockId) -> BlockRowId {
        *self[b].rows.last().expect("block row")
    }
}

impl Block {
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

    pub fn get_children(&self) -> &[ElkIndex] {
        &self.children
    }

    pub fn get_x(&self) -> f64 {
        self.x
    }

    pub fn get_y(&self) -> f64 {
        self.y
    }

    pub fn get_parent_row(&self) -> RowId {
        self.parent_row
    }

    pub fn set_parent_row(&mut self, parent_row: RowId) {
        self.parent_row = parent_row;
    }

    pub fn get_min_width(&self) -> f64 {
        self.min_width
    }

    pub fn get_min_height(&self) -> f64 {
        self.min_height
    }

    pub fn get_max_height(&self) -> f64 {
        self.max_height
    }

    pub fn get_smallest_rect_height(&self) -> f64 {
        self.smallest_rect_height
    }

    pub fn get_average_height(&self) -> f64 {
        self.average_height
    }

    pub fn is_fixed(&self) -> bool {
        self.fixed
    }

    pub fn set_fixed(&mut self, fixed: bool) {
        self.fixed = fixed;
    }

    pub fn is_position_fixed(&self) -> bool {
        self.position_fixed
    }

    pub fn set_position_fixed(&mut self, position_fixed: bool) {
        self.position_fixed = position_fixed;
    }

    pub fn get_rows(&self) -> &[BlockRowId] {
        &self.rows
    }

    pub fn get_stack(&self) -> StackId {
        self.stack.expect("block in a stack")
    }

    pub fn set_stack(&mut self, stack: StackId) {
        self.stack = Some(stack);
    }

    pub fn get_smallest_rect_width(&self) -> f64 {
        self.smallest_rect_width
    }
}
