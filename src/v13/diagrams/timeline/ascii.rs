//! The timeline's text output, `src/ascii.ts`: periods side by side or one under the other,
//! each with its events as branches.

use super::layout::{groups_of, layout, PeriodLayout};
use super::TimelineModel;
use crate::v13::core::ascii::{draw_text, Canvas, GlyphSet, RIGHT};
use crate::v13::core::pipeline::RenderContext;
use crate::v13::shared::ascii::chart::draw_label;
use crate::v13::shared::ascii::label_cells;
use crate::Result;

/// `events`: a period's events from (x, top); the row after the last.
fn events(canvas: &mut Canvas, period: &PeriodLayout, x: i64, top: i64, g: &GlyphSet) -> i64 {
    let mut y = top;
    for (i, event) in period.events.iter().enumerate() {
        let last = i + 1 == period.events.len();
        let corner = if last {
            g.solid.bl
        } else {
            g.tee[usize::from(RIGHT)]
        };
        draw_text(canvas, x, y, &format!("{corner}{} ", g.solid.h));
        let end = draw_label(canvas, x + 3, y, &event.label);
        if !last {
            for row in y + 1..end {
                canvas.set(x, row, g.solid.v);
            }
        }
        y = end;
    }
    y
}

fn across(
    canvas: &mut Canvas,
    periods: &[&PeriodLayout],
    top: i64,
    g: &GlyphSet,
    width: i64,
) -> i64 {
    let (mut x, mut y, mut bottom) = (0, top, top);
    for period in periods {
        let mut column = label_cells(&period.b.label).0.max(1);
        for event in &period.events {
            column = column.max(label_cells(&event.label).0 + 3);
        }
        if x > 0 && x + column > width {
            x = 0;
            y = bottom + 1;
        }
        let below = draw_label(canvas, x, y, &period.b.label);
        bottom = bottom.max(events(canvas, period, x, below, g));
        x += column + 2;
    }
    bottom
}

fn down(canvas: &mut Canvas, periods: &[&PeriodLayout], top: i64, g: &GlyphSet, width: i64) -> i64 {
    let mut y = top;
    let name = periods.iter().map(|p| label_cells(&p.b.label).0);
    let name = name.max().unwrap_or(0);
    let events_of = periods.iter().flat_map(|p| &p.events);
    let widest = events_of
        .map(|e| label_cells(&e.label).0)
        .max()
        .unwrap_or(0);
    let stacked = name + 4 + widest > width;
    for period in periods {
        let below = draw_label(canvas, 0, y, &period.b.label);
        let (x, first) = if stacked { (0, below) } else { (name + 1, y) };
        y = below.max(events(canvas, period, x, first, g));
    }
    y
}

pub(crate) fn ascii(model: &TimelineModel, ctx: &RenderContext<'_>) -> Result<String> {
    let layout = layout(model, ctx);
    let mut canvas = Canvas::with_max(ctx.limits.max_layout_work);
    let glyphs = ctx.ascii.glyphs();
    let width = ctx.ascii.max_width.unwrap_or(80);
    let mut y = match &layout.title {
        Some(title) => draw_label(&mut canvas, 0, 0, &title.text),
        None => 0,
    };
    for group in groups_of(model) {
        if let Some(s) = group.section {
            let top = if y > 0 { y + 1 } else { y };
            y = draw_label(&mut canvas, 0, top, &layout.sections[s].label);
        }
        let periods: Vec<&PeriodLayout> =
            group.periods.iter().map(|&i| &layout.periods[i]).collect();
        let draw = if layout.td { down } else { across };
        y = draw(&mut canvas, &periods, y, glyphs, width);
    }
    canvas.text()
}
