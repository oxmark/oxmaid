//! Lifelines and messages as text: `packages/shared/src/ascii/sequence.ts`.

use super::diagram::{dir_of, draw_line_cells};
use crate::v13::core::ascii::{
    arm_of, glyph_for, Canvas, Cell, CellRect, Dir4, GlyphSet, LEFT, RIGHT,
};

/// `openHead`.
pub(crate) fn open_head(d: Dir4) -> char {
    if d == LEFT {
        '('
    } else {
        ')'
    }
}

/// `drawRun`: a run of cells as one line; a one-cell run is a horizontal stroke.
pub(crate) fn draw_run(canvas: &mut Canvas, glyphs: &GlyphSet, cells: &[Cell], dotted: bool) {
    let (into_source, into_target) = match cells {
        [a, b, ..] => {
            let n = cells.len();
            (dir_of(*b, *a), dir_of(cells[n - 2], cells[n - 1]))
        }
        _ => (LEFT, RIGHT),
    };
    let dotted = dotted.then_some(&glyphs.dotted);
    draw_line_cells(canvas, glyphs, cells, into_source, into_target, dotted, 1);
}

/// `stub`: a one-armed stub merged into the line glyph at a cell.
pub(crate) fn stub(canvas: &mut Canvas, glyphs: &GlyphSet, x: i64, y: i64, d: Dir4) {
    if canvas.get(x, y) == ' ' {
        return;
    }
    if let Some(glyph) = glyph_for(arm_of(d, 1), glyphs) {
        canvas.draw(x, y, glyph);
    }
}

/// `row`: the cells from `x1` to `x2` on row `y`.
pub(crate) fn row(x1: i64, x2: i64, y: i64) -> Vec<Cell> {
    if x2 >= x1 {
        (x1..=x2).map(|x| Cell::new(x, y)).collect()
    } else {
        (x2..=x1).rev().map(|x| Cell::new(x, y)).collect()
    }
}

/// `column`: the cells from `y1` down to `y2`.
pub(crate) fn column(x: i64, y1: i64, y2: i64) -> Vec<Cell> {
    (y1..=y2).map(|y| Cell::new(x, y)).collect()
}

/// `clear`: a rectangle's cells to spaces.
pub(crate) fn clear(canvas: &mut Canvas, r: &CellRect) {
    for y in r.y..r.y + r.height {
        for x in r.x..r.x + r.width {
            canvas.clear(x, y);
        }
    }
}
