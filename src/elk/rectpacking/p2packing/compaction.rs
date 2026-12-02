//! `Compaction`: compacts a row by stacking blocks, moving rectangles between
//! blocks and taking blocks from the next row.

use super::initial_placement;
use crate::elk::graph::{ElkGraph, ElkIndex};
use crate::elk::rectpacking::options::rect_packing_options::InNewRow;
use crate::elk::rectpacking::util::{remove_item, BlockId, Packing, RowId, StackId};

/// Whether the first rectangle of a block must start a new row.
fn first_in_new_row(p: &Packing, g: &ElkGraph, b: BlockId) -> bool {
    let first: ElkIndex = p[b].get_children()[0];
    g.nodes[first as usize].props.get::<InNewRow>()
}

/// `compact(rowIdx, rows, boundingWidth, nodeNodeSpacing,
/// rowHeightReevaluation)`: returns whether something was changed and
/// whether the row must be compacted again.
pub(crate) fn compact(
    p: &mut Packing,
    g: &mut ElkGraph,
    row_idx: usize,
    rows: &mut Vec<RowId>,
    bounding_width: f64,
    node_node_spacing: f64,
    row_height_reevaluation: bool,
) -> (bool, bool) {
    let mut something_was_changed = false;
    let mut compact_row_again = false;
    let next_row_index = row_idx + 1;
    let row = rows[row_idx];
    let mut current_stack: Option<StackId> = None;

    // Check for each block whether:
    // Part of the next block can be added to the current block,
    // the next (or part of the next) block can be put on top of it,
    // the next block can be put next to it,
    // or the current block can be drawn higher.
    let mut block_id: isize = 0;
    while block_id < p[row].get_number_of_assigned_blocks() as isize {
        let block = p[row].get_children()[block_id as usize];
        if p[block].is_fixed() {
            block_id += 1;
            continue;
        }
        if p[block].get_children().is_empty() {
            eprintln!("There should not be an empty block. Empty blocks are directly removed.");
            p.rect_row_remove_block(row, block);
            block_id -= 1;
            something_was_changed = true;
            block_id += 1;
            continue;
        }

        // Move the block to its new position if something before it was changed and it is moveable.
        if !p[block].is_position_fixed() {
            if let Some(cs) = current_stack {
                p.stack_update_dimension(cs);
            }
            let x = match current_stack {
                None => 0.0,
                Some(cs) => p[cs].get_x() + p[cs].get_width() + node_node_spacing,
            };
            let row_y = p[row].get_y();
            let cs = p.new_block_stack(x, row_y, node_node_spacing);
            current_stack = Some(cs);
            let bx = p[cs].get_x() + p[cs].get_width();
            p.block_set_location(g, block, bx, row_y);
            p[row].add_stack(cs);
            p.stack_add_block(cs, block);
            p[block].set_position_fixed(true);
        }

        // Optimization 1: Does the next block fit on top of me?
        // This includes removing element from the next block and putting them in a new block.
        // A block can also be taken from the next row.
        let mut next_block = get_next_block(p, rows, row, block_id as usize, next_row_index);
        let mut was_from_next_row = false;
        if let Some(nb) = next_block {
            was_from_next_row = p[nb].get_parent_row() != row;
        }
        if let Some(nb) = next_block {
            // Decide whether the block can be merged with the previous block.
            // Try to move as many rects as possible from the next block in this block.
            if !p[nb].get_children().is_empty() && !first_in_new_row(p, g, nb) {
                use_row_width(p, g, block, bounding_width);
                // Absorb all rectangles that fit in the current block form the next block if they fit the row.
                something_was_changed |=
                    absorb_blocks(p, g, row, block, nb, bounding_width, node_node_spacing);
            } else {
                // Delete empty nextBlock
                p.rect_row_remove_block(row, nb);
                break;
            }

            // From the previous step the next block and the next row might be empty.
            // Delete all empty blocks and rows.
            if p[nb].get_children().is_empty() {
                if rows.len() > next_row_index {
                    p.rect_row_remove_block(rows[next_row_index], nb);
                }
                next_block = None;
                while rows.len() > next_row_index
                    && p[rows[next_row_index]].get_children().is_empty()
                {
                    let r = rows[next_row_index];
                    remove_item(rows, &r);
                }
            }
            let Some(nb) = next_block else {
                block_id -= 1;
                block_id += 1;
                continue;
            };

            // Try to fit next block on top of the current block.
            if !first_in_new_row(p, g, nb)
                && place_below(
                    p,
                    g,
                    rows,
                    row,
                    block,
                    nb,
                    was_from_next_row,
                    bounding_width,
                    next_row_index,
                    node_node_spacing,
                )
            {
                something_was_changed = true;
                block_id += 1;
                continue;
            }

            if was_from_next_row {
                // Try to place the next block next to the current one.
                // Draw the current block as slim as possible.
                let old_row_height = p[row].get_height();
                let next_block_min_height = p[nb].get_min_height();
                if !first_in_new_row(p, g, nb)
                    && place_beside(
                        p,
                        g,
                        rows,
                        row,
                        block,
                        nb,
                        was_from_next_row,
                        bounding_width,
                        next_row_index,
                        node_node_spacing,
                        row_height_reevaluation,
                    )
                {
                    something_was_changed = true;
                    // The next block was inserted and it dominates the current row height.
                    // Therefore, the current node has to be repacked to fit the row height better.
                    if old_row_height < next_block_min_height {
                        compact_row_again = true;
                        p[nb].set_parent_row(row);
                        break;
                    }
                    block_id += 1;
                    continue;
                } else if use_row_height(p, g, row, block) {
                    p[block].set_fixed(true);
                    something_was_changed = true;
                    block_id += 1;
                    continue;
                }
            } else if use_row_height(p, g, row, block) {
                p[block].set_fixed(true);
                something_was_changed = true;
                block_id += 1;
                continue;
            }
            // Case only parts of the next block where added, but no full next block could be added.
            if something_was_changed {
                block_id += 1;
                continue;
            }
        }

        // Optimization 2: Let blocks use the row width if they can
        if use_row_height(p, g, row, block) {
            p[block].set_fixed(true);
            something_was_changed = true;
            if let Some(nb) = next_block {
                p[nb].set_position_fixed(false);
            }
            block_id += 1;
            continue;
        } else {
            let s = p[block].get_stack();
            p.stack_update_dimension(s);
        }
        block_id += 1;
    }
    (something_was_changed, compact_row_again)
}

/// `getNextBlock(rows, row, blockId, nextRowIndex)`.
fn get_next_block(
    p: &Packing,
    rows: &[RowId],
    row: RowId,
    block_id: usize,
    next_row_index: usize,
) -> Option<BlockId> {
    if block_id + 1 < p[row].get_number_of_assigned_blocks() {
        // Get block from this row.
        Some(p[row].get_children()[block_id + 1])
    } else if next_row_index < rows.len() && !p[rows[next_row_index]].get_children().is_empty() {
        // Get block from next row.
        Some(p[rows[next_row_index]].get_children()[0])
    } else {
        None
    }
}

/// `useRowHeight(row, block)`: makes the block's stack narrower by using the
/// whole row height.
fn use_row_height(p: &mut Packing, g: &mut ElkGraph, row: RowId, block: BlockId) -> bool {
    let mut something_was_changed = false;
    let stack = p[block].get_stack();
    let previous_width = p[stack].get_width();
    if p[block].get_height() < p[row].get_height() {
        let row_height = p[row].get_height();
        let target_width = p.stack_get_width_for_fixed_height(g, stack, row_height);
        if p[stack].get_width() > target_width {
            p.stack_place_rects_in(g, stack, target_width);
            something_was_changed = previous_width != p[stack].get_width();
        }
    }
    something_was_changed
}

/// `useRowWidth(block, boundingWidth)`: lets the block use the whole width.
fn use_row_width(p: &mut Packing, g: &mut ElkGraph, block: BlockId, bounding_width: f64) {
    let x = p[block].get_x();
    p.block_place_rects_in(g, block, bounding_width - x);
    let s = p[block].get_stack();
    p.stack_update_dimension(s);
}

/// `absorbBlocks(row, block, nextBlock, boundingWidth, nodeNodeSpacing)`:
/// moves rectangles from the next block to the current one while they fit.
fn absorb_blocks(
    p: &mut Packing,
    g: &mut ElkGraph,
    row: RowId,
    block: BlockId,
    next_block: BlockId,
    bounding_width: f64,
    node_node_spacing: f64,
) -> bool {
    let mut something_was_changed = false;
    let mut rect = p[next_block].get_children()[0];
    while initial_placement::place_rect_in_block(
        p,
        g,
        row,
        block,
        rect,
        bounding_width,
        node_node_spacing,
    ) {
        // The rectangle was added to this block.
        something_was_changed = true;
        p.block_remove_child(g, next_block, rect);
        if p[next_block].get_children().is_empty() {
            break;
        }
        rect = p[next_block].get_children()[0];
    }
    // Cleanup.
    if p[next_block].get_children().is_empty() {
        let parent_row = p[next_block].get_parent_row();
        p.rect_row_remove_block(parent_row, next_block);
    }
    if something_was_changed {
        let s = p[block].get_stack();
        p.stack_update_dimension(s);
    }
    something_was_changed
}

/// `placeBelow(...)`: places the next block in the stack of the current
/// block if both fit on top of each other.
#[allow(clippy::too_many_arguments)]
fn place_below(
    p: &mut Packing,
    g: &mut ElkGraph,
    rows: &mut Vec<RowId>,
    row: RowId,
    block: BlockId,
    next_block: BlockId,
    was_from_next_row: bool,
    bounding_width: f64,
    next_row_index: usize,
    node_node_spacing: f64,
) -> bool {
    let mut something_was_changed = false;
    // Flatten both blocks and check whether they fit on top of each other.
    let remaining_width = bounding_width - p[block].get_x();
    let current_block_min_height = p[block].get_y() - p[row].get_y()
        + p.block_get_height_for_target_width(g, block, remaining_width);
    // Case that the next block cannot fit in any case.
    if p[next_block].get_min_width() + node_node_spacing > remaining_width {
        return false;
    }
    let next_block_min_height = p.block_get_height_for_target_width(g, next_block, remaining_width);
    if current_block_min_height + node_node_spacing + next_block_min_height <= p[row].get_height() {
        // Case they fit on top of each other.
        let bx = p[block].get_x();
        p.block_place_rects_in(g, block, bounding_width - bx);
        p[block].set_fixed(true);
        let bx = p[block].get_x();
        p.block_place_rects_in(g, next_block, bounding_width - bx);
        let (bx, by, bh) = (p[block].get_x(), p[block].get_y(), p[block].get_height());
        p.block_set_location(g, next_block, bx, by + bh + node_node_spacing);
        p[next_block].set_position_fixed(true);
        let s = p[block].get_stack();
        p.stack_add_block(s, next_block);
        something_was_changed = true;
        // Remove next block from next row if it is from there.
        if was_from_next_row {
            p.rect_row_add_block(row, next_block);
            p[next_block].set_parent_row(row);
            if rows.len() > next_row_index {
                p.rect_row_remove_block(rows[next_row_index], next_block);
                if p[rows[next_row_index]].get_children().is_empty() {
                    rows.remove(next_row_index);
                }
            }
        }
    }
    something_was_changed
}

/// `placeBeside(...)`: places the next block beside the current block,
/// making the current block as slim as possible.
#[allow(clippy::too_many_arguments)]
fn place_beside(
    p: &mut Packing,
    g: &mut ElkGraph,
    rows: &mut Vec<RowId>,
    row: RowId,
    block: BlockId,
    next_block: BlockId,
    _was_from_next_row: bool,
    bounding_width: f64,
    next_row_index: usize,
    node_node_spacing: f64,
    row_height_reevaluation: bool,
) -> bool {
    let mut something_was_changed = false;
    let stack = p[block].get_stack();
    // Get minimum width for current stack that would fit the height.
    let fixed_height = p[row].get_y() + p[row].get_height() - p[stack].get_y();
    let current_block_min_width = p.stack_get_width_for_fixed_height(g, stack, fixed_height);
    // Row height is reevaluated if the next block will dominate the current row in height.
    let should_row_heigth_be_reevalauted =
        p[next_block].get_min_height() > p[row].get_height() && row_height_reevaluation;
    // Get total width of the current stack.
    let mut target_width_of_next_block =
        bounding_width - (p[stack].get_x() + current_block_min_width - node_node_spacing);
    // Get height of next block.
    let next_block_height =
        p.block_get_height_for_target_width(g, next_block, target_width_of_next_block);
    // If the height to fit in the current row is bigger than the minimum height the next block does not provide
    // a node that will define the row height by its height.
    if should_row_heigth_be_reevalauted && next_block_height > p[next_block].get_min_height() {
        return false;
    }
    // If the row height is increased the current row height must be increased to evaluate whether it could
    // potentially fit.
    if should_row_heigth_be_reevalauted {
        // Calculate available width for next block.
        let mut potential_width = 0.0;
        let min_height = p[next_block].get_min_height();
        for s in p[row].get_stacks().to_vec() {
            potential_width +=
                p.stack_get_width_for_fixed_height(g, s, min_height) + node_node_spacing;
        }
        target_width_of_next_block = bounding_width - potential_width;
    }
    // Check width of next block.
    if target_width_of_next_block < p[next_block].get_min_width() {
        return false;
    }
    // Handle last layer case: place beside is allowed if all blocks from the last row fit in
    // this row in width.
    let last_row_optimization = next_row_index + 1 == rows.len()
        && target_width_of_next_block >= p[rows[next_row_index]].get_width();
    // If the next block does not contain a node that would dominate the row height and it would otherwise exceed
    // the row height if drawn in the available width, it cannot be placed in this row (if it is not the last row).
    if !should_row_heigth_be_reevalauted
        && next_block_height > p[row].get_height()
        && !last_row_optimization
    {
        return false;
    }
    if last_row_optimization
        || should_row_heigth_be_reevalauted
        || next_block_height <= p[row].get_height()
    {
        if last_row_optimization && next_block_height > p[row].get_height() {
            p[block].set_height(next_block_height);
            let w = p.block_get_width_for_target_height(g, block, next_block_height);
            p.block_place_rects_in(g, block, w);
        } else {
            p.stack_place_rects_in(g, stack, current_block_min_width);
            p[block].set_fixed(true);
        }
        // Place next block in remaining width.
        let (bx, bw) = (p[block].get_x(), p[block].get_width());
        p.block_place_rects_in(g, next_block, bounding_width - (bx + bw));
        let stack = p[block].get_stack();
        let (sx, sw) = (p[stack].get_x(), p[stack].get_width());
        let row_y = p[row].get_y();
        p.block_set_location(g, next_block, sx + sw, row_y);
        p.rect_row_add_block(row, next_block);
        p[next_block].set_parent_row(row);
        // Delete empty rows if needed.
        if rows.len() > next_row_index {
            p.rect_row_remove_block(rows[next_row_index], next_block);
            if p[rows[next_row_index]].get_children().is_empty() {
                rows.remove(next_row_index);
            }
        }
        something_was_changed = true;
    }
    something_was_changed
}
