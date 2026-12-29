//! The railroad's text output, `src/ascii.ts` and `src/ascii/draw.ts`: the layout in cells, its
//! tracks as lines that join where they meet.

use std::collections::{BTreeMap, HashSet};

use super::layout::{cell_text, layout, Expr, Segment, TrackPath};
use super::{NodeKind, RailroadModel};
use crate::v13::core::ascii::{
    arm_of, cell_width, draw_box, draw_frame, draw_text, glyph_for, opposite, BoxOptions, BoxShape,
    Canvas, Cell, CellRect, GlyphSet, Stroke, DOWN, LEFT, RIGHT, UP,
};
use crate::v13::core::pipeline::RenderContext;
use crate::v13::shared::ascii::dir_of;
use crate::Result;

/// `Track`: the arms of the cells the paths run through, and the cells an arc turns in.
#[derive(Default)]
struct Track {
    arms: BTreeMap<(i64, i64), u8>,
    turns: HashSet<(i64, i64)>,
}

impl Track {
    fn line(&mut self, a: Cell, b: Cell) {
        if a == b {
            return;
        }
        let d = dir_of(a, b);
        let (dx, dy) = ((b.x - a.x).signum(), (b.y - a.y).signum());
        let steps = (b.x - a.x).abs() + (b.y - a.y).abs();
        for i in 0..=steps {
            let arms = self.arms.entry((a.y + i * dy, a.x + i * dx)).or_default();
            if i < steps {
                *arms |= arm_of(d, 1);
            }
            if i > 0 {
                *arms |= arm_of(opposite(d), 1);
            }
        }
    }

    /// A path from `origin`: an arc is the two sides of its corner.
    fn path(&mut self, p: &TrackPath, (ox, oy): (f64, f64), cell: impl Fn(f64, f64) -> Cell) {
        let mut from = (p.start.0 + ox, p.start.1 + oy);
        for s in &p.segments {
            let to = match *s {
                Segment::Line(x, y) | Segment::Arc(_, _, x, y) => (x + ox, y + oy),
            };
            let (a, b) = (cell(from.0, from.1), cell(to.0, to.1));
            if let Segment::Arc(_, sweep, ..) = *s {
                // `cross` of the corner at (from.x, to.y).
                let cross = -(from.1 - to.1) * (to.0 - from.0);
                let corner = if (cross > 0.0) == sweep {
                    cell(to.0, from.1)
                } else {
                    cell(from.0, to.1)
                };
                self.line(a, corner);
                self.line(corner, b);
                self.turns.insert((corner.y, corner.x));
            } else {
                self.line(a, b);
            }
            from = to;
        }
    }

    fn paint(&self, canvas: &mut Canvas, glyphs: &GlyphSet) {
        for (&(y, x), &arms) in &self.arms {
            let round = &glyphs.rounded;
            let corner = [
                (RIGHT, DOWN, round.tl),
                (LEFT, DOWN, round.tr),
                (UP, RIGHT, round.bl),
                (UP, LEFT, round.br),
            ]
            .into_iter()
            .find(|&(a, b, _)| arms == arm_of(a, 1) | arm_of(b, 1))
            .filter(|_| self.turns.contains(&(y, x)));
            let glyph = corner.map(|c| c.2).or_else(|| glyph_for(arms, glyphs));
            if let Some(glyph) = glyph {
                canvas.draw(x, y, glyph);
            }
        }
    }
}

/// `leaf`: a terminal, a nonterminal or a special in its box.
fn leaf(
    canvas: &mut Canvas,
    glyphs: &GlyphSet,
    e: &Expr<'_>,
    (ox, oy): (f64, f64),
    cell: impl Fn(f64, f64) -> Cell,
) {
    let Some(bx) = &e.r#box else { return };
    let (a, b) = (cell(ox, oy), cell(ox + bx.width, oy + bx.height));
    let rect = CellRect::new(a.x, a.y, b.x - a.x + 1, b.y - a.y + 1);
    match e.kind {
        NodeKind::Special => draw_frame(canvas, &glyphs.dotted, &rect),
        NodeKind::Terminal if !glyphs.unicode => {
            let stroke = Stroke {
                tl: '/',
                tr: '\\',
                bl: '\\',
                br: '/',
                ..glyphs.solid
            };
            draw_frame(canvas, &stroke, &rect);
        }
        kind => {
            let form = if kind == NodeKind::Terminal {
                BoxShape::Rounded
            } else {
                BoxShape::Square
            };
            let options = BoxOptions {
                form,
                ..BoxOptions::default()
            };
            draw_box(canvas, glyphs, &rect, &options);
        }
    }
    if let Some(text) = &e.text {
        let shown = cell_text(&text.text);
        let room = (rect.width - 2 - cell_width(&shown)).div_euclid(2).max(0);
        draw_text(canvas, a.x + 1 + room, cell(0.0, oy + text.y).y, &shown);
    }
}

pub(crate) fn ascii(model: &RailroadModel, ctx: &RenderContext<'_>) -> Result<String> {
    let layout = layout(model, ctx);
    let glyphs = ctx.ascii.glyphs();
    let top = layout.rules.first().map_or(0.0, |r| r.origin_y);
    let cell = |x: f64, y: f64| Cell::new(x.floor() as i64, (y - top).floor() as i64);
    let mut canvas = Canvas::new();
    let mut track = Track::default();
    for r in &layout.rules {
        let d = &r.definition;
        let mut stack = vec![(d, d.x, r.origin_y + d.y)];
        while let Some((e, x, y)) = stack.pop() {
            leaf(&mut canvas, glyphs, e, (x, y), cell);
            for p in &e.paths {
                track.path(p, (x, y), cell);
            }
            stack.extend(e.children.iter().map(|c| (c, x + c.x, y + c.y)));
        }
        for p in [&r.lead_in, &r.lead_out] {
            track.path(p, (0.0, r.origin_y), cell);
        }
    }
    track.paint(&mut canvas, glyphs);
    for r in &layout.rules {
        let at = cell(r.label.x, r.origin_y + r.label.y);
        draw_text(&mut canvas, at.x, at.y, &cell_text(&r.label.text));
        for m in [&r.start, &r.end] {
            let at = cell(m.cx, r.origin_y + m.cy);
            canvas.set(at.x, at.y, glyphs.circle);
        }
    }
    canvas.text()
}
