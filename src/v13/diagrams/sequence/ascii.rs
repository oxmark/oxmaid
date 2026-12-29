//! The sequence diagram's text output, `src/ascii/draw.ts`: lifelines, frames and messages
//! drawn in the layout's cells, then every label over them.

use super::layout::{layout, MessageLayout, Placed, Rect, SequenceLayout};
use super::{Central, Head, ParticipantKind, SequenceModel};
use crate::v13::core::ascii::{
    arm_of, cell_width, draw_box, draw_text, glyph_for, BoxOptions, BoxShape, Canvas, Cell,
    CellRect, Dir4, GlyphSet, DOWN, LEFT, RIGHT, UP,
};
use crate::v13::core::config::value::Value;
use crate::v13::core::config::ConfigExt;
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::style::js_trim;
use crate::v13::core::text::MeasuredLabel;
use crate::v13::shared::ascii::sequence::{clear, column, draw_run, open_head, row, stub};
use crate::v13::shared::ascii::{text_of, trimmed, widest};
use crate::Result;

/// `headGlyph`.
fn head_glyph(glyphs: &GlyphSet, head: Head, d: Dir4) -> char {
    let harpoon = |left, right| match (glyphs.unicode, d == LEFT) {
        (false, _) => glyphs.head[usize::from(d)],
        (true, true) => left,
        (true, false) => right,
    };
    match head {
        Head::Arrow => glyphs.head[usize::from(d)],
        Head::Cross => glyphs.cross,
        Head::Open => open_head(d),
        Head::SolidTop | Head::StickTop => harpoon('↼', '⇀'),
        Head::SolidBottom | Head::StickBottom => harpoon('↽', '⇁'),
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Align {
    Left,
    Center,
    Right,
}

impl Align {
    fn of(value: Option<&Value>) -> Align {
        match value.and_then(Value::as_str) {
            Some("left") => Align::Left,
            Some("right") => Align::Right,
            _ => Align::Center,
        }
    }
}

/// A label written once every line is drawn.
enum Late<'a> {
    Label(&'a Placed, Align),
    /// One line of a label, at a place.
    Line(&'a MeasuredLabel, usize, i64, i64),
    /// A box's label on its top border.
    Border {
        text: String,
        x: i64,
        y: i64,
        sides: (i64, i64),
    },
    /// A fragment's keyword on the first free run of its top border.
    Keyword {
        text: String,
        y: i64,
        sides: (i64, i64),
    },
}

struct Drawing<'a> {
    canvas: Canvas,
    glyphs: &'static GlyphSet,
    late: Vec<Late<'a>>,
    dx: f64,
    dy: f64,
}

/// `writeLabel`.
fn write_label(canvas: &mut Canvas, label: &MeasuredLabel, x: i64, y: i64, w: i64, align: Align) {
    for i in 0..label.lines.len() {
        let line = text_of(label, i);
        let room = w - cell_width(&line);
        let left = match align {
            Align::Left => 0,
            Align::Center => room.div_euclid(2),
            Align::Right => room,
        };
        draw_text(canvas, x + left, y + i as i64, &line);
    }
}

/// `onBorder`: text in a border, a blank on either side.
fn on_border(canvas: &mut Canvas, x: i64, y: i64, text: &str, (left, right): (i64, i64)) {
    if x - 1 > left {
        canvas.set(x - 1, y, ' ');
    }
    let end = draw_text(canvas, x, y, text);
    if end < right {
        canvas.set(end, y, ' ');
    }
}

/// `plainRun`: where `length` cells of plain border start.
fn plain_run(canvas: &Canvas, h: char, from: i64, to: i64, y: i64, length: i64) -> Option<i64> {
    let mut run = 0;
    (from..=to).find_map(|x| {
        run = if canvas.get(x, y) == h { run + 1 } else { 0 };
        (run == length).then_some(x - length + 1)
    })
}

impl<'a> Drawing<'a> {
    fn x(&self, x: f64) -> i64 {
        (x + self.dx) as i64
    }

    fn y(&self, y: f64) -> i64 {
        (y + self.dy) as i64
    }

    fn rect(&self, r: &Rect) -> CellRect {
        CellRect::new(self.x(r.x), self.y(r.y), r.width as i64, r.height as i64)
    }

    fn head(&mut self, head: Option<Head>, x: i64, y: i64, d: Dir4) {
        if let Some(head) = head {
            self.canvas.set(x, y, head_glyph(self.glyphs, head, d));
        }
    }

    fn boxes(&mut self, layout: &'a SequenceLayout<'_>) {
        for b in &layout.boxes {
            let r = self.rect(&b.rect);
            draw_box(&mut self.canvas, self.glyphs, &r, &BoxOptions::default());
            let Some(label) = &b.label else { continue };
            let text = text_of(&label.text, 0);
            let x = r.x + (r.width - cell_width(&text)).div_euclid(2).max(1);
            self.late.push(Late::Border {
                text,
                x,
                y: r.y,
                sides: (r.x, r.right()),
            });
            let (x, y) = (self.x(label.x), self.y(label.y));
            for i in 1..label.text.lines.len() {
                self.late.push(Late::Line(&label.text, i, x, y + i as i64));
            }
        }
    }

    fn lifelines(&mut self, layout: &SequenceLayout<'_>) {
        for p in &layout.participants {
            let x = self.x(p.lifeline_x);
            for y in self.y(p.y1)..self.y(p.y2) {
                self.canvas.draw(x, y, self.glyphs.dotted.v);
            }
        }
    }

    fn fragments(&mut self, layout: &'a SequenceLayout<'_>) {
        for f in &layout.fragments {
            let r = self.rect(&f.rect);
            let r = CellRect::new(r.x, r.y, r.width + 1, r.height + 1);
            draw_box(&mut self.canvas, self.glyphs, &r, &BoxOptions::default());
            for s in &f.sections {
                let y = self.y(s.y);
                if r.width > 2 {
                    let line = row(r.x + 1, r.right() - 1, y);
                    draw_run(&mut self.canvas, self.glyphs, &line, true);
                }
                stub(&mut self.canvas, self.glyphs, r.x, y, RIGHT);
                stub(&mut self.canvas, self.glyphs, r.right(), y, LEFT);
                if let Some(label) = &s.label {
                    self.late.push(Late::Label(label, Align::Center));
                }
            }
            self.late.push(Late::Keyword {
                text: text_of(&f.tab.text, 0),
                y: r.y,
                sides: (r.x, r.right()),
            });
            if let Some(title) = &f.title {
                self.late.push(Late::Label(title, Align::Center));
            }
        }
    }

    fn activations(&mut self, layout: &SequenceLayout<'_>) {
        let Some(heavy) = glyph_for(arm_of(UP, 2) | arm_of(DOWN, 2), self.glyphs) else {
            return;
        };
        for a in &layout.activations {
            let r = self.rect(&a.rect);
            let x = r.right();
            for y in r.y..=r.y + r.height {
                let here = self.canvas.get(x, y);
                if here == ' ' || here == self.glyphs.dotted.v || here == heavy {
                    self.canvas.set(x, y, heavy);
                }
            }
        }
    }

    /// The lifeline of a participant, by its id.
    fn lifeline(
        &self,
        model: &SequenceModel,
        layout: &SequenceLayout<'_>,
        id: &str,
    ) -> Option<i64> {
        layout
            .participants
            .iter()
            .find(|p| model.participants[p.index].id == id)
            .map(|p| self.x(p.lifeline_x))
    }

    fn message(
        &mut self,
        model: &SequenceModel,
        layout: &SequenceLayout<'_>,
        m: &MessageLayout<'_>,
    ) {
        let glyphs = self.glyphs;
        let central = m.msg.central;
        let from_circle = matches!(central, Some(Central::From | Central::Both));
        let to_circle = matches!(central, Some(Central::To | Central::Both));
        let (start, end) = m.msg.arrow.heads();
        let dotted = m.msg.arrow.is_dotted();
        let y = self.y(m.y);
        let start_x = self.x(m.start_x);
        let from = central.and_then(|_| self.lifeline(model, layout, &m.msg.from));
        if let Some((right, bottom)) = m.self_loop {
            let (right, bottom) = (self.x(right), self.y(bottom));
            let lifeline = from.unwrap_or(start_x - 1);
            let first = if central.is_some() {
                lifeline + 1
            } else {
                start_x
            };
            let mut cells = row(first, right, y);
            cells.extend((y + 1..=bottom).map(|j| Cell::new(right, j)));
            cells.extend(row(right - 1, first, bottom));
            draw_run(&mut self.canvas, glyphs, &cells, dotted);
            if from_circle {
                self.canvas.set(lifeline, y, glyphs.circle);
            } else {
                stub(&mut self.canvas, glyphs, first - 1, y, RIGHT);
            }
            if to_circle {
                self.canvas.set(lifeline, bottom, glyphs.circle);
            }
            self.head(end, first, bottom, LEFT);
            self.head(start, first, y, LEFT);
            return;
        }
        let stop_x = self.x(m.stop_x);
        let (d, back, step) = if stop_x >= start_x {
            (RIGHT, LEFT, 1)
        } else {
            (LEFT, RIGHT, -1)
        };
        let from = from.filter(|_| from_circle);
        let first = from.map_or(start_x, |x| x + step);
        draw_run(&mut self.canvas, glyphs, &row(first, stop_x, y), dotted);
        if !from_circle {
            stub(&mut self.canvas, glyphs, first - step, y, d);
        }
        self.head(end, stop_x, y, d);
        self.head(start, first, y, back);
        let to = self
            .lifeline(model, layout, &m.msg.to)
            .filter(|_| to_circle);
        for x in from.into_iter().chain(to) {
            self.canvas.set(x, y, glyphs.circle);
        }
    }

    fn notes(&mut self, layout: &'a SequenceLayout<'_>, align: Align) {
        for n in &layout.notes {
            let r = self.rect(&n.rect);
            clear(&mut self.canvas, &r);
            draw_box(&mut self.canvas, self.glyphs, &r, &BoxOptions::default());
            for b in &layout.boxes {
                let b = self.rect(&b.rect);
                for x in [b.x, b.right()] {
                    if x > r.x && x < r.right() {
                        let side = column(x, r.y, r.bottom());
                        draw_run(&mut self.canvas, self.glyphs, &side, false);
                    }
                }
            }
            self.late.push(Late::Label(&n.label, align));
        }
    }

    fn participants(&mut self, model: &SequenceModel, layout: &SequenceLayout<'_>) {
        for p in &layout.participants {
            let form = match model.participants[p.index].kind {
                ParticipantKind::Actor => BoxShape::Rounded,
                ParticipantKind::Database => BoxShape::Caps,
                _ => BoxShape::Square,
            };
            let options = BoxOptions {
                form,
                ..BoxOptions::default()
            };
            let lifeline = self.x(p.lifeline_x);
            for (top, joint) in [(Some(p.top), DOWN), (p.bottom, UP)] {
                let Some(top) = top else { continue };
                let r = self.rect(&Rect {
                    x: p.x,
                    y: top,
                    width: p.width,
                    height: p.height,
                });
                clear(&mut self.canvas, &r);
                draw_box(&mut self.canvas, self.glyphs, &r, &options);
                let (border, outside) = if joint == DOWN {
                    (r.bottom(), r.bottom() + 1)
                } else {
                    (r.y, r.y - 1)
                };
                if self.canvas.get(lifeline, outside) != ' ' {
                    if let Some(g) = glyph_for(arm_of(joint, 1), self.glyphs) {
                        self.canvas.draw(lifeline, border, g);
                    }
                }
                let y = r.y + p.label_y as i64 - p.label.lines.len() as i64 / 2;
                write_label(&mut self.canvas, &p.label, r.x, y, r.width, Align::Center);
            }
        }
    }

    fn labels(&mut self) {
        for late in std::mem::take(&mut self.late) {
            match late {
                Late::Label(p, align) => {
                    let (x, y) = (self.x(p.x), self.y(p.y));
                    write_label(&mut self.canvas, &p.text, x, y, p.width as i64, align);
                }
                Late::Line(label, i, x, y) => {
                    draw_text(&mut self.canvas, x, y, &text_of(label, i));
                }
                Late::Border { text, x, y, sides } => {
                    on_border(&mut self.canvas, x, y, &text, sides)
                }
                Late::Keyword { text, y, sides } => {
                    let (left, right) = sides;
                    let length = cell_width(&text) + 2;
                    let h = self.glyphs.solid.h;
                    let at = plain_run(&self.canvas, h, left + 1, right - 1, y, length);
                    let x = at.unwrap_or(left + 1) + 1;
                    on_border(&mut self.canvas, x, y, &text, sides);
                }
            }
        }
    }
}

pub(crate) fn ascii(model: &SequenceModel, ctx: &RenderContext<'_>) -> Result<String> {
    let layout = layout(model, ctx);
    let mut d = Drawing {
        canvas: Canvas::new(),
        glyphs: ctx.ascii.glyphs(),
        late: Vec::new(),
        dx: -layout.bounds.x,
        dy: -layout.bounds.y,
    };
    d.boxes(&layout);
    d.lifelines(&layout);
    d.fragments(&layout);
    d.activations(&layout);
    let message_align = Align::of(ctx.config.at("sequence.messageAlign"));
    for m in &layout.messages {
        d.message(model, &layout, m);
        if let Some(label) = &m.label {
            d.late.push(Late::Label(label, message_align));
        }
    }
    d.notes(&layout, Align::of(ctx.config.at("sequence.noteAlign")));
    d.participants(model, &layout);
    if let Some(title) = &layout.title {
        d.late.push(Late::Label(title, Align::Center));
    }
    d.labels();

    let mut lines = trimmed(d.canvas.lines()?);
    let title = ctx.title.map(js_trim).unwrap_or_default();
    if layout.title.is_none() && !title.is_empty() {
        let mut heading = Canvas::new();
        let left = (widest(&lines) - cell_width(title)).div_euclid(2).max(0);
        draw_text(&mut heading, left, 0, title);
        let mut all = heading.lines()?;
        all.push(String::new());
        all.append(&mut lines);
        lines = all;
    }
    Ok(lines.join("\n"))
}
