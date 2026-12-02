//! `RectangleExpansion`: expands the rows to the drawing's width and spreads
//! the additional height over them.

use crate::elk::graph::ElkGraph;
use crate::elk::rectpacking::util::Rows;

/// `expand(rows, drawingWidth, additionalHeight, nodeNodeSpacing)`.
pub(crate) fn expand(
    g: &mut ElkGraph,
    rows: &mut Rows,
    drawing_width: f64,
    additional_height: f64,
    _node_node_spacing: f64,
) {
    let height_per_row = additional_height / rows.rows.len() as f64;
    let p = &mut rows.packing;
    for (index, &row) in rows.rows.iter().enumerate() {
        let y = p[row].get_y() + height_per_row * index as f64;
        p.rect_row_set_y(g, row, y);
        p.rect_row_expand(g, row, drawing_width, height_per_row);
    }
}
