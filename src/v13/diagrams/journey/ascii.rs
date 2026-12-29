//! The journey's text output, `src/ascii.ts`: a line per task with its score and its people.

use super::layout::{layout, JourneyLayout, TaskBox};
use super::{drawn_score, JourneyModel};
use crate::v13::core::ascii::{cell, draw_text, Canvas};
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::js_number;
use crate::v13::core::text::MeasuredLabel;
use crate::v13::shared::ascii::chart::draw_label;
use crate::v13::shared::ascii::label_cells;
use crate::Result;
use std::collections::HashMap;

type Actors<'a> = HashMap<&'a str, &'a MeasuredLabel>;

/// `actorNames`: the people's names, separated by commas, wrapped to `width`; the row after.
fn actor_names(
    canvas: &mut Canvas,
    task: &TaskBox,
    (x, y): (i64, i64),
    width: i64,
    actors: &Actors<'_>,
    below_label: i64,
) -> i64 {
    let (mut col, mut row) = (x, y);
    for (i, dot) in task.dots.iter().enumerate() {
        let Some(label) = actors.get(dot.actor.as_str()) else {
            continue;
        };
        let size = label_cells(label).0;
        if col > 0 && col + size > width {
            col = if size + 2 <= width { 2 } else { 0 };
            row = (row + 1).max(below_label);
        }
        row = draw_label(canvas, col, row, label) - 1;
        col += cell(label.widths.last().copied().unwrap_or(0.0));
        if i + 1 < task.dots.len() {
            draw_text(canvas, col, row, ",");
            col += 2;
        }
    }
    row + 1
}

/// `taskRow`: a task from row `top`, its score at `column`; the row after.
fn task_row(
    canvas: &mut Canvas,
    (task, score): (&TaskBox, f64),
    (column, top): (i64, i64),
    ctx: &RenderContext<'_>,
    actors: &Actors<'_>,
) -> i64 {
    let height = match &task.label {
        Some(label) => draw_label(canvas, 0, top, &label.text) - top,
        None => 1,
    };
    let count = score.ceil().max(0.0) as usize;
    let symbol = match (ctx.ascii.ascii, count) {
        (true, 0) => "o".to_string(),
        (false, 0) => "○".to_string(),
        (true, n) => "*".repeat(n),
        (false, n) => "●".repeat(n),
    };
    let marks = count.max(1) as i64;
    let score = js_number(score);
    let len = score.len() as i64;
    let width = ctx.ascii.max_width.unwrap_or(80);
    let stacked = column + len + 2 + marks > width;
    let (x, row) = if stacked {
        (0, top + height)
    } else {
        (column, top)
    };
    draw_text(canvas, x, row, &score);
    draw_text(canvas, x + len + 2, row, &symbol);
    let at = (x + len + marks + 4, row);
    let end = actor_names(canvas, task, at, width, actors, top + height);
    end.max(top + height)
}

/// `sectionHeader`: a band's name, a blank row above it but on the first row.
fn section_header(
    canvas: &mut Canvas,
    layout: &JourneyLayout,
    band: Option<usize>,
    top: i64,
) -> i64 {
    match band.and_then(|b| layout.bands[b].label.as_ref()) {
        None => top,
        Some(label) => draw_label(canvas, 0, if top > 0 { top + 1 } else { top }, &label.text),
    }
}

pub(crate) fn ascii(model: &JourneyModel, ctx: &RenderContext<'_>) -> Result<String> {
    let layout = layout(model, ctx);
    let mut canvas = Canvas::with_max(ctx.limits.max_layout_work);
    let mut y = match &layout.title {
        Some(title) => draw_label(&mut canvas, 0, 0, &title.text),
        None => 0,
    };
    let mut actors = Actors::default();
    for entry in &layout.legend {
        actors.insert(&entry.actor, &entry.label.text);
    }
    let labels = layout.tasks.iter().filter_map(|t| t.label.as_ref());
    let column = labels.map(|l| label_cells(&l.text).0).max().unwrap_or(0) + 2;
    let mut band = None;
    for (task, source) in layout.tasks.iter().zip(&model.tasks) {
        if task.band != band {
            band = task.band;
            y = section_header(&mut canvas, &layout, band, y);
        }
        let scored = (task, drawn_score(source.score));
        y = task_row(&mut canvas, scored, (column, y), ctx, &actors);
    }
    canvas.text()
}
