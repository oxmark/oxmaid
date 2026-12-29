//! The usecase diagram's text output, `src/ascii.ts` and `src/ascii/draw.ts`: boundaries,
//! relationships and their labels, actors as stick figures, use cases, notes and JSON tables,
//! then the markers.

use super::layout::{layout, MarkerType, NodeView, Prepared, ViewKind};
use super::UsecaseModel;
use crate::v13::core::ascii::{
    arm_of, cell, draw_box, draw_text, glyph_for, into_side, repair_routes, BoxOptions, BoxShape,
    Canvas, Cell, CellRect, Dir4, GlyphSet, DOWN, DX, DY, LEFT, RIGHT, UP,
};
use crate::v13::core::layout::types::IdMap;
use crate::v13::core::pipeline::RenderContext;
use crate::v13::shared::ascii::{
    cell_rect, cells_of, clear_gaps, draw_edge_labels, draw_frames, draw_line_cells, draw_rule,
    finish, list_writer, tee, text_of, text_title, write_box_label, LabelWriter,
};
use crate::Result;

const FIGURE: [&str; 3] = [" O ", "/|\\", "/ \\"];

#[derive(Clone, Copy)]
struct End<'a> {
    node: &'a str,
    cell: Cell,
    /// The cell before it on the line, unless that is the other end's.
    before: Option<Cell>,
    into: Dir4,
    marker: MarkerType,
    dotted: bool,
}

/// `drawMarker`.
fn draw_marker(canvas: &mut Canvas, glyphs: &GlyphSet, end: &End<'_>) {
    let into = usize::from(end.into);
    let glyph = match end.marker {
        MarkerType::None => return,
        MarkerType::Point => glyphs.head[into],
        MarkerType::Circle => glyphs.circle,
        MarkerType::Cross => glyphs.cross,
        MarkerType::Extension if glyphs.unicode => ['△', '▷', '▽', '◁'][into],
        MarkerType::Extension => glyphs.head[into],
    };
    canvas.set(end.cell.x, end.cell.y, glyph);
    // In ASCII a generalization's head has a base across the line, `|>`.
    if end.marker != MarkerType::Extension || glyphs.unicode {
        return;
    }
    let Some(b) = end.before else { return };
    if b.x + DX[into] == end.cell.x && b.y + DY[into] == end.cell.y {
        let across = if end.into == LEFT || end.into == RIGHT {
            glyphs.solid.v
        } else {
            glyphs.solid.h
        };
        canvas.set(b.x, b.y, across);
    }
}

/// `runOnToActor`: a sideways line runs on through an actor's blank cells to what it shows on
/// that row.
fn run_on_to_actor<'a>(
    canvas: &mut Canvas,
    glyphs: &GlyphSet,
    mut end: End<'a>,
    r: &CellRect,
) -> End<'a> {
    let y = end.cell.y;
    let sideways = end.into == LEFT || end.into == RIGHT;
    if !sideways || (r.x..=r.right()).all(|x| canvas.get(x, y) == ' ') {
        return end;
    }
    let dx = DX[usize::from(end.into)];
    let stroke = if end.dotted {
        &glyphs.dotted
    } else {
        &glyphs.solid
    };
    while (r.x..=r.right()).contains(&(end.cell.x + dx)) && canvas.get(end.cell.x + dx, y) == ' ' {
        end.before = Some(end.cell);
        end.cell.x += dx;
        canvas.set(end.cell.x, y, stroke.h);
    }
    end
}

fn draw_node(
    canvas: &mut Canvas,
    glyphs: &GlyphSet,
    v: &NodeView,
    r: &CellRect,
    pad: i64,
    write: LabelWriter<'_>,
) {
    match &v.kind {
        ViewKind::Actor {
            label,
            stereotype,
            glyph_top,
            stereotype_top,
            label_top,
        } => {
            let top = r.y + (r.height - cell(v.height)).div_euclid(2);
            let figure = r.x + cell((r.width - 3) as f64 / 2.0);
            for (i, row) in (0..).zip(FIGURE) {
                draw_text(canvas, figure, top + cell(*glyph_top) + i, row);
            }
            if let Some(s) = stereotype {
                write(canvas, s, r.x, top + cell(*stereotype_top), r.width);
            }
            write(canvas, label, r.x, top + cell(*label_top), r.width);
        }
        ViewKind::UseCase {
            ellipse,
            label,
            stereotype,
            stereotype_gap,
            block,
        } => {
            let form = if *ellipse {
                BoxShape::Rounded
            } else {
                BoxShape::default()
            };
            let form = BoxOptions {
                form,
                ..Default::default()
            };
            draw_box(canvas, glyphs, r, &form);
            let sides = if *ellipse { ('(', ')') } else { ('[', ']') };
            let height = cell(block.height);
            let mut y = r.y + (r.height - height).div_euclid(2);
            for y in y..y + height.max(1) {
                canvas.set(r.x, y, sides.0);
                canvas.set(r.right(), y, sides.1);
            }
            if let Some(s) = stereotype {
                write(canvas, s, r.x + 1, y, r.width - 2);
                y += cell(s.height + stereotype_gap);
            }
            write(canvas, label, r.x + 1, y, r.width - 2);
        }
        ViewKind::Note { label, .. } => {
            draw_box(canvas, glyphs, r, &BoxOptions::default());
            write_box_label(canvas, label, r, write);
        }
        ViewKind::Json {
            title,
            title_height,
            key_width,
            rows,
            ..
        } => {
            draw_box(canvas, glyphs, r, &BoxOptions::default());
            let top = r.y + (r.height - cell(v.height)).div_euclid(2);
            let rule = top + 1 + cell(*title_height);
            let title_top = top + 1 + cell(((title_height - title.height) / 2.0).floor());
            write(canvas, title, r.x + 1, title_top, r.width - 2);
            if rows.is_empty() {
                return;
            }
            draw_rule(canvas, glyphs, r, rule);
            let divider = r.x + 1 + cell(*key_width);
            for y in rule..=r.bottom() {
                let up = if y > rule { arm_of(UP, 1) } else { 0 };
                let down = if y < r.bottom() { arm_of(DOWN, 1) } else { 0 };
                if let Some(glyph) = glyph_for(up | down, glyphs) {
                    canvas.draw(divider, y, glyph);
                }
            }
            for row in rows {
                let inset = ((row.height - row.key.height.max(1.0)) / 2.0).floor();
                let y = top + cell(row.top + inset);
                for (label, x) in [(&row.key, r.x + 1), (&row.value, divider + 1)] {
                    for i in 0..label.lines.len() {
                        draw_text(canvas, x + pad, y + i as i64, &text_of(label, i));
                    }
                }
            }
        }
    }
}

/// `overhang`: how far the drawing reaches left of and above the origin.
fn overhang(view: &Prepared, routes: &IdMap<Vec<Cell>>) -> (i64, i64) {
    let (mut x, mut y) = (0, 0);
    let mut see = |cx: i64, cy: i64| {
        x = x.min(cx);
        y = y.min(cy);
    };
    let layout = &view.layout;
    for b in layout.nodes.values() {
        let r = cell_rect(b.x, b.y, b.width, b.height);
        see(r.x, r.y);
    }
    for b in layout.groups.values() {
        let r = cell_rect(b.x, b.y, b.width, b.height);
        see(r.x, r.y);
    }
    for c in routes.values().flatten() {
        see(c.x, c.y);
    }
    for e in &view.edges {
        let at = layout.edges.get(&e.id).and_then(|p| p.label);
        if let (Some(at), Some(label)) = (at, &e.label) {
            let r = cell_rect(at.x, at.y, label.width, label.height.max(1.0));
            see(r.x - 1, r.y);
        }
    }
    (-x, -y)
}

pub(crate) fn ascii(model: &UsecaseModel, ctx: &RenderContext<'_>) -> Result<String> {
    let view = layout(model, ctx);
    let layout = &view.layout;
    let routes = repair_routes(&view.graph, layout)?;
    let title = text_title(ctx.title.or(model.title.as_deref()), ctx);
    let glyphs = ctx.ascii.glyphs();
    let write = list_writer(glyphs);
    let mut canvas = Canvas::with_max(ctx.limits.max_layout_work);
    let (dx, dy) = overhang(&view, &routes);
    canvas.shift(dx, dy);
    let frames = model.boundary_ast.iter().zip(&view.boundaries);
    let frames = frames.map(|(id, g)| (id.as_str(), &g.label));
    let gaps = draw_frames(&mut canvas, glyphs, frames, layout, &write);

    let mut ends: Vec<End<'_>> = Vec::with_capacity(2 * view.edges.len());
    for e in &view.edges {
        let (Some(placed), Some(route)) = (layout.edges.get(&e.id), routes.get(&e.id)) else {
            continue;
        };
        let cells = cells_of(route);
        let n = cells.len();
        if n == 0 {
            continue;
        }
        let source = into_side(placed.ports.0);
        let target = into_side(placed.ports.1);
        let dotted = e.dotted.then_some(&glyphs.dotted);
        draw_line_cells(&mut canvas, glyphs, &cells, source, target, dotted, 1);
        for (node, i, before, into, marker) in [
            (&e.source, 0, 1, source, e.start),
            (&e.target, n - 1, n.max(2) - 2, target, e.end),
        ] {
            ends.push(End {
                node,
                cell: cells[i],
                before: (n > 2).then(|| cells[before]),
                into,
                marker,
                dotted: e.dotted,
            });
        }
    }
    clear_gaps(&mut canvas, glyphs, &gaps);
    let labels = view.edges.iter();
    let labels = labels.filter_map(|e| Some((e.id.as_str(), e.label.as_ref()?)));
    draw_edge_labels(&mut canvas, labels, layout, &write);

    let pad = cell(ctx.units.builder.node_pad.0);
    let rect = |id: &str| {
        let b = layout.nodes.get(id)?;
        Some(cell_rect(b.x, b.y, b.width, b.height))
    };
    for (id, v) in &view.nodes {
        if let Some(r) = rect(id) {
            draw_node(&mut canvas, glyphs, v, &r, pad, &write);
        }
    }
    let actors: std::collections::HashSet<&str> = view
        .nodes
        .iter()
        .filter(|(_, v)| matches!(v.kind, ViewKind::Actor { .. }))
        .map(|(id, _)| id.as_str())
        .collect();
    for end in ends {
        let actor = actors.contains(end.node);
        let end = match rect(end.node).filter(|_| actor) {
            Some(r) => run_on_to_actor(&mut canvas, glyphs, end, &r),
            None => end,
        };
        if end.marker != MarkerType::None {
            draw_marker(&mut canvas, glyphs, &end);
        } else if !actor {
            let into = usize::from(end.into);
            let was = canvas.get(end.cell.x + DX[into], end.cell.y + DY[into]);
            if !matches!(was, '(' | ')' | '[' | ']') {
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
    }
    finish(&canvas, title.as_ref(), ctx.ascii.max_width)
}
