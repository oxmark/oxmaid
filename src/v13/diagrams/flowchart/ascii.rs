//! The flowchart's text output, `src/ascii.ts` and `src/ascii/{draw,shapes}.ts`: groups
//! outermost first with the title on the top border, then edges and their heads, edge labels,
//! node boxes, and tees where edges leave a box.

use super::parser::FlowModel;
use super::prepare::{prepare, BlockView, NodeView};
use crate::v13::core::ascii::{
    draw_box, into_side, repair_routes, BoxOptions, Canvas, Cell, CellRect, Dir4, GlyphSet,
};
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::text::MeasuredLabel;
use crate::v13::layout::text_layout;
use crate::v13::shared::ascii::{
    box_form, cell_rect, cells_of, draw_block, draw_edge_labels, draw_folded, draw_frames_with,
    draw_line_cells, draw_markers, finish, list_writer, on_frame, tee, text_title, write_box_label,
    EdgeEnd,
};
use crate::Result;

struct End<'a> {
    at: EdgeEnd<'a>,
    marker: &'static str,
    weight: u8,
}

/// `markerGlyph`: the glyph an end's marker puts in its cell, if any.
fn marker_glyph(glyphs: &GlyphSet, marker: &str, into: Dir4) -> Option<char> {
    match marker {
        "arrow_point" => Some(glyphs.head[usize::from(into)]),
        "arrow_circle" => Some(glyphs.circle),
        "arrow_cross" => Some(glyphs.cross),
        _ => None,
    }
}

/// `titleGaps`: the border cells beside a group title's first line as written, not the whole
/// block: a wider line below it would otherwise leave a gap beside a corner.
fn title_gaps(label: &MeasuredLabel, at: &CellRect) -> [Cell; 2] {
    let first = label.widths.first().map_or(at.width, |&w| w as i64);
    let left = label.left;
    let own = if left { label.width as i64 } else { first };
    let block = at.x + (at.width - own).div_euclid(2);
    let indent = label.indents.first().map_or(0, |&i| i as i64);
    let x = if left { block + indent } else { block };
    [Cell::new(x - 1, at.y), Cell::new(block + first, at.y)]
}

/// `textForm`: images and icons keep their label in a plain box, as a shape without a form.
fn text_form(n: &NodeView<'_>, glyphs: &GlyphSet) -> BoxOptions {
    if matches!(n.shape, "img" | "icon") {
        return BoxOptions::default();
    }
    box_form(n.shape, glyphs).unwrap_or_default()
}

pub(crate) fn ascii(model: &FlowModel, ctx: &RenderContext<'_>) -> Result<String> {
    let flow = prepare(model, ctx);
    let layout = text_layout(ctx, &flow.graph);
    let routes = repair_routes(&flow.graph, &layout)?;
    let title = text_title(ctx.title, ctx);
    let glyphs = ctx.ascii.glyphs();
    let write = list_writer(glyphs);
    let mut canvas = Canvas::new();
    let groups = flow.groups.iter().map(|&k| &flow.views[k]);
    let gaps = draw_frames_with(
        &mut canvas,
        glyphs,
        groups.map(|g| (g.id, &g.label)),
        &layout,
        &write,
        title_gaps,
    );

    let mut ends = Vec::with_capacity(2 * flow.edges.len());
    for e in &flow.edges {
        let (Some(placed), Some(route)) = (layout.edges.get(&e.id), routes.get(&e.id)) else {
            continue;
        };
        if e.edge.stroke == "invisible" {
            continue;
        }
        let cells = cells_of(route);
        let (Some(&first), Some(&last)) = (cells.first(), cells.last()) else {
            continue;
        };
        let weight = if e.edge.stroke == "thick" { 2 } else { 1 };
        let dotted = (e.edge.stroke == "dotted").then_some(&glyphs.dotted);
        let source = into_side(placed.ports.0);
        let target = into_side(placed.ports.1);
        draw_line_cells(&mut canvas, glyphs, &cells, source, target, dotted, weight);
        for (at, cell, into, marker) in [
            (&e.source, first, source, e.start),
            (&e.target, last, target, e.end),
        ] {
            ends.push(End {
                at: EdgeEnd { at, cell, into },
                marker,
                weight,
            });
        }
    }
    draw_markers(
        &mut canvas,
        glyphs,
        &ends,
        &layout,
        &gaps,
        |e| e.at.clone(),
        |e, into| marker_glyph(glyphs, e.marker, into),
    );
    let labels = flow.edges.iter().map(|e| (e.id.as_str(), &e.label));
    draw_edge_labels(&mut canvas, labels, &layout, &write);

    for &k in &flow.nodes {
        let n = &flow.views[k];
        let Some(b) = layout.nodes.get(n.id) else {
            continue;
        };
        let r = cell_rect(b.x, b.y, b.width, b.height);
        match &n.block {
            Some(BlockView::Folded(fold)) => {
                draw_folded(&mut canvas, glyphs, &n.label, fold, &r, &write);
            }
            Some(BlockView::Text(inner)) => {
                draw_block(&mut canvas, glyphs, &n.label, inner, &r, &write);
            }
            _ => {
                draw_box(&mut canvas, glyphs, &r, &text_form(n, glyphs));
                write_box_label(&mut canvas, &n.label, &r, &write);
            }
        }
    }
    for end in &ends {
        if marker_glyph(glyphs, end.marker, end.at.into).is_none() && !on_frame(&layout, &end.at) {
            let EdgeEnd { cell, into, .. } = end.at;
            tee(
                &mut canvas,
                &glyphs.tee,
                glyphs.unicode,
                cell,
                into,
                end.weight,
            );
        }
    }
    finish(&canvas, title.as_ref(), ctx.ascii.max_width)
}
