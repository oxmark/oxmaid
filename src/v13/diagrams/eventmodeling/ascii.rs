//! The event model's text output, `src/ascii.ts`: the frames one under the other, and the
//! relations as rails on their left.

use super::layout::layout;
use super::EventModel;
use crate::v13::core::ascii::{
    cell_width, check_cell_work, draw_box, draw_text, BoxOptions, Canvas, CellRect, GlyphSet, LEFT,
    RIGHT,
};
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::text::MeasuredLabel;
use crate::v13::shared::ascii::{finish, text_title};
use crate::Result;

fn lines_of(label: &MeasuredLabel) -> impl Iterator<Item = String> + '_ {
    label.lines.iter().enumerate().map(|(i, line)| {
        let indent = label.indents.get(i).copied().unwrap_or(0.0) as usize;
        let mut out = " ".repeat(indent);
        out.extend(line.iter().map(|run| run.text.as_str()));
        out
    })
}

/// `railsFor`: each frame's rail (its last target known), and their count.
fn rails_for(ends: &[Option<usize>]) -> (Vec<i64>, usize) {
    let mut active: Vec<usize> = Vec::new();
    let rails = ends
        .iter()
        .enumerate()
        .map(|(i, end)| {
            let Some(end) = *end else { return -1 };
            let slot = match active.iter().position(|&last| last < i) {
                Some(slot) => {
                    active[slot] = end;
                    slot
                }
                None => {
                    active.push(end);
                    active.len() - 1
                }
            };
            slot as i64
        })
        .collect();
    (rails, active.len())
}

#[derive(Clone, Copy, PartialEq)]
enum Tap {
    Out,
    In,
    Inferred,
}

/// `tap`: a rail's branch to a frame's left border.
fn tap(canvas: &mut Canvas, from: i64, to: i64, y: i64, glyphs: &GlyphSet, mode: Tap) {
    let crossing = if !glyphs.unicode { '#' } else { '╪' };
    let stroke = if mode == Tap::Inferred {
        glyphs.dotted.h
    } else {
        glyphs.solid.h
    };
    for x in from + 1..to {
        let crossed = canvas.get(x, y) == glyphs.solid.v;
        canvas.set(x, y, if crossed { crossing } else { stroke });
    }
    canvas.set(to, y, glyphs.tee[usize::from(LEFT)]);
    if mode != Tap::Out {
        canvas.set(to - 1, y, glyphs.head[usize::from(RIGHT)]);
    }
}

struct FrameBox {
    y: i64,
    height: i64,
    labels: Vec<String>,
}

pub(crate) fn ascii(model: &EventModel, ctx: &RenderContext<'_>) -> Result<String> {
    let layout = layout(model, ctx);
    let glyphs = ctx.ascii.glyphs();
    let mut incoming = vec![Vec::new(); model.frames.len()];
    let mut last: Vec<Option<usize>> = vec![None; model.frames.len()];
    for (i, r) in layout.relations.iter().enumerate() {
        incoming[r.target].push(i);
        last[r.source] = last[r.source].max(Some(r.target));
    }
    let (rails, count) = rails_for(&last);
    let roomy = ctx.ascii.max_width.is_none() && ctx.ascii.roomy;
    let pitch: i64 = if roomy { 3 } else { 2 };
    let left = if count > 0 {
        count as i64 * pitch + 1
    } else {
        0
    };
    let mut y = 0;
    let mut width = 0;
    let frames: Vec<FrameBox> = layout
        .boxes
        .iter()
        .enumerate()
        .map(|(k, b)| {
            let frame = &model.frames[k];
            let mut labels = vec![format!("{} {} {}", frame.id, frame.keyword, frame.name)];
            labels.extend(lines_of(&layout.lanes[b.lane].label.text));
            if let Some(data) = &b.data {
                labels.extend(lines_of(&data.text));
            }
            width = labels.iter().map(|l| cell_width(l)).fold(width, i64::max);
            let height = labels.len().max(1 + incoming[k].len()) as i64 + 2;
            let item = FrameBox { y, height, labels };
            y += height + 1;
            item
        })
        .collect();
    let max = ctx.limits.max_layout_work;
    check_cell_work(((left + width + 4) * (y - 1).max(0)) as f64, max)?;
    let mut canvas = Canvas::with_max(max);
    for f in &frames {
        let width = f.labels.iter().map(|l| cell_width(l)).max().unwrap_or(0) + 4;
        draw_box(
            &mut canvas,
            glyphs,
            &CellRect::new(left, f.y, width, f.height),
            &BoxOptions::default(),
        );
        for (row, text) in (f.y + 1..).zip(&f.labels) {
            draw_text(&mut canvas, left + 2, row, text);
        }
    }

    let mut endpoints = vec![0; layout.relations.len()];
    for (f, edges) in frames.iter().zip(&incoming) {
        for (row, &edge) in (f.y + 2..).zip(edges) {
            endpoints[edge] = row;
        }
    }
    let mut bottom: Vec<Option<i64>> = vec![None; frames.len()];
    for (r, &end) in layout.relations.iter().zip(&endpoints) {
        bottom[r.source] = bottom[r.source].max(Some(end));
    }
    for (source, end) in bottom.iter().enumerate() {
        let Some(end) = *end else { continue };
        for row in frames[source].y + 2..end {
            canvas.set(rails[source] * pitch, row, glyphs.solid.v);
        }
    }
    // The branches are drawn in the relations' order of sources, which a crossing shows.
    let mut drawn = vec![false; frames.len()];
    for r in &layout.relations {
        if std::mem::replace(&mut drawn[r.source], true) {
            continue;
        }
        let x = rails[r.source] * pitch;
        let row = frames[r.source].y + 1;
        canvas.set(x, row, glyphs.solid.tl);
        tap(&mut canvas, x, left, row, glyphs, Tap::Out);
    }
    for (r, &row) in layout.relations.iter().zip(&endpoints) {
        let x = rails[r.source] * pitch;
        let corner = if Some(row) == bottom[r.source] {
            glyphs.solid.bl
        } else {
            glyphs.tee[usize::from(RIGHT)]
        };
        canvas.set(x, row, corner);
        let mode = if r.ast.is_none() {
            Tap::Inferred
        } else {
            Tap::In
        };
        tap(&mut canvas, x, left, row, glyphs, mode);
    }
    let title = text_title(ctx.title, ctx);
    finish(&canvas, title.as_ref(), ctx.ascii.max_width)
}
