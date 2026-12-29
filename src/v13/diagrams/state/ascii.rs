//! The state diagram's text output, `src/ascii.ts` and `src/ascii/nodes.ts`: composites with
//! their region dividers, transitions, labels, state boxes and tees.

use super::layout::{layout_state, NodeView, Shape, StateLayout};
use super::StateModel;
use crate::v13::core::ascii::{
    cell, draw_box, draw_frame, into_side, opposite, repair_routes, BoxOptions, Canvas, CellRect,
    GlyphSet,
};
use crate::v13::core::layout::types::{IdMap, LayoutModel, Side};
use crate::v13::core::pipeline::RenderContext;
use crate::v13::shared::ascii::{
    cell_rect, cells_of, clear_gaps, draw_block, draw_edge_labels, draw_folded, draw_frames,
    draw_line_cells, draw_rule, finish, list_writer, on_frame, tee, text_title, write_box_label,
    EdgeEnd, LabelWriter,
};
use crate::Result;

/// `dividers`: the dotted lines between a composite's regions.
fn dividers(canvas: &mut Canvas, glyphs: &GlyphSet, s: &StateLayout) {
    for d in &s.dividers {
        let Some(g) = s.model.groups.get(&d.composite) else {
            continue;
        };
        let r = cell_rect(g.x, g.y, g.width, g.height);
        if d.x1 == d.x2 {
            for y in (r.y + 1).max(cell(d.y1))..=(r.bottom() - 1).min(cell(d.y2)) {
                canvas.draw(cell(d.x1), y, glyphs.dotted.v);
            }
        } else {
            for x in (r.x + 1).max(cell(d.x1))..=(r.right() - 1).min(cell(d.x2)) {
                canvas.draw(x, cell(d.y1), glyphs.dotted.h);
            }
        }
    }
}

/// `clearTitlePorts`: a transition leaving a composite through its title needs an uninterrupted
/// border, so that title goes to the first padding row.
fn clear_title_ports(s: &mut StateLayout) {
    let labels: std::collections::HashMap<&str, _> =
        s.groups.iter().map(|g| (g.id.as_str(), &g.label)).collect();
    for e in &s.edges {
        let Some(edge) = s.model.edges.get(&e.id) else {
            continue;
        };
        let (Some(port), Side::Top) = (edge.points.first(), edge.ports.0) else {
            continue;
        };
        let Some(label) = labels.get(e.source.as_str()) else {
            continue;
        };
        let Some(group) = s.model.groups.get_mut(&e.source) else {
            continue;
        };
        let r = cell_rect(group.title.x, group.title.y, label.width, label.height);
        let over = port.x >= r.x as f64 && port.x < (r.x + r.width) as f64;
        if r.y == cell(port.y) + 1 && over {
            group.title.y += 1.0;
        }
    }
}

fn draw_node(
    canvas: &mut Canvas,
    glyphs: &GlyphSet,
    n: &NodeView,
    r: &CellRect,
    write: LabelWriter<'_>,
    ctx: &RenderContext<'_>,
) {
    if let Some(fold) = &n.fold {
        draw_folded(canvas, glyphs, &n.label, fold, r, write);
        return;
    }
    if n.shape == Shape::Embed {
        if let Some(inner) = ctx.embed_text(&n.id) {
            draw_block(canvas, glyphs, &n.label, inner, r, write);
            return;
        }
    }
    if n.shape == Shape::Note {
        draw_frame(canvas, &glyphs.dotted, r);
    } else {
        draw_box(canvas, glyphs, r, &BoxOptions::default());
    }
    let dot = match (n.shape, glyphs.unicode) {
        (Shape::Start, true) => Some('●'),
        (Shape::Start, false) => Some('*'),
        (Shape::End, true) => Some('◎'),
        (Shape::End, false) => Some('@'),
        _ => None,
    };
    if let Some(dot) = dot {
        canvas.set(r.x + r.width / 2, r.y + r.height / 2, dot);
        return;
    }
    let Some(rows) = &n.rows else {
        write_box_label(canvas, &n.label, r, write);
        return;
    };
    let lines = n.label.lines.len() as i64;
    let y = r.y + (r.height - lines - 1 - rows.lines.len() as i64).div_euclid(2);
    write(canvas, &n.label, r.x + 1, y, r.width - 2);
    draw_rule(canvas, glyphs, r, y + lines);
    write(canvas, rows, r.x + 1, y + lines + 1, r.width - 2);
}

pub(crate) fn ascii(model: &StateModel, ctx: &RenderContext<'_>) -> Result<String> {
    let mut s = layout_state(model, ctx);
    clear_title_ports(&mut s);
    let glyphs = ctx.ascii.glyphs();
    let write = list_writer(glyphs);
    let mut canvas = Canvas::with_max(ctx.limits.max_layout_work);
    let frames = s.groups.iter().filter(|g| !g.region);
    let frames = frames.map(|g| (g.id.as_str(), &g.label));
    let gaps = draw_frames(&mut canvas, glyphs, frames, &s.model, &write);
    dividers(&mut canvas, glyphs, &s);

    // Dividers mark concurrency: a transition can run through a region boundary.
    let routes = if s.regions.is_empty() {
        repair_routes(&s.graph, &s.model)?
    } else {
        let mut groups = IdMap::with_capacity(s.model.groups.len());
        for (id, g) in s.model.groups.iter() {
            if !s.regions.iter().any(|(_, r)| r.iter().any(|r| r == id)) {
                groups.set(id, *g);
            }
        }
        let framed = LayoutModel {
            groups,
            ..s.model.clone()
        };
        repair_routes(&s.graph, &framed)?
    };
    let mut ends = Vec::with_capacity(s.edges.len());
    for e in &s.edges {
        let (Some(placed), Some(route)) = (s.model.edges.get(&e.id), routes.get(&e.id)) else {
            continue;
        };
        let cells = cells_of(route);
        let (Some(&first), Some(&last)) = (cells.first(), cells.last()) else {
            continue;
        };
        let source = into_side(placed.ports.0);
        let target = into_side(placed.ports.1);
        let dotted = e.note.then_some(&glyphs.dotted);
        draw_line_cells(&mut canvas, glyphs, &cells, source, target, dotted, 1);
        ends.push(EdgeEnd {
            at: &e.source,
            cell: first,
            into: source,
        });
        let end = EdgeEnd {
            at: &e.target,
            cell: last,
            into: target,
        };
        if e.note {
            ends.push(end);
        } else {
            let into = if on_frame(&s.model, &end) {
                opposite(target)
            } else {
                target
            };
            canvas.set(last.x, last.y, glyphs.head[usize::from(into)]);
        }
    }
    clear_gaps(&mut canvas, glyphs, &gaps);
    let labels = s.edges.iter().map(|e| (e.id.as_str(), &e.label));
    draw_edge_labels(&mut canvas, labels, &s.model, &write);
    for n in &s.nodes {
        if let Some(b) = s.model.nodes.get(&n.id) {
            let r = cell_rect(b.x, b.y, b.width, b.height);
            draw_node(&mut canvas, glyphs, n, &r, &write, ctx);
        }
    }
    for end in &ends {
        if !on_frame(&s.model, end) {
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
    let title = text_title(model.title.as_deref(), ctx);
    finish(&canvas, title.as_ref(), ctx.ascii.max_width)
}
