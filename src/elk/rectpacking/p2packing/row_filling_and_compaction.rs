//! `RowFillingAndCompaction`: places the rectangles in rows of the target
//! width and compacts the rows.

use super::{compaction, initial_placement};
use crate::elk::graph::{ElkGraph, ElkIndex};
use crate::elk::layered::p3order::abstract_barycenter_port_distributor::{java_max, java_min};
use crate::elk::math::Spacing;
use crate::elk::rectpacking::options::internal_properties::{
    AdditionalHeight, MinHeight, MinWidth, TargetWidth,
};
use crate::elk::rectpacking::options::rect_packing_options::PackingCompactionRowHeightReevaluation;
use crate::elk::rectpacking::util::drawing_data::DrawingData;
use crate::elk::rectpacking::util::drawing_data_descriptor::DrawingDataDescriptor;
use crate::elk::rectpacking::util::{drawing_util, Packing, RowId, Rows};

/// `RowFillingAndCompaction`.
pub(crate) struct RowFillingAndCompaction {
    /// Desired aspect ratio.
    aspect_ratio: f64,
    /// Spacing between two nodes.
    node_node_spacing: f64,
    /// The minimum width that has to be removed from the target width not to
    /// allow the last element of a row in it.
    pub potential_row_width_decrease_min: f64,
    /// The maximum width that has to be removed from the target width not to
    /// allow the last element of a row in it.
    pub potential_row_width_decrease_max: f64,
    /// The minimum width that has to be added to the target width to allow an
    /// element from the next row to be placed in the previous one.
    pub potential_row_width_increase_min: f64,
    /// The maximum width that has to be added to the target width to allow an
    /// element from the next row to be placed in the previous one.
    pub potential_row_width_increase_max: f64,
}

impl RowFillingAndCompaction {
    /// `new RowFillingAndCompaction(aspectRatio, nodeNodeSpacing)`.
    pub fn new(aspect_ratio: f64, node_node_spacing: f64) -> Self {
        RowFillingAndCompaction {
            aspect_ratio,
            node_node_spacing,
            potential_row_width_decrease_min: f64::INFINITY,
            potential_row_width_decrease_max: 0.0,
            potential_row_width_increase_min: f64::INFINITY,
            potential_row_width_increase_max: 0.0,
        }
    }

    /// `start(rectangles, progressMonitor, layoutGraph, padding)`: places the
    /// children of `layout_graph` and returns the drawing and its rows (the
    /// value of `ROWS` on `layout_graph`).
    pub fn start(
        &mut self,
        g: &mut ElkGraph,
        layout_graph: ElkIndex,
        padding: Spacing,
    ) -> (DrawingData, Rows) {
        let spacing = self.node_node_spacing;
        let props = &g.nodes[layout_graph as usize].props;
        let target_width = props.get::<TargetWidth>().expect("target width");
        let min_width = props.get::<MinWidth>().expect("min width");
        let min_height = props.get::<MinHeight>().expect("min height");
        let row_height_reevaluation = props.get::<PackingCompactionRowHeightReevaluation>();

        // Reset coordinates potentially set by width approximation.
        let children = g.nodes[layout_graph as usize].children.clone();
        drawing_util::reset_coordinates(g, &children);

        // Initial placement for rectangles in blocks in each row.
        let mut p = Packing::default();
        let mut rows = initial_placement::place(&mut p, g, &children, target_width, spacing);

        // Compaction of blocks.
        let mut row_idx: isize = 0;
        while (row_idx as usize) < rows.len() {
            let ri = row_idx as usize;
            let current_row = rows[ri];
            if ri != 0 {
                let previous_row = rows[ri - 1];
                let y = p[previous_row].get_y() + p[previous_row].get_height() + spacing;
                p.rect_row_set_y(g, current_row, y);
            }
            let result = compaction::compact(
                &mut p,
                g,
                ri,
                &mut rows,
                target_width,
                spacing,
                row_height_reevaluation,
            );
            if result.1 {
                // Reset the row such that stacks are removed, blocks are not fixed.
                for block in p[current_row].get_children().to_vec() {
                    p[block].set_fixed(false);
                    p[block].set_position_fixed(false);
                    // Reset precalculated min/max width/heights.
                    p.block_reset(g, block);
                }
                p[current_row].reset_stacks();
                p[current_row].set_width(target_width);
                row_idx -= 1;
            } else {
                self.adjust_width_and_height(&mut p, current_row);
                // Check how much space would be needed in the current row to add the first block from the next one.
                // And how much space could be removed from each row by removing the last block.
                if ri + 1 < rows.len() {
                    let first = p[rows[ri + 1]].get_first_block();
                    let increase =
                        p[current_row].get_width() + spacing + p[first].get_width() - target_width;
                    self.potential_row_width_increase_max =
                        java_max(increase, self.potential_row_width_decrease_max);
                    self.potential_row_width_increase_min =
                        java_min(increase, self.potential_row_width_decrease_min);
                    let stacks = p[current_row].get_stacks();
                    if !stacks.is_empty() {
                        let last = stacks[stacks.len() - 1];
                        let decrease =
                            p[last].get_width() + if stacks.len() <= 1 { 0.0 } else { spacing };
                        self.potential_row_width_decrease_max =
                            java_max(self.potential_row_width_decrease_max, decrease);
                        self.potential_row_width_decrease_min =
                            java_min(self.potential_row_width_decrease_max, decrease);
                    }
                }
                // Special case the graph has only one row with one block with several subrows
                if rows.len() == 1 {
                    let stacks = p[current_row].get_stacks();
                    let last_stack = stacks[stacks.len() - 1];
                    let blocks = p[last_stack].get_blocks();
                    let last_block = blocks[blocks.len() - 1];
                    for &block_row in p[last_block].get_rows() {
                        let last_block_width = p[last_block].get_width();
                        let block_row_width = p[block_row].get_width();
                        self.potential_row_width_decrease_max = java_max(
                            self.potential_row_width_decrease_max,
                            last_block_width - block_row_width,
                        );
                        self.potential_row_width_decrease_min = java_min(
                            self.potential_row_width_decrease_min,
                            last_block_width - block_row_width,
                        );
                        self.potential_row_width_increase_max = java_max(
                            self.potential_row_width_increase_max,
                            block_row_width + spacing,
                        );
                        self.potential_row_width_increase_min = java_min(
                            self.potential_row_width_increase_min,
                            block_row_width + spacing,
                        );
                    }
                }
            }
            row_idx += 1;
        }
        let size = drawing_util::calculate_dimensions_of_rows(&p, &rows, spacing);
        let total_width = java_max(size.x, min_width - padding.horizontal());
        let height = java_max(size.y, min_height - padding.vertical());
        let additional_height = height - size.y;
        g.nodes[layout_graph as usize]
            .props
            .set::<AdditionalHeight>(Some(additional_height));
        let drawing = DrawingData::new(
            self.aspect_ratio,
            total_width,
            size.y + additional_height,
            DrawingDataDescriptor::WholeDrawing,
        );
        (drawing, Rows { packing: p, rows })
    }

    /// `adjustWidthAndHeight(row)`: recomputes the width and height of the row.
    fn adjust_width_and_height(&self, p: &mut Packing, row: RowId) {
        let mut max_height = 0.0;
        let mut max_width = 0.0;
        for (index, stack) in p[row].get_stacks().to_vec().into_iter().enumerate() {
            p.stack_update_dimension(stack);
            max_height = java_max(max_height, p[stack].get_height());
            max_width += p[stack].get_width()
                + if index > 0 {
                    self.node_node_spacing
                } else {
                    0.0
                };
        }
        p[row].set_height(max_height);
        p[row].set_width(max_width);
    }
}
