//! The radar's text output, `src/ascii.ts`: a table of axes and curves, each value with a bar.

use super::layout::{layout, relative_radius};
use super::RadarModel;
use crate::v13::core::ascii::{cell, cell_width, draw_text, Canvas};
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::js_number;
use crate::v13::core::text::{label_source, MeasuredLabel};
use crate::v13::shared::ascii::chart::{draw_label, scaled_bar};
use crate::v13::shared::ascii::{cell_label, markdown_always, text_of};
use crate::Result;

struct Column {
    /// The curve.
    index: usize,
    label: MeasuredLabel,
    header_width: i64,
    digits: i64,
}

impl Column {
    fn width(&self, capacity: i64) -> i64 {
        self.header_width.max(self.digits + 1 + capacity)
    }
}

fn label_width(label: &MeasuredLabel) -> i64 {
    (0..label.lines.len())
        .map(|i| {
            cell(label.indents.get(i).copied().unwrap_or(0.0)) + cell_width(&text_of(label, i))
        })
        .max()
        .unwrap_or(0)
}

/// `barCapacity`: the longest common bar that fits beside the widest header lines.
fn bar_capacity(columns: &[Column], axis_width: i64, max_width: Option<i64>) -> i64 {
    let Some(max) = max_width else {
        return 10;
    };
    (2..=10)
        .rev()
        .find(|&c| axis_width + columns.iter().map(|col| 2 + col.width(c)).sum::<i64>() <= max)
        .unwrap_or(1)
}

pub(crate) fn ascii(model: &RadarModel, ctx: &RenderContext<'_>) -> Result<String> {
    let mut layout = layout(model, ctx);
    let always = markdown_always(ctx.config);
    let mut legend: Vec<(usize, MeasuredLabel)> = std::mem::take(&mut layout.legend)
        .into_iter()
        .map(|row| (row.index, row.label.text))
        .collect();
    let columns: Vec<Column> = layout
        .curves
        .iter()
        .map(|drawn| {
            let curve = &model.curves[drawn.index];
            let label = match legend.iter().position(|(i, _)| *i == drawn.index) {
                Some(at) => legend.swap_remove(at).1,
                None => {
                    let text = match curve.head.label.as_str() {
                        l if curve.head.markdown && l.len() >= 2 => &l[1..l.len() - 1],
                        l => l,
                    };
                    let source = label_source(text, curve.head.markdown, always);
                    cell_label(&source, f64::INFINITY, Some(&ctx.inline))
                }
            };
            let digits = curve.entries.iter().map(|&v| js_number(v).len() as i64);
            Column {
                index: drawn.index,
                header_width: label_width(&label),
                digits: digits.max().unwrap_or(0),
                label,
            }
        })
        .collect();
    let spokes = layout.spokes.iter().map(|s| label_width(&s.label.text));
    let axis_width = spokes.max().unwrap_or(0).max(4);
    let capacity = bar_capacity(&columns, axis_width, ctx.ascii.max_width);
    let mut canvas = Canvas::with_max(ctx.limits.max_layout_work);
    let top = match &layout.title {
        Some(title) => draw_label(&mut canvas, 0, 0, &title.text),
        None => 0,
    };
    if layout.spokes.is_empty() && columns.is_empty() {
        return canvas.text();
    }
    draw_text(&mut canvas, 0, top, "Axis");
    let mut x = axis_width + 2;
    let mut y = top + 1;
    let mut left = Vec::with_capacity(columns.len());
    for c in &columns {
        left.push(x);
        y = y.max(draw_label(&mut canvas, x, top, &c.label));
        x += c.width(capacity) + 2;
    }
    for (i, spoke) in layout.spokes.iter().enumerate() {
        let next = draw_label(&mut canvas, 0, y, &spoke.label.text);
        for (c, &col) in columns.iter().zip(&left) {
            let value = model.curves[c.index].entries.get(i).copied();
            let value = value.unwrap_or(0.0);
            let share = relative_radius(value, layout.min, layout.max, 1.0);
            draw_text(&mut canvas, col, y, &js_number(value));
            let bar = scaled_bar(share, capacity, ctx.ascii.ascii);
            draw_text(&mut canvas, col + c.digits + 1, y, &bar);
        }
        y = next.max(y + 1);
    }
    canvas.text()
}
