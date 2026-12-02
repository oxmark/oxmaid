//! `InitialPlacement`: places the rectangles in rows bounded by the
//! approximated width, each in its own block unless heights are similar.

use crate::elk::graph::{ElkGraph, ElkIndex};
use crate::elk::rectpacking::options::rect_packing_options::{
    InNewRow, PackingCompactionRowHeightReevaluation,
};
use crate::elk::rectpacking::util::{BlockId, Packing, RowId};

/// `place(rectangles, boundingWidth, nodeNodeSpacing)`: returns the rows.
pub(crate) fn place(
    p: &mut Packing,
    g: &mut ElkGraph,
    rectangles: &[ElkIndex],
    bounding_width: f64,
    node_node_spacing: f64,
) -> Vec<RowId> {
    let mut rows = Vec::new();
    let mut row = p.new_rect_row(0.0, node_node_spacing);
    let mut drawing_height = 0.0;
    let b = p.new_block(0.0, 0.0, row, node_node_spacing);
    p.rect_row_add_block(row, b);
    let mut current_width = 0.0;
    for &rect in rectangles {
        // Check whether current rectangle can be added to the last block
        let mut block = p[row].get_last_block();
        let first_block = p[row].get_children()[0];
        let potential_row_width = current_width
            + g.nodes[rect as usize].width
            + if p[first_block].get_children().is_empty() {
                0.0
            } else {
                node_node_spacing
            };
        if potential_row_width > bounding_width || g.nodes[rect as usize].props.get::<InNewRow>() {
            // Add rect in new block in new row.
            drawing_height += p[row].get_height() + node_node_spacing;
            rows.push(row);
            row = p.new_rect_row(drawing_height, node_node_spacing);
            let y = p[row].get_y();
            block = p.new_block(0.0, y, row, node_node_spacing);
            p.rect_row_add_block(row, block);
        }
        let parent = g.nodes[rect as usize].parent.expect("rectangle parent");
        if p[block].get_children().is_empty()
            || !g.nodes[parent as usize]
                .props
                .get::<PackingCompactionRowHeightReevaluation>()
                && is_similar_height(p, g, block, rect, node_node_spacing)
        {
            // Every rect is in its own block before compaction.
            p.block_add_child(g, block, rect);
        } else {
            // Case rect does not fit in block. Add new block to the right of it.
            let x = p[block].get_x() + p[block].get_width() + node_node_spacing;
            let y = p[row].get_y();
            let new_block = p.new_block(x, y, row, node_node_spacing);
            p.rect_row_add_block(row, new_block);
            p.block_add_child(g, new_block, rect);
        }
        current_width = g.nodes[rect as usize].x + g.nodes[rect as usize].width;
    }
    rows.push(row);
    rows
}

/// `placeRectInBlock(row, block, rect, boundingWidth, nodeNodeSpacing)`:
/// adds the rectangle to the block if its height is similar and it fits.
pub(crate) fn place_rect_in_block(
    p: &mut Packing,
    g: &mut ElkGraph,
    row: RowId,
    block: BlockId,
    rect: ElkIndex,
    bounding_width: f64,
    node_node_spacing: f64,
) -> bool {
    if is_similar_height(p, g, block, rect, node_node_spacing) {
        let (rw, rh) = (g.nodes[rect as usize].width, g.nodes[rect as usize].height);
        if p.block_get_last_row_new_x(block) + rw + node_node_spacing <= bounding_width
            && (p.block_get_last_row_y(block) - p[row].get_y() + rh <= p[row].get_height()
                || p[row].get_children().len() == 1)
        {
            // Case it fits in a row in the same block
            p.block_add_child(g, block, rect);
            return true;
        } else if p[block].get_x() + rw <= bounding_width
            && (p[block].get_y() + p[block].get_height() + rh + node_node_spacing
                <= p[row].get_y() + p[row].get_height())
        {
            // Case a new row in the block can be opened
            p.block_add_child_in_new_row(g, block, rect);
            return true;
        }
    }
    false
}

/// `isSimilarHeight(block, rect, nodeNodeSpacing)`.
pub(crate) fn is_similar_height(
    p: &Packing,
    g: &ElkGraph,
    block: BlockId,
    rect: ElkIndex,
    _node_node_spacing: f64,
) -> bool {
    let h = g.nodes[rect as usize].height;
    if h >= p[block].get_smallest_rect_height() && h <= p[block].get_min_height() {
        true
    } else {
        p[block].get_average_height() * 0.5 <= h && p[block].get_average_height() * 1.5 >= h
    }
}
