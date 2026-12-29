//! The venn's text output, `src/ascii.ts`: a table of the regions, a mark under each set a
//! region belongs to, its size and its texts.

use std::collections::HashMap;

use super::layout::layout;
use super::{laid_out_size, set_id_of, VennModel, VennSubset};
use crate::v13::core::ascii::{cell_width, check_cell_work, draw_text, Canvas};
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::js_number;
use crate::v13::core::text::{label_source, MeasuredLabel};
use crate::v13::shared::ascii::chart::draw_label;
use crate::v13::shared::ascii::{cell_label, label_cells, markdown_always};
use crate::Result;

struct Row<'a> {
    members: &'a [String],
    label: MeasuredLabel,
    size: String,
    notes: Vec<MeasuredLabel>,
}

/// The size column's text, a default size shortened (`formatSize`).
fn size_text(s: &VennSubset) -> String {
    let size = laid_out_size(s.size);
    if !s.default_size {
        return js_number(size);
    }
    let short = format!("{size:.3e}").parse().unwrap_or(size);
    let shown = if size.fract() == 0.0 { size } else { short };
    format!("{} (default)", js_number(shown))
}

pub(crate) fn ascii(model: &VennModel, ctx: &RenderContext<'_>) -> Result<String> {
    let layout = layout(model, ctx);
    let max_work = ctx.limits.max_layout_work;
    let always = markdown_always(ctx.config);
    let measured = |raw: &str, markdown: bool| {
        let text = if markdown && raw.len() >= 2 {
            &raw[1..raw.len() - 1]
        } else {
            raw
        };
        let source = label_source(text, markdown, always);
        cell_label(&source, f64::INFINITY, Some(&ctx.inline))
    };
    let mut canvas = Canvas::with_max(max_work);
    let top = match &layout.title {
        Some(title) => draw_label(&mut canvas, 0, 0, &title.text),
        None => 0,
    };

    // `tableRows`: a row per subset, then one per region only a text names.
    let mut rows: Vec<Row<'_>> = Vec::new();
    let mut regions: HashMap<&[String], usize> = HashMap::new();
    for s in &model.subsets {
        let label = match &s.label {
            Some(label) => measured(label, s.markdown),
            None => measured(&s.sets.join(" + "), s.markdown),
        };
        regions.entry(&s.sets).or_insert(rows.len());
        rows.push(Row {
            members: &s.sets,
            label,
            size: size_text(s),
            notes: Vec::new(),
        });
    }
    for n in &model.text_nodes {
        let row = *regions.entry(&n.sets).or_insert_with(|| {
            rows.push(Row {
                members: &n.sets,
                label: measured(&n.sets.join(" + "), false),
                size: String::new(),
                notes: Vec::new(),
            });
            rows.len() - 1
        });
        let note = measured(n.label.as_ref().unwrap_or(&n.id), n.markdown);
        rows[row].notes.push(note);
    }
    if rows.is_empty() {
        return canvas.text();
    }

    // The header, a column per set.
    draw_text(&mut canvas, 0, top, "Region");
    let widths = rows.iter().map(|r| label_cells(&r.label).0);
    let mut x = widths.max().unwrap_or(0).max(6) + 2;
    let mut header_end = top + 1;
    let mut columns: HashMap<&str, i64> = HashMap::new();
    for entry in &model.subsets {
        let Some(id) = set_id_of(&entry.sets) else {
            continue;
        };
        if columns.contains_key(id) {
            continue;
        }
        columns.insert(id, x);
        let label = measured(id, entry.label.is_none() && entry.markdown);
        header_end = header_end.max(draw_label(&mut canvas, x, top, &label));
        x += label_cells(&label).0.max(1) + 2;
    }
    draw_text(&mut canvas, x, top, "Size");
    let sizes = rows.iter().map(|r| cell_width(&r.size));
    let note_x = x + sizes.max().unwrap_or(0).max(4) + 2;
    if rows.iter().any(|r| !r.notes.is_empty()) {
        draw_text(&mut canvas, note_x, top, "Text");
    }
    let heights = rows.iter().map(|r| {
        let notes = r.notes.iter().map(|n| n.lines.len()).sum::<usize>();
        r.label.lines.len().max(notes).max(1) as i64
    });
    let height = header_end + heights.sum::<i64>();
    check_cell_work((x + 4) as f64 * height as f64, max_work)?;

    let mark = if ctx.ascii.ascii { "x" } else { "●" };
    let mut y = header_end;
    for r in &rows {
        let bottom = draw_label(&mut canvas, 0, y, &r.label);
        for id in r.members {
            if let Some(&x) = columns.get(id.as_str()) {
                draw_text(&mut canvas, x, y, mark);
            }
        }
        draw_text(&mut canvas, x, y, &r.size);
        let mut note_y = y;
        for note in &r.notes {
            note_y = draw_label(&mut canvas, note_x, note_y, note);
        }
        y = (y + 1).max(bottom).max(note_y);
    }
    canvas.text()
}
