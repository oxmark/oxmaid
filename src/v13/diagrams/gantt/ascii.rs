//! The gantt's text output, `src/ascii.ts`: a line per task, its bar on a scale of cells.

use super::axis::time_format;
use super::dates::JsDate;
use super::layout::{layout, Bar, BarKind, GanttLayout};
use super::GanttModel;
use crate::v13::core::ascii::{cell, cell_width, draw_text, Canvas, GlyphSet, UP};
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::escape::js_round;
use crate::v13::shared::ascii::chart::draw_label;
use crate::v13::shared::ascii::label_cells;
use crate::Result;

/// The columns a chart fits when no width is asked for.
const WIDTH: i64 = 80;

/// `status`: a task's tags, in brackets.
fn status(bar: &Bar) -> String {
    let tags = [
        (bar.done, "done"),
        (bar.active, "active"),
        (bar.crit, "critical"),
        (bar.milestone, "milestone"),
        (matches!(bar.kind, BarKind::Vert), "vertical"),
    ];
    let tags: Vec<&str> = tags.iter().filter(|t| t.0).map(|t| t.1).collect();
    if tags.is_empty() {
        return String::new();
    }
    format!(" [{}]", tags.join(", "))
}

/// `Scale`: where a time lies in the columns right of the labels, or under them (`stacked`).
struct Scale {
    left: i64,
    width: i64,
    stacked: bool,
    domain: (f64, f64),
}

impl Scale {
    fn new(laid: &GanttLayout, domain: (f64, f64), budget: i64) -> Scale {
        let mut labels = if laid.today.is_some() { 5 } else { 0 };
        for bar in &laid.bars {
            labels = labels.max(label_cells(&bar.label.text).0 + status(bar).len() as i64);
        }
        if !laid.excludes.is_empty() {
            labels = labels.max(8);
        }
        let stacked = budget - labels < 14;
        let left = if stacked { 0 } else { labels + 2 };
        let ticks = laid.bottom_axis.ticks.iter().map(|t| cell_width(&t.label));
        let tick = ticks.max().unwrap_or(1).max(1);
        Scale {
            left,
            width: (budget - left - tick + 1).clamp(2, 64),
            stacked,
            domain,
        }
    }

    fn column(&self, time: f64) -> i64 {
        let (start, end) = self.domain;
        let fraction = if end == start {
            0.5
        } else {
            (time - start) / (end - start)
        };
        self.left + js_round(fraction.clamp(0.0, 1.0) * (self.width - 1) as f64) as i64
    }
}

/// `axis`: the tick labels on row `y`, the line under them.
fn axis(canvas: &mut Canvas, laid: &GanttLayout, scale: &Scale, y: i64, g: &GlyphSet) {
    let line = g.solid.h.to_string().repeat(scale.width as usize);
    draw_text(canvas, scale.left, y + 1, &line);
    let mut ticks: Vec<(f64, String)> = laid
        .bottom_axis
        .ticks
        .iter()
        .map(|t| (t.time, t.label.clone()))
        .collect();
    if ticks.is_empty() {
        let (start, end) = scale.domain;
        ticks = [start, end]
            .map(|t| (t, time_format("%Y-%m-%d", JsDate::new(t))))
            .to_vec();
        ticks.dedup_by_key(|t| t.0);
    }
    let mut next = scale.left;
    for (time, label) in &ticks {
        let x = scale.column(*time);
        if x < next {
            continue;
        }
        draw_text(canvas, x, y, label);
        canvas.set(x, y + 1, g.tee[usize::from(UP)]);
        next = x + cell_width(label) + 1;
    }
}

/// `scheduledTime`: a time, as precise as it needs.
fn scheduled_time(time: f64) -> String {
    let d = JsDate::new(time);
    let format = if d.milliseconds() != 0.0 {
        "%Y-%m-%d %H:%M:%S.%L"
    } else if d.seconds() != 0.0 {
        "%Y-%m-%d %H:%M:%S"
    } else if d.minutes() != 0.0 || d.hours() != 0.0 {
        "%Y-%m-%d %H:%M"
    } else {
        "%Y-%m-%d"
    };
    time_format(format, d)
}

/// `barRow`: a task from row `y`; the row after it.
fn bar_row(canvas: &mut Canvas, bar: &Bar, scale: &Scale, y: i64, width: i64, g: &GlyphSet) -> i64 {
    let label = &bar.label.text;
    let last = draw_label(canvas, 0, y, label) - 1;
    let end = label.widths.last().copied().unwrap_or(0.0);
    draw_text(canvas, cell(end), last, &status(bar));
    let row = if scale.stacked { last + 1 } else { y };
    let (from, to) = bar.times;
    let start = scale.column(if bar.milestone {
        from + (to - from) / 2.0
    } else {
        from
    });
    let end = scale.column(bar.render_end.unwrap_or(to));
    let shape = match (&bar.kind, g.unicode) {
        (BarKind::Bar, true) => "█".repeat((end - start).max(1) as usize),
        (BarKind::Bar, false) => "#".repeat((end - start).max(1) as usize),
        (BarKind::Milestone, true) => "◆".to_string(),
        (BarKind::Milestone, false) => "*".to_string(),
        (BarKind::Vert, _) => g.solid.v.to_string(),
    };
    draw_text(canvas, start, row, &shape);
    let mut dates = scheduled_time(from);
    if to != from {
        dates = format!("{dates} .. {}", scheduled_time(to));
    }
    let after = start + cell_width(&shape) + 1;
    let next = last.max(row) + 1;
    if after + cell_width(&dates) <= width {
        draw_text(canvas, after, row, &dates);
        return next;
    }
    draw_text(canvas, 0, next, &dates);
    next + 1
}

/// `drawExclusions`: the excluded spans as dots; the row after.
fn exclusions(canvas: &mut Canvas, laid: &GanttLayout, scale: &Scale, mut y: i64) -> i64 {
    let (left, width) = laid.plot;
    if laid.excludes.is_empty() || width <= 0.0 {
        return y;
    }
    draw_text(canvas, 0, y, "Excluded");
    if scale.stacked {
        y += 1;
    }
    let position = |px: f64| js_round((px - left) / width * (scale.width - 1) as f64) as i64;
    for r in &laid.excludes {
        let (a, b) = (position(r.x), position(r.x + r.width));
        let dots = ".".repeat((b - a).max(1) as usize);
        draw_text(canvas, scale.left + a, y, &dots);
    }
    y + 1
}

pub(crate) fn ascii(model: &GanttModel, ctx: &RenderContext<'_>) -> Result<String> {
    let laid = layout(model, ctx);
    let glyphs = ctx.ascii.glyphs();
    let width = ctx.ascii.max_width.unwrap_or(WIDTH);
    let mut canvas = Canvas::with_max(ctx.limits.max_layout_work);
    let mut y = match &laid.title {
        Some(title) => draw_label(&mut canvas, 0, 0, &title.text),
        None => 0,
    };
    let Some(domain) = laid.domain else {
        return canvas.text();
    };
    let scale = Scale::new(&laid, domain, width);
    axis(&mut canvas, &laid, &scale, y, glyphs);
    y += 2;

    // `drawSections`: the tasks in source order, by section.
    let mut bars: Vec<&Bar> = laid.bars.iter().collect();
    bars.sort_by_key(|b| b.task);
    let mut groups: Vec<(Option<usize>, Vec<&Bar>)> = Vec::new();
    let mut seen = std::collections::HashMap::new();
    for bar in bars {
        let section = model.tasks[bar.task].section;
        let group = *seen.entry(section).or_insert_with(|| {
            groups.push((section, Vec::new()));
            groups.len() - 1
        });
        groups[group].1.push(bar);
    }
    let sections: std::collections::HashMap<&str, _> = laid
        .sections
        .iter()
        .map(|s| (s.section.as_str(), &s.text))
        .collect();
    for (section, bars) in groups {
        let name = section.and_then(|s| model.sections.get(s));
        if let Some(text) = name.and_then(|s| sections.get(s.text.as_str())) {
            y = draw_label(&mut canvas, 0, y, text);
        }
        for bar in bars {
            y = bar_row(&mut canvas, bar, &scale, y, width, glyphs);
        }
    }
    y = exclusions(&mut canvas, &laid, &scale, y);
    if laid.today.is_some() {
        draw_text(&mut canvas, 0, y, "Today");
        let row = if scale.stacked { y + 1 } else { y };
        canvas.set(scale.column(model.now), row, glyphs.solid.v);
    }
    canvas.text()
}
