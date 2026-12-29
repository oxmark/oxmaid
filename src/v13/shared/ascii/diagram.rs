//! Boxes, lines, tees and labels in cells: `packages/shared/src/ascii/{diagram,forms}.ts`.

use crate::v13::core::ascii::{
    arm_of, cell, cell_width, draw_text, glyph_for, graphemes, junction, opposite, BoxOptions,
    BoxShape, Canvas, Cell, CellRect, Dir4, GlyphSet, Sides, Stroke, DOWN, DX, DY, LEFT, RIGHT,
    UNICODE, UP,
};
use crate::v13::core::svg::style::is_js_space;
use crate::v13::core::text::MeasuredLabel;

/// `cellRect`: the cells of a box from its centre and size.
pub(crate) fn cell_rect(x: f64, y: f64, width: f64, height: f64) -> CellRect {
    let left = cell(x - width / 2.0 + 0.5);
    let top = cell(y - height / 2.0 + 0.5);
    CellRect {
        x: left,
        y: top,
        width: cell(x + width / 2.0 - 0.5) - left + 1,
        height: cell(y + height / 2.0 - 0.5) - top + 1,
    }
}

/// `dirOf`: the direction from `a` to `b`, two cells on one row or column.
pub(crate) fn dir_of(a: Cell, b: Cell) -> Dir4 {
    if b.x != a.x {
        if b.x > a.x {
            RIGHT
        } else {
            LEFT
        }
    } else if b.y > a.y {
        DOWN
    } else {
        UP
    }
}

/// `cellsOf`: the cells a corner polyline passes, in order.
pub(crate) fn cells_of(points: &[Cell]) -> Vec<Cell> {
    let mut out: Vec<Cell> = points.first().copied().into_iter().collect();
    for pair in points.windows(2) {
        let (prev, p) = (pair[0], pair[1]);
        let d = usize::from(dir_of(prev, p));
        let n = (p.x - prev.x).abs() + (p.y - prev.y).abs();
        out.extend((1..=n).map(|k| Cell::new(prev.x + DX[d] * k, prev.y + DY[d] * k)));
    }
    out
}

/// `drawLineCells`: a line over `cells`, its ends reaching `into_source` and `into_target`.
/// `dotted` draws its straight runs; `weight` 2 is a thick line.
pub(crate) fn draw_line_cells(
    canvas: &mut Canvas,
    glyphs: &GlyphSet,
    cells: &[Cell],
    into_source: Dir4,
    into_target: Dir4,
    dotted: Option<&Stroke>,
    weight: u8,
) {
    let across = arm_of(LEFT, weight) | arm_of(RIGHT, weight);
    let down = arm_of(UP, weight) | arm_of(DOWN, weight);
    for (i, &c) in cells.iter().enumerate() {
        let before = if i > 0 {
            dir_of(c, cells[i - 1])
        } else {
            into_source
        };
        let after = cells.get(i + 1).map_or(into_target, |&n| dir_of(c, n));
        let arms = arm_of(before, weight) | arm_of(after, weight);
        let glyph = match dotted {
            Some(s) if arms == across => Some(s.h),
            Some(s) if arms == down => Some(s.v),
            _ => glyph_for(arms, glyphs),
        };
        if let Some(glyph) = glyph {
            canvas.draw(c.x, c.y, glyph);
        }
    }
}

/// `drawRule`: a rule across box `r` on row `y`, its ends merged into the box's sides.
pub(crate) fn draw_rule(canvas: &mut Canvas, glyphs: &GlyphSet, r: &CellRect, y: i64) {
    for x in r.x..=r.right() {
        let left = if x > r.x { arm_of(LEFT, 1) } else { 0 };
        let right = if x < r.right() { arm_of(RIGHT, 1) } else { 0 };
        if let Some(glyph) = glyph_for(left | right, glyphs) {
            canvas.draw(x, y, glyph);
        }
    }
}

/// `tee`: where a line leaves a box, on the border cell `into` of `at`. With `merge` (the
/// Unicode set) a stub towards the edge is merged into the border; else, or when nothing
/// merges, the plain tee.
pub(crate) fn tee(
    canvas: &mut Canvas,
    tees: &Sides,
    merge: bool,
    at: Cell,
    into: Dir4,
    weight: u8,
) {
    let x = at.x + DX[usize::from(into)];
    let y = at.y + DY[usize::from(into)];
    let out = opposite(into);
    let fallback = tees[usize::from(out)];
    let stub = glyph_for(arm_of(out, weight), &UNICODE).filter(|_| merge);
    let glyph = match stub {
        None => fallback,
        Some(stub) => match junction(canvas.get(x, y), stub) {
            merged if merged == stub => fallback,
            merged => merged,
        },
    };
    canvas.set(x, y, glyph);
}

/// `textOf`: the text of one line of a label, empty past its last line.
pub(crate) fn text_of(label: &MeasuredLabel, line: usize) -> String {
    label
        .lines
        .get(line)
        .map(|runs| runs.iter().map(|r| r.text.as_str()).collect())
        .unwrap_or_default()
}

/// A label's size in whole cells: its width and height.
pub(crate) fn label_cells(label: &MeasuredLabel) -> (i64, i64) {
    (cell(label.width), cell(label.height))
}

/// `writeLabel`: each line centred in a box `width` wide at `x`, a list left-aligned as one
/// block. `bullet` replaces a list item's own marker (ASCII has no `•`).
pub(crate) fn write_label(
    canvas: &mut Canvas,
    label: &MeasuredLabel,
    x: i64,
    y: i64,
    width: i64,
    bullet: Option<char>,
) {
    for i in 0..label.lines.len() {
        let mut text = text_of(label, i);
        if let (Some(bullet), true) = (bullet, label.left) {
            let rest = text.trim_start();
            if rest.starts_with(['•', '◦']) {
                let at = text.len() - rest.len();
                text.replace_range(at..at + '•'.len_utf8(), bullet.encode_utf8(&mut [0; 4]));
            }
        }
        let at = |v: Option<&f64>| cell(v.copied().unwrap_or(0.0));
        let left = if label.left {
            (width - cell(label.width)).div_euclid(2) + at(label.indents.get(i))
        } else {
            (width - at(label.widths.get(i))).div_euclid(2)
        };
        draw_text(canvas, x + left, y + i as i64, &text);
    }
}

/// `writeCentred`: each line centred on its own.
pub(crate) fn write_centred(
    canvas: &mut Canvas,
    label: &MeasuredLabel,
    x: i64,
    y: i64,
    width: i64,
) {
    for i in 0..label.lines.len() {
        let w = cell(label.widths.get(i).copied().unwrap_or(0.0));
        let left = x + (width - w).div_euclid(2);
        draw_text(canvas, left, y + i as i64, &text_of(label, i));
    }
}

/// `cut`: `text` in at most `width` cells, cut with `mark` when it is longer.
pub(crate) fn cut(text: &str, width: i64, mark: &str, empty_at_zero: bool) -> String {
    if cell_width(text) <= width {
        return text.to_string();
    }
    if empty_at_zero && width <= 0 {
        return String::new();
    }
    let mut out = String::new();
    let mut used = 0;
    for (g, w) in graphemes(text) {
        if used + w > width - 1 {
            break;
        }
        out.push_str(g);
        used += w;
    }
    out.push_str(mark);
    out
}

/// The empty margin [`trimmed`] takes off: the blank rows on top and the common left margin.
pub(crate) fn margins(lines: &[String]) -> (usize, usize) {
    let top = lines.iter().position(|l| !l.is_empty());
    let left = lines
        .iter()
        .filter(|l| !l.is_empty())
        .map(|l| l.bytes().take_while(|&b| b == b' ').count())
        .min();
    (top.unwrap_or(lines.len()), left.unwrap_or(0))
}

/// `trimmed`: a drawing's lines without its empty margin, the blank rows at the ends and the
/// common left margin.
pub(crate) fn trimmed(mut lines: Vec<String>) -> Vec<String> {
    let (top, margin) = margins(&lines);
    lines.drain(..top);
    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    if margin > 0 {
        for line in lines.iter_mut().filter(|l| !l.is_empty()) {
            line.drain(..margin);
        }
    }
    lines
}

/// `sideMarks`: the same mark at the middle of each side.
pub(crate) fn side_marks(mark: char) -> [Option<char>; 4] {
    [Some(mark); 4]
}

/// `boxForm`: the box a shape is drawn with, or `None` when it has no text form of its own.
pub(crate) fn box_form(shape: &str, glyphs: &GlyphSet) -> Option<BoxOptions> {
    let form = |form| BoxOptions {
        form,
        ..BoxOptions::default()
    };
    Some(match shape {
        "rect" => BoxOptions::default(),
        "rounded" | "stadium" | "circle" | "ellipse" => form(BoxShape::Rounded),
        "diam" => BoxOptions {
            marks: side_marks(if glyphs.unicode { '◇' } else { '*' }),
            ..BoxOptions::default()
        },
        "hex" => BoxOptions {
            marks: [None, Some('>'), None, Some('<')],
            ..BoxOptions::default()
        },
        "fr-rect" => form(BoxShape::DoubleSide),
        "cyl" => form(BoxShape::Caps),
        "collapsedGroup" => BoxOptions {
            marker: Some('+'),
            ..BoxOptions::default()
        },
        _ => return None,
    })
}

/// The bullet of a list line as ASCII: `text.replace(/^(\s*)[•◦]/u, '$1-')`.
pub(crate) fn ascii_bullet(line: &str) -> String {
    let body = line.trim_start_matches(is_js_space);
    match body.strip_prefix(['•', '◦']) {
        Some(rest) => format!("{}-{rest}", &line[..line.len() - body.len()]),
        None => line.to_string(),
    }
}
