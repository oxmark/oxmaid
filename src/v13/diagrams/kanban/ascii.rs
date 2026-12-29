//! The kanban board's text output, `src/ascii/draw.ts`: a frame per column with its title in the
//! top border, a box per card, and the priority as the card's left edge (and a tag in ASCII).

use super::layout::{layout, KanbanLayout};
use super::KanbanModel;
use crate::v13::core::ascii::{
    arm_of, draw_box, draw_text, glyph_for, BoxOptions, Canvas, CellRect, GlyphSet, DOWN, RIGHT, UP,
};
use crate::v13::core::pipeline::RenderContext;
use crate::v13::shared::ascii::{ascii_bullet, finish, text_of};
use crate::v13::shared::layout::{PlacedLabel, Rect};
use crate::Result;

/// `SLACK`: what floating point may take off a whole cell.
const SLACK: f64 = 1e-9;

fn at(v: f64, origin: f64) -> i64 {
    (v - origin + SLACK).floor() as i64
}

/// `cellRect`.
fn cell_rect(r: &Rect, layout: &KanbanLayout) -> CellRect {
    let o = &layout.bounds;
    let x = at(r.x, o.x);
    let y = at(r.y, o.y);
    CellRect::new(
        x,
        y,
        at(r.x + r.width, o.x) - x,
        at(r.y + r.height, o.y) - y,
    )
}

#[derive(Clone, Copy, PartialEq)]
enum Align {
    Left,
    Right,
    Centre(i64),
}

fn write_label(
    canvas: &mut Canvas,
    label: &PlacedLabel,
    x: i64,
    y: i64,
    glyphs: &GlyphSet,
    align: Align,
) {
    let text = &label.text;
    for i in 0..text.lines.len() {
        let mut line = text_of(text, i);
        if !glyphs.unicode && text.left {
            line = ascii_bullet(&line);
        }
        let width = text.widths.get(i).copied().unwrap_or(0.0) as i64;
        let line_x = match align {
            Align::Right if !text.left => x + text.width as i64 - width,
            Align::Centre(room) if !text.left => x + (room - width).div_euclid(2),
            _ => x + text.indents.get(i).copied().unwrap_or(0.0) as i64,
        };
        draw_text(canvas, line_x, y + i as i64, &line);
    }
}

/// `priorityEdge`.
fn priority_edge(canvas: &mut Canvas, glyphs: &GlyphSet, r: &CellRect, priority: &str) {
    let (tag, heavy) = match priority {
        "Very High" => ("[!!]", true),
        "High" => ("[!]", true),
        "Low" => ("[-]", false),
        _ => ("[--]", false),
    };
    let bottom = r.y + r.height - 1;
    let side = if heavy {
        glyphs.thick.v
    } else {
        glyphs.dotted.v
    };
    for j in r.y + 1..bottom {
        canvas.set(r.x, j, side);
    }
    if glyphs.unicode {
        if heavy {
            for (y, d) in [(r.y, DOWN), (bottom, UP)] {
                if let Some(g) = glyph_for(arm_of(d, 2) | arm_of(RIGHT, 1), glyphs) {
                    canvas.set(r.x, y, g);
                }
            }
        }
        return;
    }
    let room = r.width - 2;
    let len = tag.len() as i64;
    if room >= len + 2 {
        draw_text(canvas, r.x + 2, r.y, tag);
    } else if room >= len {
        draw_text(canvas, r.x + 1, r.y, tag);
    }
}

pub(crate) fn ascii(model: &KanbanModel, ctx: &RenderContext<'_>) -> Result<String> {
    let layout = layout(model, ctx);
    let glyphs = ctx.ascii.glyphs();
    let mut canvas = Canvas::new();
    let (ox, oy) = (layout.bounds.x, layout.bounds.y);
    for column in &layout.columns {
        draw_box(
            &mut canvas,
            glyphs,
            &cell_rect(&column.rect, &layout),
            &BoxOptions::default(),
        );
    }
    for card in &layout.cards {
        let r = cell_rect(&card.rect, &layout);
        draw_box(&mut canvas, glyphs, &r, &BoxOptions::default());
        if let Some(bar) = &card.bar {
            priority_edge(&mut canvas, glyphs, &r, &bar.priority);
        }
    }
    for column in &layout.columns {
        let Some(title) = &column.title else { continue };
        let r = cell_rect(&column.rect, &layout);
        let y = at(title.y, oy);
        let first = title.text.widths.first().copied().unwrap_or(0.0) as i64;
        let x = if title.text.left {
            at(title.x, ox)
        } else {
            r.x + (r.width - first).div_euclid(2)
        };
        if y == r.y {
            canvas.set(x - 1, y, ' ');
            canvas.set(x + first, y, ' ');
        }
        let (from, align) = if title.text.left {
            (x, Align::Left)
        } else {
            (r.x, Align::Centre(r.width))
        };
        write_label(&mut canvas, title, from, y, glyphs, align);
    }
    for card in &layout.cards {
        for (label, align) in [
            (&card.title, Align::Left),
            (&card.ticket, Align::Left),
            (&card.assignee, Align::Right),
        ] {
            if let Some(l) = label {
                write_label(&mut canvas, l, at(l.x, ox), at(l.y, oy), glyphs, align);
            }
        }
    }
    finish(&canvas, None, ctx.ascii.max_width)
}
