//! The ER diagram's text output, `src/ascii.ts` and `src/ascii/draw.ts`: subgraph frames,
//! relationship lines (solid when identifying, dotted otherwise), their labels, entity tables,
//! then the tees and the crow's-foot marks at each end.

use super::layout::{layout, EntityView};
use super::{Cardinality, ErModel};
use crate::v13::core::ascii::{
    arm_of, cell, draw_box, draw_text, glyph_for, into_side, opposite, repair_routes, BoxOptions,
    Canvas, Cell, CellRect, Dir4, GlyphSet, DOWN, LEFT, RIGHT, UP,
};
use crate::v13::core::pipeline::RenderContext;
use crate::v13::shared::ascii::{
    cell_rect, cells_of, clear_gaps, draw_edge_labels, draw_frames, draw_line_cells, draw_rule,
    finish, on_frame, tee, text_of, text_title, write_box_label, write_centred, EdgeEnd,
};
use crate::Result;

struct End<'a> {
    at: EdgeEnd<'a>,
    /// The cell before the end on the line, unless that is the other end's.
    before: Option<Cell>,
    cardinality: Cardinality,
}

/// `marks`: a bar or crow's foot next to the box, then a bar or ring.
fn marks(glyphs: &GlyphSet, kind: Cardinality, into: Dir4) -> (char, Option<char>) {
    let c = &glyphs.cardinality;
    let across = if into == LEFT || into == RIGHT {
        c.bar_h
    } else {
        c.bar_v
    };
    let many = c.many[usize::from(into)];
    match kind {
        Cardinality::OnlyOne => (across, Some(across)),
        Cardinality::ZeroOrOne => (across, Some(c.ring)),
        Cardinality::OneOrMore => (many, Some(across)),
        Cardinality::ZeroOrMore => (many, Some(c.ring)),
        Cardinality::MdParent => (c.parent, None),
    }
}

/// `drawEntity`: with attributes, a rule under the name, the column dividers and one row per
/// attribute, its text `pad` cells in from its divider.
fn draw_entity(
    canvas: &mut Canvas,
    glyphs: &GlyphSet,
    view: &EntityView<'_>,
    r: &CellRect,
    pad: i64,
) {
    draw_box(canvas, glyphs, r, &BoxOptions::default());
    if view.columns.is_empty() {
        write_box_label(canvas, &view.label, r, &write_centred);
        return;
    }
    let top = r.y + cell(view.header.at);
    write_centred(canvas, &view.label, r.x + 1, top, r.width - 2);
    let rule = top + cell(view.header.size);
    draw_rule(canvas, glyphs, r, rule);
    for col in view.columns.iter().skip(1).filter(|c| c.size != 0.0) {
        let x = r.x + cell(col.at) - 1;
        for y in rule..=r.bottom() {
            let up = if y > rule { arm_of(UP, 1) } else { 0 };
            let down = if y < r.bottom() { arm_of(DOWN, 1) } else { 0 };
            if let Some(glyph) = glyph_for(up | down, glyphs) {
                canvas.draw(x, y, glyph);
            }
        }
    }
    for row in &view.rows {
        for (label, col) in row.cells.iter().zip(&view.columns) {
            if col.size == 0.0 {
                continue;
            }
            for i in 0..label.lines.len() {
                let y = r.y + cell(row.band.at) + i as i64;
                draw_text(canvas, r.x + cell(col.at) + pad, y, &text_of(label, i));
            }
        }
    }
}

pub(crate) fn ascii(model: &ErModel, ctx: &RenderContext<'_>) -> Result<String> {
    let er = layout(model, ctx);
    let routes = repair_routes(&er.graph, &er.model)?;
    let title = text_title(ctx.title, ctx);
    let glyphs = ctx.ascii.glyphs();
    let mut canvas = Canvas::new();
    let groups = er.groups.iter().map(|g| (g.subgraph.id.as_str(), &g.label));
    let gaps = draw_frames(&mut canvas, glyphs, groups, &er.model, &write_centred);

    let mut ends: Vec<End<'_>> = Vec::with_capacity(2 * er.edges.len());
    for e in &er.edges {
        let rel = e.relationship;
        let (Some(placed), Some(route)) = (er.model.edges.get(&rel.id), routes.get(&rel.id)) else {
            continue;
        };
        let cells = cells_of(route);
        let n = cells.len();
        if n == 0 {
            continue;
        }
        let source = into_side(placed.ports.0);
        let target = into_side(placed.ports.1);
        let dotted = (!rel.identifying).then_some(&glyphs.dotted);
        draw_line_cells(&mut canvas, glyphs, &cells, source, target, dotted, 1);
        // Not the other end's cell on a two-cell line.
        let long = n > 2;
        for (at, i, before, into, cardinality) in [
            (&e.source, 0, 1, source, rel.from.cardinality),
            (&e.target, n - 1, n.max(2) - 2, target, rel.to.cardinality),
        ] {
            ends.push(End {
                at: EdgeEnd {
                    at,
                    cell: cells[i],
                    into,
                },
                before: long.then(|| cells[before]),
                cardinality,
            });
        }
    }
    clear_gaps(&mut canvas, glyphs, &gaps);
    let labels = er.edges.iter();
    let labels = labels.map(|e| (e.relationship.id.as_str(), &e.label));
    draw_edge_labels(&mut canvas, labels, &er.model, &write_centred);

    let pad = cell(ctx.units.builder.node_pad.0);
    for view in &er.entities {
        if let Some(b) = er.model.nodes.get(&view.entity.id) {
            let r = cell_rect(b.x, b.y, b.width, b.height);
            draw_entity(&mut canvas, glyphs, view, &r, pad);
        }
    }
    // An end on a group's frame is reached from inside the group: the line already joins the
    // frame, and its marks face the other way.
    for end in &ends {
        let EdgeEnd { cell, into, .. } = end.at;
        let framed = on_frame(&er.model, &end.at);
        if !framed {
            tee(&mut canvas, &glyphs.tee, glyphs.unicode, cell, into, 1);
        }
        let into = if framed { opposite(into) } else { into };
        let (near, far) = marks(glyphs, end.cardinality, into);
        canvas.set(cell.x, cell.y, near);
        if let (Some(far), Some(b)) = (far, end.before) {
            canvas.set(b.x, b.y, far);
        }
    }
    finish(&canvas, title.as_ref(), ctx.ascii.max_width)
}
