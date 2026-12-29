//! The class diagram's text output, `src/ascii.ts` and `src/ascii/edges.ts`: namespaces,
//! relations with their markers and crossings, class boxes with their compartments, then a key
//! of the markers and crossings drawn.

use std::collections::HashMap;

use super::layout::{layout_class, BoxView, ClassRow, EdgeView};
use super::{ClassModel, RelationType};
use crate::v13::core::ascii::{
    cell, draw_box, draw_text, into_side, repair_routes, BoxOptions, BoxShape, Canvas, Cell,
    CellRect, Dir4, GlyphSet, RIGHT,
};
use crate::v13::core::layout::types::Point;
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::text::MeasuredLabel;
use crate::v13::shared::ascii::{
    cell_rect, cells_of, clear_gaps, draw_edge_labels, draw_frames, draw_line_cells, draw_rule,
    list_writer, margins, tee, text_heading, text_of, text_title, trimmed, write_box_label,
    LabelWriter,
};
use crate::Result;

struct End {
    into: Dir4,
    cell: Cell,
    marker: RelationType,
}

/// `endGlyph`.
fn end_glyph(kind: RelationType, glyphs: &GlyphSet, into: Dir4) -> Option<char> {
    let pick = |unicode, ascii| Some(if glyphs.unicode { unicode } else { ascii });
    match kind {
        RelationType::Aggregation => pick('◇', 'O'),
        RelationType::Composition => pick('◆', '*'),
        RelationType::Extension => pick(['△', '▷', '▽', '◁'][usize::from(into)], 'T'),
        RelationType::Dependency => Some(glyphs.head[usize::from(into)]),
        RelationType::Lollipop => pick('○', 'o'),
        RelationType::None => None,
    }
}

/// `markerKey`: what each marker drawn means, once each.
fn marker_key(edges: &[EdgeView], glyphs: &GlyphSet) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for e in edges {
        let stroke = if e.dashed {
            &glyphs.dotted
        } else {
            &glyphs.solid
        };
        for marker in [e.start_marker, e.end_marker] {
            let Some(symbol) = end_glyph(marker, glyphs, RIGHT) else {
                continue;
            };
            let name = match (marker, e.dashed) {
                (RelationType::Aggregation, _) => "aggregation (whole)",
                (RelationType::Composition, _) => "composition (owner)",
                (RelationType::Extension, false) => "inheritance",
                (RelationType::Extension, true) => "realization",
                (RelationType::Dependency, false) => "association",
                (RelationType::Dependency, true) => "dependency",
                _ => "lollipop interface",
            };
            let entry = format!("{}{symbol} {name}", stroke.h);
            if !out.contains(&entry) {
                out.push(entry);
            }
        }
    }
    out
}

/// `Crossing`: a cell more than one relation runs through.
struct Crossing {
    at: Cell,
    edges: Vec<usize>,
}

/// `trackCrossings`.
fn track_crossings(
    cells: &[Cell],
    edge: usize,
    occupied: &mut HashMap<Cell, usize>,
    crossings: &mut Vec<Crossing>,
    crossed: &mut HashMap<Cell, usize>,
) {
    for &at in cells {
        let previous = *occupied.entry(at).or_insert(edge);
        if previous == edge {
            continue;
        }
        let k = *crossed.entry(at).or_insert_with(|| {
            crossings.push(Crossing {
                at,
                edges: vec![previous],
            });
            crossings.len() - 1
        });
        if !crossings[k].edges.contains(&edge) {
            crossings[k].edges.push(edge);
        }
    }
}

fn draw_class(
    canvas: &mut Canvas,
    glyphs: &GlyphSet,
    view: &BoxView,
    r: &CellRect,
    write: LabelWriter<'_>,
) {
    draw_box(canvas, glyphs, r, &BoxOptions::default());
    let row = |canvas: &mut Canvas, item: &ClassRow| {
        let y = r.y + cell(item.y);
        if item.middle {
            write(canvas, &item.label, r.x + 1, y, r.width - 2);
            return;
        }
        for i in 0..item.label.lines.len() {
            let text = text_of(&item.label, i);
            draw_text(canvas, r.x + cell(item.x), y + i as i64, &text);
        }
    };
    if let Some(a) = &view.annotation {
        row(canvas, a);
    }
    row(canvas, &view.name);
    for (part, &top) in view.compartments.iter().zip(&view.dividers) {
        draw_rule(canvas, glyphs, r, r.y + cell(top));
        for member in &part.rows {
            row(canvas, member);
        }
    }
}

fn end_label(
    canvas: &mut Canvas,
    write: LabelWriter<'_>,
    label: Option<&MeasuredLabel>,
    at: Option<Point>,
) {
    if let (Some(label), Some(at)) = (label, at) {
        let r = cell_rect(at.x, at.y, label.width, label.height);
        write(canvas, label, r.x, r.y, r.width);
    }
}

pub(crate) fn ascii(model: &ClassModel, ctx: &RenderContext<'_>) -> Result<String> {
    let view = layout_class(model, ctx);
    let layout = &view.model;
    let glyphs = ctx.ascii.glyphs();
    let write = list_writer(glyphs);
    let mut canvas = Canvas::with_max(ctx.limits.max_layout_work);
    let frames = view.groups.iter().map(|g| (g.layout_id.as_str(), &g.label));
    let gaps = draw_frames(&mut canvas, glyphs, frames, layout, &write);
    let routes = repair_routes(&view.graph, layout)?;

    let mut occupied = HashMap::new();
    let mut crossed = HashMap::new();
    let mut crossings: Vec<Crossing> = Vec::new();
    let mut ends: Vec<End> = Vec::with_capacity(2 * view.edges.len());
    for (k, e) in view.edges.iter().enumerate() {
        let (Some(placed), Some(route)) =
            (layout.edges.get(&e.layout_id), routes.get(&e.layout_id))
        else {
            continue;
        };
        let cells = cells_of(route);
        let (Some(&first), Some(&last)) = (cells.first(), cells.last()) else {
            continue;
        };
        track_crossings(&cells, k, &mut occupied, &mut crossings, &mut crossed);
        let source = into_side(placed.ports.0);
        let target = into_side(placed.ports.1);
        let dotted = e.dashed.then_some(&glyphs.dotted);
        draw_line_cells(&mut canvas, glyphs, &cells, source, target, dotted, 1);
        for (into, cell, marker) in [
            (source, first, e.start_marker),
            (target, last, e.end_marker),
        ] {
            ends.push(End { into, cell, marker });
        }
    }
    let symbol = if glyphs.unicode { '×' } else { 'x' };
    for c in &crossings {
        canvas.set(c.at.x, c.at.y, symbol);
    }
    clear_gaps(&mut canvas, glyphs, &gaps);
    let labels = view.edges.iter();
    let labels = labels.filter_map(|e| Some((e.layout_id.as_str(), e.label.as_ref()?)));
    draw_edge_labels(&mut canvas, labels, layout, &write);

    let rect = |id: &str| {
        let b = layout.nodes.get(id)?;
        Some(cell_rect(b.x, b.y, b.width, b.height))
    };
    for b in &view.boxes {
        if let Some(r) = rect(&b.layout_id) {
            draw_class(&mut canvas, glyphs, b, &r, &write);
        }
    }
    for n in &view.notes {
        if let Some(r) = rect(&n.layout_id) {
            let form = BoxOptions {
                form: BoxShape::Rounded,
                ..Default::default()
            };
            draw_box(&mut canvas, glyphs, &r, &form);
            write_box_label(&mut canvas, &n.label, &r, &write);
        }
    }
    for i in &view.interfaces {
        if let Some(r) = rect(&i.layout_id) {
            write_box_label(&mut canvas, &i.label, &r, &write);
        }
    }
    for end in &ends {
        if end.marker != RelationType::Lollipop {
            tee(
                &mut canvas,
                &glyphs.tee,
                glyphs.unicode,
                end.cell,
                end.into,
                1,
            );
        }
        if let Some(mark) = end_glyph(end.marker, glyphs, end.into) {
            canvas.set(end.cell.x, end.cell.y, mark);
        }
    }
    for e in &view.edges {
        let placed = layout.edges.get(&e.layout_id);
        let start = placed.and_then(|p| p.start_label);
        end_label(&mut canvas, &write, e.start_label.as_ref(), start);
        let end = placed.and_then(|p| p.end_label);
        end_label(&mut canvas, &write, e.end_label.as_ref(), end);
    }

    let title = text_title(ctx.title, ctx);
    let lines = canvas.lines()?;
    let (top, left) = margins(&lines);
    let body = trimmed(lines);
    let mut out = text_heading(title.as_ref(), &body, ctx.ascii.max_width);
    let heading = out.len();
    out.extend(body);
    let key = marker_key(&view.edges, glyphs);
    if !key.is_empty() || !crossings.is_empty() {
        out.push(String::new());
        out.extend(key);
    }
    // Independent paths that share a cell, by their final row and column (both one-based).
    for c in &crossings {
        let row = c.at.y - top as i64 + heading as i64 + 1;
        let column = c.at.x - left as i64 + 1;
        for &k in &c.edges {
            let e = &view.edges[k];
            let label = match e.kind {
                super::layout::EdgeKind::Note => None,
                _ => model.relations[e.index].label.as_deref(),
            };
            let label = label.filter(|l| !l.is_empty());
            let label = label.map_or(String::new(), |l| format!(" ({l})"));
            out.push(format!(
                "{symbol} ({row},{column}) {} to {}{label}",
                &e.source[2..],
                &e.target[2..]
            ));
        }
    }
    Ok(out.join("\n"))
}
