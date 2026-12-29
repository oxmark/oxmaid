//! The quadrant chart's text output, `src/ascii.ts` and `src/ascii/geometry.ts`: the chart in
//! cells, a number for each cell that holds points and a key under it.

use super::layout::{config_of, layout};
use super::{QuadrantModel, QuadrantText};
use crate::v13::core::ascii::{cell_width, draw_text, Canvas, GlyphSet, DOWN, LEFT, RIGHT, UP};
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::escape::js_round;
use crate::v13::core::text::label_source;
use crate::v13::diagrams::chart_kit::js_number_of;
use crate::v13::shared::ascii::chart::chart_label;
use crate::v13::shared::ascii::{cell_label, markdown_always};
use crate::Result;

/// `Frame`: the chart's rows, and the columns of a quadrant and of a point's number.
struct Frame {
    half_width: i64,
    top: i64,
    mid: i64,
    bottom: i64,
    digits: i64,
}

impl Frame {
    /// `drawFrame`.
    fn draw(&self, canvas: &mut Canvas, g: &GlyphSet) {
        let across = g.solid.h.to_string().repeat(self.half_width as usize);
        let centre = self.half_width + 1;
        for y in self.top + 1..self.bottom {
            for x in [0, centre, centre * 2] {
                canvas.set(x, y, g.solid.v);
            }
        }
        let cross = if g.unicode { '┼' } else { '+' };
        for (y, left, middle, right) in [
            (self.top, g.solid.tl, g.tee[usize::from(DOWN)], g.solid.tr),
            (
                self.mid,
                g.tee[usize::from(RIGHT)],
                cross,
                g.tee[usize::from(LEFT)],
            ),
            (self.bottom, g.solid.bl, g.tee[usize::from(UP)], g.solid.br),
        ] {
            let line = format!("{left}{across}{middle}{across}{right}");
            draw_text(canvas, 0, y, &line);
        }
    }

    /// `position`: the cell of a point.
    fn position(&self, x: f64, y: f64) -> (i64, i64) {
        let half = |value: f64, left: i64, right: i64| {
            js_round(left as f64 + (right - left) as f64 * value) as i64
        };
        let middle = self.half_width + 1;
        let mut col = middle;
        if x < 0.5 {
            let boxes = self.half_width / self.digits;
            col = 1 + half(x * 2.0, 0, boxes - 1) * self.digits;
        } else if x > 0.5 {
            let slots = (self.half_width + 1 - self.digits).div_euclid(self.digits);
            col = middle + self.digits + half(x * 2.0 - 1.0, 0, slots - 1) * self.digits;
        }
        let mut row = self.mid;
        if y > 0.5 {
            row = half(2.0 - y * 2.0, self.top + 2, self.mid - 1);
        } else if y < 0.5 {
            row = half(1.0 - y * 2.0, self.mid + 2, self.bottom - 1);
        }
        (col, row)
    }
}

pub(crate) fn ascii(model: &QuadrantModel, ctx: &RenderContext<'_>) -> Result<String> {
    let layout = layout(model, &config_of(ctx.config));
    let glyphs = ctx.ascii.glyphs();
    let always = markdown_always(ctx.config);
    let label = |t: &QuadrantText, ascii_only: bool| -> String {
        let arrow = t.text.strip_suffix('\u{27f6}');
        let text = match arrow.filter(|_| ascii_only && t.trailing_arrow) {
            Some(text) => format!("{text}-->"),
            None => t.text.clone(),
        };
        let source = label_source(&text, t.markdown, always);
        chart_label(&cell_label(&source, f64::INFINITY, Some(&ctx.inline)))
    };
    let read = |t: &QuadrantText| label(t, ctx.ascii.ascii);
    let axis = |x: bool, end: bool| {
        let found = layout
            .axis_labels
            .iter()
            .rfind(|a| a.x == x && a.end == end);
        found.map(|a| read(&a.text.label)).unwrap_or_default()
    };

    let names: Vec<String> = layout
        .quadrants
        .iter()
        .map(|q| Some(read(&q.text.label)).filter(|t| !t.is_empty()))
        .zip(&layout.quadrants)
        .map(|(name, q)| name.unwrap_or_else(|| format!("Q{}", q.quadrant)))
        .collect();
    let digits = layout.points.len().max(1).to_string().len() as i64;
    let widest = names.iter().map(|n| cell_width(n)).max().unwrap_or(0);
    let max_width = ctx.ascii.max_width.unwrap_or(65);
    let half_width = widest
        .max(14)
        .min((max_width - 3).div_euclid(2))
        .max(digits * 3);

    let mut canvas = Canvas::with_max(ctx.limits.max_layout_work);
    let mut y = 0;
    let line = |canvas: &mut Canvas, y: &mut i64, text: &str| {
        draw_text(canvas, 0, *y, text);
        *y += 1;
    };
    if let Some((_, title)) = &layout.title {
        line(&mut canvas, &mut y, &read(&title.label));
    }
    let upper = axis(false, true);
    if !upper.is_empty() {
        line(&mut canvas, &mut y, &upper);
    }
    let f = Frame {
        half_width,
        top: y,
        mid: y + 6,
        bottom: y + 12,
        digits,
    };
    f.draw(&mut canvas, glyphs);
    // A name too wide for its quadrant goes under the chart.
    let mut notes = Vec::new();
    for q in &layout.quadrants {
        let x = if matches!(q.quadrant, 1 | 4) {
            half_width + 2
        } else {
            1
        };
        let row = if q.quadrant >= 3 { f.mid } else { f.top } + 1;
        let name = &names[q.quadrant - 1];
        if cell_width(name) > half_width {
            notes.push(format!("Q{}  {name}", q.quadrant));
            draw_text(&mut canvas, x, row, &format!("Q{}", q.quadrant));
        } else {
            draw_text(&mut canvas, x, row, name);
        }
    }
    y = f.bottom + 1;
    let lower = axis(false, false);
    if !lower.is_empty() {
        line(&mut canvas, &mut y, &lower);
    }
    let (start, end) = (axis(true, false), axis(true, true));
    if !start.is_empty() || !end.is_empty() {
        let x = (cell_width(&start) + 1).max(half_width * 2 + 3 - cell_width(&end));
        draw_text(&mut canvas, x, y, &end);
        line(&mut canvas, &mut y, &start);
    }
    for note in &notes {
        line(&mut canvas, &mut y, note);
    }

    // `pointGroups`: the points by cell, in the order of each cell's first point.
    let mut groups: Vec<((i64, i64), Vec<usize>)> = Vec::new();
    let mut by_cell = std::collections::HashMap::new();
    for p in &layout.points {
        let source = &model.points[p.index];
        let at = f.position(js_number_of(&source.x), js_number_of(&source.y));
        let group = *by_cell.entry(at).or_insert_with(|| {
            groups.push((at, Vec::new()));
            groups.len() - 1
        });
        groups[group].1.push(p.index);
    }
    y += 1;
    for (i, ((col, row), points)) in groups.iter().enumerate() {
        let marker = (i + 1).to_string();
        draw_text(&mut canvas, *col, *row, &marker);
        let key: Vec<String> = points
            .iter()
            .map(|&p| {
                let p = &model.points[p];
                format!("{} ({}, {})", label(&p.label, false), p.x, p.y)
            })
            .collect();
        let text = format!("{marker}  {}", key.join(" / "));
        line(&mut canvas, &mut y, &text);
    }
    canvas.text()
}
