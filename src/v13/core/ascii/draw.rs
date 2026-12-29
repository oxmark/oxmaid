//! Cell text and boxes: `packages/core/src/ascii/draw.ts`.

use super::canvas::Canvas;
use super::glyphs::{glyph_for, GlyphSet, Stroke};
use super::grapheme::graphemes;

/// A rectangle in cells; `width` and `height` count the border cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct CellRect {
    pub x: i64,
    pub y: i64,
    pub width: i64,
    pub height: i64,
}

impl CellRect {
    pub(crate) fn new(x: i64, y: i64, width: i64, height: i64) -> CellRect {
        CellRect {
            x,
            y,
            width,
            height,
        }
    }

    /// The last column.
    pub(crate) fn right(&self) -> i64 {
        self.x.saturating_add(self.width - 1)
    }

    /// The last row.
    pub(crate) fn bottom(&self) -> i64 {
        self.y.saturating_add(self.height - 1)
    }
}

/// `drawText`: writes `text` from (x, y), one row per line, and returns the column after the
/// longest line. A zero-width cluster joins the cell before it.
pub(crate) fn draw_text(canvas: &mut Canvas, x: i64, y: i64, text: &str) -> i64 {
    let mut end = x;
    for (row, line) in text.split('\n').enumerate() {
        let line = line.strip_suffix('\r').unwrap_or(line);
        let row = y + row as i64;
        let mut col = x;
        // The last cell written: its column, where its text starts and ends, and its width.
        let mut last: Option<(i64, usize, usize, i64)> = None;
        let mut joined = false;
        let mut at = 0;
        for (g, width) in graphemes(line) {
            let from = at;
            at += g.len();
            if width == 0 {
                if let Some(l) = &mut last {
                    l.2 = at;
                    joined = true;
                }
                continue;
            }
            if joined {
                if let Some((c, a, b, w)) = last {
                    canvas.set_str(c, row, &line[a..b], w);
                }
                joined = false;
            }
            canvas.set_str(col, row, g, width);
            last = Some((col, from, at, width));
            col += width;
        }
        if let (true, Some((c, a, b, w))) = (joined, last) {
            canvas.set_str(c, row, &line[a..b], w);
        }
        end = end.max(col);
    }
    end
}

/// `BoxOptions.form`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum BoxShape {
    #[default]
    Square,
    Rounded,
    /// Double left and right sides (subroutine).
    DoubleSide,
    /// Double top and bottom (cylinder).
    Caps,
}

/// `BoxOptions`: `marks` are top, right, bottom and left, at the side midpoints.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct BoxOptions {
    pub form: BoxShape,
    pub marks: [Option<char>; 4],
    /// One cell right of the top-left corner.
    pub marker: Option<char>,
}

/// `drawFrame`: `rect`'s border in one stroke, merged with what is drawn.
pub(crate) fn draw_frame(canvas: &mut Canvas, stroke: &Stroke, rect: &CellRect) {
    let (x, y) = (rect.x, rect.y);
    let (right, bottom) = (rect.right(), rect.bottom());
    if !canvas.holds(right, bottom) {
        return;
    }
    let (left, top) = canvas.first();
    for i in (x + 1).max(left)..right {
        canvas.draw(i, y, stroke.h);
        canvas.draw(i, bottom, stroke.h);
    }
    for j in (y + 1).max(top)..bottom {
        canvas.draw(x, j, stroke.v);
        canvas.draw(right, j, stroke.v);
    }
    canvas.draw(x, y, stroke.tl);
    canvas.draw(right, y, stroke.tr);
    canvas.draw(x, bottom, stroke.bl);
    canvas.draw(right, bottom, stroke.br);
}

/// `drawBox`: a box frame, merged with the glyphs already there. Boxes under 2 × 2 are not
/// drawn.
pub(crate) fn draw_box(
    canvas: &mut Canvas,
    glyphs: &GlyphSet,
    rect: &CellRect,
    options: &BoxOptions,
) {
    if rect.width < 2 || rect.height < 2 {
        return;
    }
    let (x, y) = (rect.x, rect.y);
    let (right, bottom) = (rect.right(), rect.bottom());
    // Arm weights: 1 light, 3 double.
    let h = if options.form == BoxShape::Caps { 3 } else { 1 };
    let v = if options.form == BoxShape::DoubleSide {
        3
    } else {
        1
    };
    let glyph = |arms: u8| glyph_for(arms, glyphs).unwrap_or(' ');
    let corners = if options.form == BoxShape::Rounded {
        let r = &glyphs.rounded;
        [r.tl, r.tr, r.bl, r.br]
    } else {
        [
            glyph(h * 0x10 + v * 0x04),
            glyph(h + v * 0x04),
            glyph(v * 0x40 + h * 0x10),
            glyph(v * 0x40 + h),
        ]
    };
    let stroke = Stroke {
        h: glyph(h * 0x11),
        v: glyph(v * 0x44),
        tl: corners[0],
        tr: corners[1],
        bl: corners[2],
        br: corners[3],
    };
    draw_frame(canvas, &stroke, rect);
    let mid_x = x + (rect.width - 1).div_euclid(2);
    let mid_y = y + (rect.height - 1).div_euclid(2);
    for (i, (cx, cy)) in [
        (0, (mid_x, y)),
        (2, (mid_x, bottom)),
        (3, (x, mid_y)),
        (1, (right, mid_y)),
    ] {
        if let Some(mark) = options.marks[i] {
            canvas.set(cx, cy, mark);
        }
    }
    if let (Some(marker), true) = (options.marker, rect.width > 2) {
        canvas.set(x + 1, y, marker);
    }
}
