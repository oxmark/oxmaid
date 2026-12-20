//! The first pass (v12 `calculateLoopBounds`): `src/layout/geometry.ts`. The x geometry of
//! every message and note with the activations open at that point, and the reach of each
//! fragment, which its titles wrap to.

use super::{half, Env, ARROW_GAP, CENTRAL_BIDI_OFFSET, CENTRAL_OFFSET, LIFELINE_HALF};
use crate::v13::core::text::MeasuredLabel;
use crate::v13::diagrams::sequence::{Central, Message, Note, Placement, Statement};

/// A message's x geometry.
#[derive(Debug, Clone)]
pub(crate) struct MessageX {
    pub startx: f64,
    pub stopx: f64,
    pub width: f64,
    pub from_bounds: f64,
    pub to_bounds: f64,
    pub label: MeasuredLabel,
    /// The label wraps inside the span (D724).
    pub inside: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct NoteX {
    pub startx: f64,
    pub width: f64,
    pub label: MeasuredLabel,
}

/// A fragment's horizontal reach.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Reach {
    pub from: f64,
    pub to: f64,
    pub width: f64,
}

pub(crate) struct Geometry {
    pub messages: Vec<Option<MessageX>>,
    pub notes: Vec<Option<NoteX>>,
    pub reach: Vec<Option<Reach>>,
}

struct Bar {
    actor: usize,
    startx: f64,
    stopx: f64,
}

/// The x of a new activation bar on column `c` with `depth` bars already open on it.
pub(crate) fn bar_x(env: &Env<'_>, c: usize, depth: usize) -> f64 {
    env.center(c) + half((depth as f64 - 1.0) * env.m.activation_width)
}

struct XPass<'e, 'a> {
    env: &'e Env<'a>,
    g: Geometry,
    open: Vec<Bar>,
    stack: Vec<usize>,
}

impl XPass<'_, '_> {
    fn visit(&mut self, list: &[Statement]) {
        for s in list {
            match s {
                Statement::Fragment(f) => {
                    self.g.reach[f.index] = Some(Reach {
                        from: f64::INFINITY,
                        to: f64::NEG_INFINITY,
                        width: 0.0,
                    });
                    self.stack.push(f.index);
                    for section in &f.sections {
                        self.visit(&section.statements);
                    }
                    self.stack.pop();
                }
                Statement::Rect(r) => self.visit(&r.statements),
                Statement::Activation {
                    participant,
                    active,
                    ..
                } => {
                    if *active {
                        self.activate(participant);
                    } else {
                        self.deactivate(participant);
                    }
                }
                Statement::Note(n) => self.note(n),
                Statement::Message(m) => self.message(m),
                Statement::Autonumber { .. } => {}
            }
        }
    }

    fn activate(&mut self, actor: &str) {
        let Some(c) = self.env.col(actor) else { return };
        let depth = self.open.iter().filter(|a| a.actor == c).count();
        let x = bar_x(self.env, c, depth);
        self.open.push(Bar {
            actor: c,
            startx: x,
            stopx: x + self.env.m.activation_width,
        });
    }

    fn deactivate(&mut self, actor: &str) {
        let Some(c) = self.env.col(actor) else { return };
        if let Some(i) = self.open.iter().rposition(|a| a.actor == c) {
            self.open.remove(i);
        }
    }

    /// The x span of a lifeline and the bars open on it.
    fn bar_bounds(&self, c: usize) -> (f64, f64) {
        let center = self.env.center(c);
        let mut left = center - LIFELINE_HALF;
        let mut right = center + LIFELINE_HALF;
        for a in self.open.iter().filter(|a| a.actor == c) {
            left = left.min(a.startx);
            right = right.max(a.stopx);
        }
        (left, right)
    }

    fn message(&mut self, s: &Message) {
        let env = self.env;
        let (Some(from), Some(to)) = (env.col(&s.from), env.col(&s.to)) else {
            return;
        };
        let g = self.message_x(s, from, to);
        let lbw = env.m.label_box_width;
        let fx = env.columns[from].x;
        let fw = env.columns[from].width;
        let tx = env.columns[to].x;
        for &ri in &self.stack {
            let Some(r) = self.g.reach[ri].as_mut() else {
                continue;
            };
            if g.startx == g.stopx {
                r.from = (fx - half(g.width)).min(fx - half(fw)).min(r.from);
                r.to = (tx + half(g.width)).max(tx + half(fw)).max(r.to);
                r.width = r.width.max((r.to - r.from).abs()) - lbw;
            } else {
                r.from = g.startx.min(r.from);
                r.to = g.stopx.max(r.to);
                r.width = r.width.max(g.width) - lbw;
            }
        }
        self.g.messages[s.index] = Some(g);
        match s.activation {
            Some(true) => self.activate(&s.to),
            Some(false) => self.deactivate(&s.from),
            None => {}
        }
    }

    /// Whether no shown column stands between `a` and `b`.
    fn neighbours(&self, a: usize, b: usize) -> bool {
        (a.min(b) + 1..a.max(b)).all(|k| !self.env.columns[k].visible)
    }

    fn message_x(&self, s: &Message, from: usize, to: usize) -> MessageX {
        let env = self.env;
        let m = &env.m;
        let (from_left, from_right) = self.bar_bounds(from);
        let (to_left, to_right) = self.bar_bounds(to);
        let right = from_left <= to_left;
        let mut startx = if right { from_right } else { from_left };
        let mut stopx = if right { to_left } else { to_right };
        let toward = |v: f64| if right { -v } else { v };
        if s.arrow != crate::v13::diagrams::sequence::Arrow::SolidOpen {
            stopx += toward(m.message_end_gap);
        }
        if s.arrow.is_bidirectional() {
            startx -= toward(m.message_end_gap);
        }
        if matches!(s.central, Some(Central::From | Central::Both)) {
            startx += CENTRAL_OFFSET;
            if s.arrow.is_bidirectional() && !right {
                startx -= CENTRAL_BIDI_OFFSET;
            }
        }
        if s.from == s.to {
            stopx = startx;
        } else {
            let to_bar = (to_left - to_right).abs() > 2.0 * LIFELINE_HALF;
            let activates = s.activation == Some(true)
                || matches!(s.central, Some(Central::To | Central::Both));
            if activates && !to_bar {
                stopx += toward(half(m.activation_width) - LIFELINE_HALF);
            }
            if !s.arrow.no_head_gap() {
                stopx += toward(ARROW_GAP);
            }
            if s.arrow.start_gap() {
                startx -= toward(ARROW_GAP);
            }
        }
        let span = (startx - stopx).abs();
        let wrap = s.wrap.unwrap_or(env.auto_wrap) && !s.text.is_empty();
        let inside = s.from != s.to && self.neighbours(from, to);
        let (max, keep) = if !wrap {
            (f64::INFINITY, false)
        } else if inside {
            ((span - 2.0 * m.wrap_padding).max(1.0), true)
        } else {
            ((span + 2.0 * m.wrap_padding).max(m.wrap_width()), false)
        };
        let label = env.measure(&s.text, &env.fonts.message, max, keep, false);
        let own = if wrap {
            0.0
        } else {
            label.width + 2.0 * m.wrap_padding
        };
        let all = [from_left, from_right, to_left, to_right];
        MessageX {
            startx,
            stopx,
            width: own.max(span + 2.0 * m.wrap_padding).max(m.width),
            from_bounds: all.iter().copied().fold(f64::INFINITY, f64::min),
            to_bounds: all.iter().copied().fold(f64::NEG_INFINITY, f64::max),
            label,
            inside: keep,
        }
    }

    fn note(&mut self, s: &Note) {
        let env = self.env;
        let (Some(from), Some(to)) = (
            env.col(&s.participants[0]),
            env.col(s.participants.get(1).unwrap_or(&s.participants[0])),
        ) else {
            return;
        };
        let g = self.note_x(s, from, to);
        let lbw = env.m.label_box_width;
        for &ri in &self.stack {
            let Some(r) = self.g.reach[ri].as_mut() else {
                continue;
            };
            r.from = r.from.min(g.startx);
            r.to = r.to.max(g.startx + g.width);
            r.width = r.width.max((r.from - r.to).abs()) - lbw;
        }
        self.g.notes[s.index] = Some(g);
    }

    fn note_x(&self, s: &Note, from: usize, to: usize) -> NoteX {
        let env = self.env;
        let m = &env.m;
        let wrap = s.wrap.unwrap_or(env.auto_wrap) && !s.text.is_empty();
        let font = &env.fonts.note;
        let ww = m.wrap_width();
        let mut text = env.measure(
            &s.text,
            font,
            if wrap { ww } else { f64::INFINITY },
            false,
            false,
        );
        let pad = 2.0 * m.note_margin.x;
        let fc = &env.columns[from];
        let tc = &env.columns[to];
        let halves = half(fc.width) + half(tc.width);
        let (width, startx);
        match s.placement {
            Placement::Right => {
                width = if wrap {
                    ww.max(text.width)
                } else {
                    halves.max(text.width + pad)
                };
                startx = fc.x + half(fc.width + m.actor_margin);
            }
            Placement::Left => {
                width = if wrap {
                    ww.max(text.width + pad)
                } else {
                    halves.max(text.width + pad)
                };
                startx = fc.x - width + half(fc.width - m.actor_margin);
            }
            Placement::Over if from == to => {
                let wide = (if wrap { ww } else { m.width }).max(fc.width);
                text = env.measure(
                    &s.text,
                    font,
                    if wrap { wide } else { f64::INFINITY },
                    false,
                    false,
                );
                width = if wrap {
                    wide
                } else {
                    wide.max(text.width + pad)
                };
                startx = fc.x + half(fc.width - width);
            }
            Placement::Over => {
                let a = env.center(from);
                let z = env.center(to);
                width = (a - z).abs() + m.actor_margin;
                startx = a.min(z) - half(m.actor_margin);
            }
        }
        if wrap {
            text = env.measure(&s.text, font, width - 2.0 * m.wrap_padding, false, false);
        }
        NoteX {
            startx,
            width,
            label: text,
        }
    }
}

/// Runs the first pass over the model's statements.
pub(crate) fn geometry_of(statements: &[Statement], env: &Env<'_>) -> Geometry {
    let model = env.model;
    let mut pass = XPass {
        env,
        g: Geometry {
            messages: vec![None; model.messages],
            notes: vec![None; model.notes],
            reach: vec![None; model.fragments],
        },
        open: Vec::new(),
        stack: Vec::new(),
    };
    pass.visit(statements);
    pass.g
}
