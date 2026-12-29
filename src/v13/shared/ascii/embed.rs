//! An embedded diagram drawn as text in its host's node: `packages/shared/src/ascii/embed.ts`.

use super::graph::LabelWriter;
use crate::v13::core::ascii::{
    arm_of, draw_box, draw_text, glyph_for, BoxOptions, Canvas, CellRect, GlyphSet, DOWN, LEFT,
    RIGHT, UP,
};
use crate::v13::core::embed::{folded::Fold, DrawnText};
use crate::v13::core::text::MeasuredLabel;

/// A divider across box `r` on row `y`: `line`, its ends joined to the sides.
fn divider(canvas: &mut Canvas, glyphs: &GlyphSet, r: &CellRect, y: i64, line: char) {
    for x in r.x + 1..r.right() {
        canvas.set(x, y, line);
    }
    let upright = arm_of(UP, 1) | arm_of(DOWN, 1);
    for (x, to) in [(r.x, RIGHT), (r.right(), LEFT)] {
        if let Some(glyph) = glyph_for(upright | arm_of(to, 1), glyphs) {
            canvas.set(x, y, glyph);
        }
    }
}

/// `drawBlock`: the frame, the title rows and a divider under them when there is a title, and
/// the inner text centred in the rest, copied as it is.
pub(crate) fn draw_block(
    canvas: &mut Canvas,
    glyphs: &GlyphSet,
    title: &MeasuredLabel,
    inner: &DrawnText,
    r: &CellRect,
    write: LabelWriter<'_>,
) {
    draw_box(canvas, glyphs, r, &BoxOptions::default());
    let mut top = r.y + 1;
    if title.width > 0.0 {
        write(canvas, title, r.x + 1, top, r.width - 2);
        top += title.lines.len() as i64;
        divider(canvas, glyphs, r, top, glyphs.solid.h);
        top += 1;
    }
    let rows = r.bottom() - top;
    let x = r.x + (r.width - inner.columns).div_euclid(2);
    let y = top + (rows - inner.rows).div_euclid(2);
    draw_text(canvas, x, y, &inner.text);
}

/// `drawFolded`: a box like a folded subgraph's (`+` in its corner) with the title, a dotted
/// divider and the inner type under it.
pub(crate) fn draw_folded(
    canvas: &mut Canvas,
    glyphs: &GlyphSet,
    title: &MeasuredLabel,
    fold: &Fold,
    r: &CellRect,
    write: LabelWriter<'_>,
) {
    let options = BoxOptions {
        marker: Some('+'),
        ..BoxOptions::default()
    };
    draw_box(canvas, glyphs, r, &options);
    let rows = title.lines.len() as i64;
    // The padding rows go above the title and below the type.
    let top = r.y + (r.height - rows - 2).div_euclid(2);
    write(canvas, title, r.x + 1, top, r.width - 2);
    divider(canvas, glyphs, r, top + rows, glyphs.dotted.h);
    write(canvas, &fold.label, r.x + 1, top + rows + 1, r.width - 2);
}
