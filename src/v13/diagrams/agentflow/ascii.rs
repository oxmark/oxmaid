//! The agentflow's text output, `src/ascii.ts` and `src/ascii/{draw,shapes}.ts`: flows
//! outermost first, each a frame with its title on the top border, then edges and their heads,
//! edge labels, node boxes, and tees where edges leave a box.

use super::layout::lay_out;
use super::model::{AfShape, AgentflowModel};
use crate::v13::core::ascii::{
    draw_box, into_side, repair_routes, BoxOptions, Canvas, Dir4, GlyphSet,
};
use crate::v13::core::pipeline::RenderContext;
use crate::v13::shared::ascii::{
    box_form, cell_rect, cells_of, draw_edge_labels, draw_frames, draw_line_cells, draw_markers,
    finish, list_writer, on_frame, tee, text_title, write_box_label, EdgeEnd,
};
use crate::Result;

/// `markerGlyph`: `-->` a head, `--x` a cross.
fn marker_glyph(glyphs: &GlyphSet, marker: &str, into: Dir4) -> Option<char> {
    match marker {
        "arrow_point" => Some(glyphs.head[usize::from(into)]),
        "arrow_cross" => Some(glyphs.cross),
        _ => None,
    }
}

/// `textForm`: a box per shape. An input has a slant at each side's middle.
fn text_form(shape: AfShape, glyphs: &GlyphSet) -> BoxOptions {
    match shape {
        AfShape::LeanR => BoxOptions {
            marks: [None, Some('/'), None, Some('/')],
            ..Default::default()
        },
        AfShape::LinDoc => BoxOptions::default(),
        _ => box_form(shape.name(), glyphs).unwrap_or_default(),
    }
}

pub(crate) fn ascii(model: &AgentflowModel, ctx: &RenderContext<'_>) -> Result<String> {
    let (prepared, layout) = lay_out(model, ctx);
    let routes = repair_routes(&prepared.graph, &layout)?;
    let title = text_title(ctx.title.or(model.title.as_deref()), ctx);
    let glyphs = ctx.ascii.glyphs();
    let write = list_writer(glyphs);
    let mut canvas = Canvas::new();
    let groups = prepared.groups.iter().map(|g| (g.id, &g.label));
    let gaps = draw_frames(&mut canvas, glyphs, groups, &layout, &write);

    let mut ends: Vec<(EdgeEnd<'_>, &'static str)> = Vec::with_capacity(2 * prepared.edges.len());
    for e in &prepared.edges {
        let (Some(placed), Some(route)) = (layout.edges.get(&e.id), routes.get(&e.id)) else {
            continue;
        };
        let cells = cells_of(route);
        let (Some(&first), Some(&last)) = (cells.first(), cells.last()) else {
            continue;
        };
        let dotted = (e.edge.stroke == "dotted").then_some(&glyphs.dotted);
        let source = into_side(placed.ports.0);
        let target = into_side(placed.ports.1);
        draw_line_cells(&mut canvas, glyphs, &cells, source, target, dotted, 1);
        for (at, cell, into, marker) in [
            (&e.source, first, source, e.start),
            (&e.target, last, target, e.end),
        ] {
            ends.push((EdgeEnd { at, cell, into }, marker));
        }
    }
    draw_markers(
        &mut canvas,
        glyphs,
        &ends,
        &layout,
        &gaps,
        |(end, _)| end.clone(),
        |(_, marker), into| marker_glyph(glyphs, marker, into),
    );
    let labels = prepared.edges.iter().map(|e| (e.id.as_str(), &e.label));
    draw_edge_labels(&mut canvas, labels, &layout, &write);

    for n in &prepared.nodes {
        let Some(b) = layout.nodes.get(n.id) else {
            continue;
        };
        let r = cell_rect(b.x, b.y, b.width, b.height);
        draw_box(&mut canvas, glyphs, &r, &text_form(n.shape, glyphs));
        if n.shape == AfShape::LinDoc {
            // A refdoc's folded corner.
            let fold = if glyphs.unicode { '╲' } else { '\\' };
            canvas.set(r.right(), r.y, fold);
        }
        write_box_label(&mut canvas, &n.label, &r, &write);
    }
    for (end, marker) in &ends {
        if marker_glyph(glyphs, marker, end.into).is_none() && !on_frame(&layout, end) {
            tee(
                &mut canvas,
                &glyphs.tee,
                glyphs.unicode,
                end.cell,
                end.into,
                1,
            );
        }
    }
    finish(&canvas, title.as_ref(), ctx.ascii.max_width)
}
