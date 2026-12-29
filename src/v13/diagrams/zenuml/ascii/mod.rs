//! ZenUML's text output, `src/ascii.ts`: its cell [`layout`](mod@layout) drawn with the
//! sequence diagram's lines and arrowheads.

mod layout;

use self::layout::{layout, Column, Fragment, Layout, Message, MessageKind};
use super::ZenumlModel;
use crate::v13::core::ascii::{
    arm_of, check_cell_work, draw_box, glyph_for, BoxOptions, Canvas, Cell, CellRect, GlyphSet,
    DOWN, LEFT, RIGHT, UP,
};
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::text::MeasuredLabel;
use crate::v13::shared::ascii::sequence::{clear, draw_run, open_head, row, stub};
use crate::v13::shared::ascii::{cells_of, finish, text_title, write_label};
use crate::v13::shared::layout::Rect;
use crate::Result;

struct Drawing<'a> {
    canvas: Canvas,
    glyphs: &'static GlyphSet,
    layout: &'a Layout<'a>,
}

impl Drawing<'_> {
    fn x(&self, x: f64) -> i64 {
        (x.floor() - self.layout.bounds.x) as i64
    }

    fn y(&self, y: f64) -> i64 {
        (y.floor() - self.layout.bounds.y) as i64
    }

    fn rect(&self, r: &Rect) -> CellRect {
        CellRect::new(self.x(r.x), self.y(r.y), r.width as i64, r.height as i64)
    }

    /// A label around its centre.
    fn label(&mut self, label: &MeasuredLabel, x: f64, y: f64) {
        let (left, top) = (
            self.x(x - label.width / 2.0),
            self.y(y - label.height / 2.0),
        );
        let bullet = (!self.glyphs.unicode).then_some('-');
        write_label(
            &mut self.canvas,
            label,
            left,
            top,
            label.width as i64,
            bullet,
        );
    }

    /// A label around the centre of a box.
    fn label_in(&mut self, label: &MeasuredLabel, r: &Rect) {
        self.label(label, r.x + r.width / 2.0, r.y + r.height / 2.0);
    }

    fn frame(&mut self, r: &CellRect) {
        draw_box(&mut self.canvas, self.glyphs, r, &BoxOptions::default());
    }

    /// A box over what is drawn.
    fn opaque_box(&mut self, r: &Rect) {
        let r = self.rect(r);
        clear(&mut self.canvas, &r);
        self.frame(&r);
    }

    fn groups(&mut self) {
        for (r, label) in &self.layout.groups {
            let cells = self.rect(r);
            self.frame(&cells);
            if let Some(label) = label {
                self.label(label, r.x + r.width / 2.0, r.y + 1.0 + label.height / 2.0);
            }
        }
    }

    fn lifelines(&mut self) {
        for p in &self.layout.participants {
            let x = self.x(p.center);
            for y in self.y(p.lifeline_top())..self.y(p.bottom) {
                self.canvas.draw(x, y, self.glyphs.dotted.v);
            }
        }
        let Some(heavy) = glyph_for(arm_of(UP, 2) | arm_of(DOWN, 2), self.glyphs) else {
            return;
        };
        for a in &self.layout.activations {
            let x = self.x(self.layout.participants[a.column].center);
            for y in self.y(a.rect.y)..=self.y(a.rect.y + a.rect.height) {
                self.canvas.set(x, y, heavy);
            }
        }
    }

    fn fragment(&mut self, f: &Fragment) {
        let r = self.rect(&f.rect);
        self.frame(&r);
        self.label_in(&f.tab, &f.tab_rect);
        if let Some(g) = &f.guard {
            self.label(&g.label, g.x, g.y);
        }
        for (y, label) in &f.sections {
            let y = self.y(*y);
            let line = row(r.x + 1, r.right() - 1, y);
            draw_run(&mut self.canvas, self.glyphs, &line, true);
            stub(&mut self.canvas, self.glyphs, r.x, y, RIGHT);
            stub(&mut self.canvas, self.glyphs, r.right(), y, LEFT);
            self.label(&label.label, label.x, label.y + 0.5);
        }
    }

    fn annotations(&mut self) {
        for c in &self.layout.comments {
            self.opaque_box(&c.rect);
            self.label_in(&c.label, &c.rect);
        }
        for r in &self.layout.refs {
            self.opaque_box(&r.rect);
            self.label_in(&r.tab, &r.tab_rect);
            let y = r.rect.y + r.tab_rect.height + r.label.height / 2.0;
            self.label(&r.label, r.rect.x + r.rect.width / 2.0, y);
        }
        for d in &self.layout.dividers {
            let line = row(self.x(d.x1), self.x(d.x2), self.y(d.y));
            draw_run(&mut self.canvas, self.glyphs, &line, false);
            self.label_in(&d.label, &d.label_rect);
        }
    }

    fn message(&mut self, m: &Message) {
        let layout = self.layout;
        let (source, target) = (&layout.participants[m.from], &layout.participants[m.to]);
        let rightward = source.center <= target.center;
        let start = self.x(source.center);
        let y = self.y(m.y);
        let head = if m.self_loop.is_some() || !rightward {
            LEFT
        } else {
            RIGHT
        };
        let arrow = if m.kind == MessageKind::Async {
            open_head(head)
        } else {
            self.glyphs.head[usize::from(head)]
        };
        let dashed = m.kind == MessageKind::Return;
        if let Some((right, bottom)) = m.self_loop {
            let (right, bottom) = (self.x(right), self.y(bottom));
            let line = cells_of(&[
                Cell::new(start + 1, y),
                Cell::new(right, y),
                Cell::new(right, bottom),
                Cell::new(start + 1, bottom),
            ]);
            draw_run(&mut self.canvas, self.glyphs, &line, dashed);
            self.canvas.set(start + 1, bottom, arrow);
        } else {
            let to_box = target.created
                && m.kind == MessageKind::Create
                && m.y >= target.top
                && m.y < target.lifeline_top();
            let end = self.x(match (to_box, rightward) {
                (false, _) => target.center,
                (true, true) => target.x,
                (true, false) => target.right() - 1.0,
            });
            let step = if rightward { 1 } else { -1 };
            let line = row(start + step, end - step, y);
            draw_run(&mut self.canvas, self.glyphs, &line, dashed);
            self.canvas.set(end - step, y, arrow);
        }
        let side = if rightward { RIGHT } else { LEFT };
        stub(&mut self.canvas, self.glyphs, start, y, side);
        self.label(&m.label, m.label_x, m.label_y);
    }

    fn participant(&mut self, p: &Column<'_>, y: f64) {
        if p.is_implicit_starter() {
            let at = (self.x(p.center), self.y(y + p.height - 1.0));
            self.canvas.set(at.0, at.1, self.glyphs.circle);
            return;
        }
        self.opaque_box(&Rect::new(p.x, y, p.width, p.height));
        let stack: f64 = p.labels.iter().map(|l| l.height).sum();
        let mut at = y + ((p.height - stack) / 2.0).floor();
        for label in &p.labels {
            self.label(label, p.x + p.width / 2.0, at + label.height / 2.0);
            at += label.height;
        }
    }
}

pub(crate) fn ascii(model: &ZenumlModel, ctx: &RenderContext<'_>) -> Result<String> {
    let layout = &layout(model, ctx);
    // An empty layout has bounds, but draws no cells.
    if layout.title.is_some()
        || !layout.participants.is_empty()
        || !layout.groups.is_empty()
        || !model.statements.is_empty()
    {
        let work = layout.bounds.width * layout.bounds.height;
        check_cell_work(work, ctx.limits.max_layout_work)?;
    }
    let mut d = Drawing {
        canvas: Canvas::new(),
        glyphs: ctx.ascii.glyphs(),
        layout,
    };
    d.groups();
    d.lifelines();
    layout.fragments.iter().for_each(|f| d.fragment(f));
    d.annotations();
    layout.messages.iter().for_each(|m| d.message(m));
    for p in &layout.participants {
        d.participant(p, p.top);
        if layout.mirror_actors && !p.is_implicit_starter() {
            d.participant(p, p.bottom);
        }
    }
    let mut title = None;
    match &layout.title {
        Some(t) => d.label(&t.label, t.x, t.y),
        None => title = text_title(ctx.title, ctx),
    }
    finish(&d.canvas, title.as_ref(), ctx.ascii.max_width)
}
