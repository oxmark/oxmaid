//! The pie's text output, `src/ascii.ts`: one bar per section, as long as its share.

use super::layout::{layout, pie_sum};
use super::PieModel;
use crate::v13::core::ascii::{check_cell_work, draw_text, Canvas};
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::to_fixed;
use crate::v13::shared::ascii::chart::{draw_label, scaled_bar};
use crate::v13::shared::ascii::label_cells;
use crate::Result;

pub(crate) fn ascii(model: &PieModel, ctx: &RenderContext<'_>) -> Result<String> {
    let layout = layout(model, ctx);
    let max_work = ctx.limits.max_layout_work;
    let label_width = (layout.legend.iter().map(|r| label_cells(&r.label.text).0))
        .max()
        .unwrap_or(0);
    let room = ctx.ascii.max_width.map_or(20, |max| max - label_width - 8);
    let capacity = room.clamp(1, 20);
    let (unit, sum) = pie_sum(model.sections.iter().map(|s| s.value));
    let title = layout.title.as_ref().map(|t| &t.text);
    let rows = (layout
        .legend
        .iter()
        .map(|r| r.label.text.lines.len().max(1)))
    .sum::<usize>()
        + title.map_or(0, |t| t.lines.len());
    let chart_width = if layout.legend.is_empty() {
        0
    } else {
        label_width + capacity + 6
    };
    let width = title.map_or(0, |t| label_cells(t).0).max(chart_width);
    check_cell_work(width as f64 * rows as f64, max_work)?;
    let mut canvas = Canvas::with_max(max_work);
    let mut y = title.map_or(0, |t| draw_label(&mut canvas, 0, 0, t));
    for (row, section) in layout.legend.iter().zip(&model.sections) {
        let share = if sum == 0.0 {
            0.0
        } else {
            section.value / unit / sum
        };
        let next = draw_label(&mut canvas, 0, y, &row.label.text);
        let bar = scaled_bar(share, capacity, ctx.ascii.ascii);
        let x = label_width + 2;
        draw_text(&mut canvas, x, y, &bar);
        let percent = format!("{}%", to_fixed(share * 100.0, 0));
        draw_text(&mut canvas, x + capacity + 2, y, &percent);
        y = next.max(y + 1);
    }
    canvas.text()
}
