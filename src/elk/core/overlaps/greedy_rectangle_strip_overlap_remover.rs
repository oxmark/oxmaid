//! `GreedyRectangleStripOverlapRemover`: places each rectangle at the first
//! free position.

use super::rectangle_strip_overlap_remover::RectangleStripOverlapRemover;

/// `removeOverlaps(overlapRemover)`: returns the strip size.
pub(crate) fn remove_overlaps(overlap_remover: &mut RectangleStripOverlapRemover) -> f64 {
    let vertical_gap = overlap_remover.vertical_gap();
    let nodes = &mut overlap_remover.rectangle_nodes;
    let mut already_placed_nodes = vec![false; nodes.len()];
    let mut strip_size: f64 = 0.0;

    for curr in 0..nodes.len() {
        let mut y_pos = 0.0;

        // Sort the node's list of overlapping nodes by y coordinate
        let mut overlapping = std::mem::take(&mut nodes[curr].overlapping_nodes);
        overlapping.sort_by(|&n1, &n2| nodes[n1].rectangle.y.total_cmp(&nodes[n2].rectangle.y));

        for &overlap_node in &overlapping {
            if already_placed_nodes[overlap_node] {
                let curr_rect = nodes[curr].rectangle;
                let overlap_rect = nodes[overlap_node].rectangle;
                if y_pos < overlap_rect.y + overlap_rect.height + vertical_gap
                    && y_pos + curr_rect.height + vertical_gap > overlap_rect.y
                {
                    y_pos = overlap_rect.y + overlap_rect.height + vertical_gap;
                }
            }
        }
        nodes[curr].overlapping_nodes = overlapping;

        nodes[curr].rectangle.y = y_pos;
        already_placed_nodes[curr] = true;

        strip_size = f64::max(
            strip_size,
            nodes[curr].rectangle.y + nodes[curr].rectangle.height,
        );
    }

    strip_size
}
