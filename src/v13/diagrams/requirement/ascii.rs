//! The requirement diagram's text output, `src/ascii.ts` and `src/ascii/draw.ts`: relations
//! with their labels, requirement and element boxes, then the tees and markers.

use super::layout::{layout, BoxView};
use super::RequirementModel;
use crate::v13::core::ascii::{
    cell, draw_box, draw_text, into_side, repair_routes, BoxOptions, Canvas, Cell, CellRect, Dir4,
    GlyphSet, DOWN, RIGHT, UP,
};
use crate::v13::core::pipeline::RenderContext;
use crate::v13::shared::ascii::{
    cell_rect, cells_of, cut, draw_edge_labels, draw_line_cells, draw_rule, finish, tee, text_of,
    text_title, write_centred,
};
use crate::Result;

/// `containsMark`: `⊕`, or `(+)` across the line's end in ASCII.
fn contains_mark(canvas: &mut Canvas, unicode: bool, at: Cell, into: Dir4) {
    if unicode {
        canvas.set(at.x, at.y, '⊕');
        return;
    }
    let x = match into {
        UP | DOWN => at.x - 1,
        RIGHT => at.x - 2,
        _ => at.x,
    };
    draw_text(canvas, x, at.y, "(+)");
}

/// `drawBoxView`.
fn draw_box_view(canvas: &mut Canvas, glyphs: &GlyphSet, view: &BoxView<'_>, r: &CellRect) {
    let mark = if glyphs.unicode { "…" } else { "~" };
    draw_box(canvas, glyphs, r, &BoxOptions::default());
    if let Some(at) = view.divider {
        draw_rule(canvas, glyphs, r, r.y + cell(at));
    }
    for line in &view.lines {
        let y = r.y + cell(line.y);
        if !line.start {
            write_centred(canvas, &line.label, r.x + 1, y, r.width - 2);
            continue;
        }
        for i in 0..line.label.lines.len() {
            let text = cut(&text_of(&line.label, i), line.cuts[i.min(1)], mark, false);
            draw_text(canvas, r.x + cell(line.x), y + i as i64, &text);
        }
    }
}

pub(crate) fn ascii(model: &RequirementModel, ctx: &RenderContext<'_>) -> Result<String> {
    let view = layout(model, ctx);
    let routes = repair_routes(&view.graph, &view.model)?;
    let title = text_title(ctx.title.or(model.title.as_deref()), ctx);
    let glyphs = ctx.ascii.glyphs();
    let mut canvas = Canvas::new();
    let mut ends = Vec::with_capacity(2 * view.relations.len());
    for r in &view.relations {
        let id = &r.relation.ast;
        let (Some(placed), Some(route)) = (view.model.edges.get(id), routes.get(id)) else {
            continue;
        };
        let cells = cells_of(route);
        let (Some(&first), Some(&last)) = (cells.first(), cells.last()) else {
            continue;
        };
        let source = into_side(placed.ports.0);
        let target = into_side(placed.ports.1);
        let dotted = (!r.contains).then_some(&glyphs.dotted);
        draw_line_cells(&mut canvas, glyphs, &cells, source, target, dotted, 1);
        ends.push((r.contains, first, source, true));
        ends.push((r.contains, last, target, false));
    }
    let labels = view.relations.iter();
    let labels = labels.map(|r| (r.relation.ast.as_str(), &r.label));
    draw_edge_labels(&mut canvas, labels, &view.model, &write_centred);
    for b in &view.boxes {
        if let Some(at) = view.model.nodes.get(&b.def.ast) {
            let r = cell_rect(at.x, at.y, at.width, at.height);
            draw_box_view(&mut canvas, glyphs, b, &r);
        }
    }
    for (contains, at, into, source) in ends {
        if source {
            tee(&mut canvas, &glyphs.tee, glyphs.unicode, at, into, 1);
            if contains {
                contains_mark(&mut canvas, glyphs.unicode, at, into);
            }
        } else if !contains {
            canvas.set(at.x, at.y, glyphs.head[usize::from(into)]);
        }
    }
    finish(&canvas, title.as_ref(), ctx.ascii.max_width)
}
