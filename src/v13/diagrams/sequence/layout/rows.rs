//! The second pass (v12's `draw` loop without the drawing): `src/layout/rows.ts`. Moves down
//! the statements, giving each message, note, activation, fragment and rect its rows.

use std::collections::HashMap;

use super::geometry::{bar_x, Geometry, MessageX};
use super::{
    align_x, column_span, glyph_lifeline, half, ActivationLayout, Bounds, Env, FragmentLayout,
    MessageLayout, NoteLayout, Placed, Rect, RectLayout, SectionLayout, ACTIVATION_LEAD,
    ACTIVATION_MIN, ACTIVATION_RISE, ACTIVATION_SHORT_LEAD, ACTIVATION_SHORT_TAIL, CREATE_GAP,
    DATABASE_TEXT_MARGINS, LIFELINE_HALF, MESSAGE_LEAD, MESSAGE_RISE, NUMBER_LABEL_GAP,
    NUMBER_RADIUS, SELF_LOOP_ADVANCE, SELF_LOOP_DROP, SELF_LOOP_REACH, SELF_LOOP_RESERVE,
    SELF_LOOP_RISE, SELF_LOOP_SQUARE_DROP, SYMBOL_WIDTH,
};
use crate::v13::core::text::MeasuredLabel;
use crate::v13::diagrams::sequence::{
    Central, Fragment, Message, Note, ParticipantKind, SeqRect, Statement,
};

/// Where the lifeline starts below the top of a column's symbol.
pub(crate) fn lifeline_offset(env: &Env<'_>, c: usize) -> f64 {
    let m = &env.m;
    let h = env.columns[c].height;
    if m.glyph_band > 0.0 {
        return h;
    }
    let kind = env.kind(c);
    if kind == ParticipantKind::Database {
        return h + DATABASE_TEXT_MARGINS * m.box_text_margin.y;
    }
    h.max(glyph_lifeline(kind))
}

struct OpenBar<'a> {
    actor: usize,
    participant: &'a str,
    startx: f64,
    stopx: f64,
    y: f64,
    depth: usize,
    ast: Option<&'a str>,
    message: Option<&'a str>,
    seq: usize,
}

pub(crate) struct Rows<'e, 'a> {
    env: &'e mut Env<'a>,
    geometry: Geometry,
    b: &'e mut Bounds,
    pub messages: Vec<MessageLayout<'a>>,
    pub notes: Vec<NoteLayout<'a>>,
    pub activations: Vec<ActivationLayout<'a>>,
    bar_starts: Vec<usize>,
    started: usize,
    pub fragments: Vec<Option<FragmentLayout<'a>>>,
    pub rects: Vec<Option<RectLayout<'a>>>,
    open: Vec<OpenBar<'a>>,
    created: HashMap<&'a str, usize>,
    destroyed: HashMap<&'a str, usize>,
}

impl<'e, 'a> Rows<'e, 'a> {
    pub(crate) fn new(env: &'e mut Env<'a>, geometry: Geometry, b: &'e mut Bounds) -> Self {
        let mut created = HashMap::new();
        let mut destroyed = HashMap::new();
        let model = env.model;
        for (i, p) in model.participants.iter().enumerate() {
            if let Some(a) = &p.created_by {
                created.insert(a.as_str(), i);
            }
            if let Some(a) = &p.destroyed_by {
                destroyed.insert(a.as_str(), i);
            }
        }
        Rows {
            created,
            destroyed,
            env,
            geometry,
            b,
            messages: Vec::new(),
            notes: Vec::new(),
            activations: Vec::new(),
            bar_starts: Vec::new(),
            started: 0,
            fragments: Vec::new(),
            rects: Vec::new(),
            open: Vec::new(),
        }
    }

    /// The column a message creates (`createdBy`), if any.
    fn created_by(&self, s: &Message) -> Option<usize> {
        self.created.get(s.ast.as_str()).copied()
    }

    fn destroyed_by(&self, s: &Message) -> Option<usize> {
        self.destroyed.get(s.ast.as_str()).copied()
    }

    pub(crate) fn statements(&mut self, list: &'a [Statement]) {
        for s in list {
            match s {
                Statement::Message(m) => self.message(m),
                Statement::Note(n) => self.note(n),
                Statement::Activation {
                    ast,
                    participant,
                    active,
                } => {
                    if *active {
                        self.activate(participant, Some(ast), None);
                    } else {
                        self.deactivate(participant);
                    }
                }
                Statement::Fragment(f) => self.fragment(f),
                Statement::Rect(r) => self.rect(r),
                Statement::Autonumber { .. } => {}
            }
        }
    }

    fn activate(&mut self, actor: &'a str, ast: Option<&'a str>, message: Option<&'a str>) {
        let Some(c) = self.env.col(actor) else { return };
        let depth = self.open.iter().filter(|a| a.actor == c).count();
        let x = bar_x(self.env, c, depth);
        self.open.push(OpenBar {
            actor: c,
            participant: actor,
            startx: x,
            stopx: x + self.env.m.activation_width,
            y: self.b.y + ACTIVATION_LEAD,
            depth,
            ast,
            message,
            seq: self.started,
        });
        self.started += 1;
    }

    fn deactivate(&mut self, actor: &str) {
        let Some(c) = self.env.col(actor) else { return };
        let Some(i) = self.open.iter().rposition(|a| a.actor == c) else {
            return;
        };
        let mut a = self.open.remove(i);
        let mut end = self.b.y;
        if a.y + ACTIVATION_MIN > end {
            a.y = end - ACTIVATION_SHORT_LEAD;
            end += ACTIVATION_SHORT_TAIL;
        }
        let mut at = self.bar_starts.len();
        while at > 0 && self.bar_starts[at - 1] > a.seq {
            at -= 1;
        }
        self.bar_starts.insert(at, a.seq);
        self.activations.insert(
            at,
            ActivationLayout {
                participant: a.participant,
                ast: a.ast,
                message: a.message,
                rect: Rect {
                    x: a.startx,
                    y: a.y,
                    width: a.stopx - a.startx,
                    height: end - a.y,
                },
                depth: a.depth,
            },
        );
        self.b.insert(a.startx, end - ACTIVATION_RISE, a.stopx, end);
    }

    /// v12's room between a message's text rows and its line.
    fn line_gap(&self, self_msg: bool) -> f64 {
        if !self_msg || !self.env.right_angles {
            self.env.m.box_margin.y
        } else {
            0.0
        }
    }

    fn self_loop(&self, g: &MessageX, line_y: f64) -> (f64, f64) {
        let m = &self.env.m;
        if self.env.right_angles {
            (
                g.startx + half(m.width).max(half(g.label.width)),
                line_y + SELF_LOOP_SQUARE_DROP,
            )
        } else {
            (g.startx + SELF_LOOP_REACH, line_y + SELF_LOOP_DROP)
        }
    }

    /// `boundMessage`: the rows of a message; the top of the row and the y of the line.
    fn bound_message(&mut self, g: &MessageX, self_msg: bool, reserve: f64) -> (f64, f64) {
        let m = self.env.m.clone();
        let text_h = g.label.height;
        let first = if g.label.lines.is_empty() {
            0.0
        } else {
            g.label.line_height
        };
        let above = first + text_h + self.line_gap(self_msg);
        if above < reserve {
            self.b.bump(reserve - above);
        }
        let starty = self.b.y;
        self.b.bump(MESSAGE_LEAD);
        self.b.bump(first);
        let mut total = text_h - MESSAGE_LEAD;
        let line_y;
        if self_msg {
            if !self.env.right_angles {
                total += m.box_margin.y;
            }
            line_y = self.b.y + total;
            total += SELF_LOOP_ADVANCE;
            let dx = half(g.label.width).max(half(m.width));
            let top = self.b.y - SELF_LOOP_RISE + total;
            let right = (g.stopx + dx).max(self.self_loop(g, line_y).0);
            let bottom = self.b.y + SELF_LOOP_RESERVE + total;
            self.b.insert(g.startx - dx, top, right, bottom);
        } else {
            total += m.box_margin.y;
            line_y = self.b.y + total;
            self.b
                .insert(g.startx, line_y - MESSAGE_RISE, g.stopx, line_y);
        }
        self.b.bump(total);
        let y = self.b.y;
        self.b.insert(g.from_bounds, starty, g.to_bounds, y);
        (starty, line_y)
    }

    /// The top of a message label (#1237, D723).
    fn message_label_y(&self, label: &MeasuredLabel, self_msg: bool, line_y: f64) -> f64 {
        let m = &self.env.m;
        let n = label.lines.len() as f64;
        let last = (n - 1.0) * label.line_height + label.baseline;
        let rise = self.env.fonts.message.size + self.line_gap(self_msg)
            - MESSAGE_LEAD
            - half(m.wrap_padding);
        (line_y - rise - last).min(line_y - label.height)
    }

    /// A message label's x at `messageAlign`.
    fn label_x(&self, g: &MessageX, lo: f64, hi: f64) -> f64 {
        let w = g.label.width;
        let x = align_x(
            self.env.seq_value("messageAlign"),
            lo,
            hi,
            w,
            self.env.m.wrap_padding,
        );
        if !g.inside {
            return x;
        }
        if w > hi - lo {
            lo + half(hi - lo - w)
        } else {
            x.max(lo).min(hi - w)
        }
    }

    /// The label's y, moved up clear of the sequence number circle on its line.
    fn clear_of_number(label: &MeasuredLabel, x: f64, y: f64, cx: f64, line_y: f64) -> f64 {
        let r = NUMBER_RADIUS + NUMBER_LABEL_GAP;
        let dx = (x - cx).max(cx - (x + label.width)).max(0.0);
        if dx >= r {
            return y;
        }
        y.min(line_y - (r * r - dx * dx).sqrt() - label.height)
    }

    /// v12 `adjustCreatedDestroyedData`: a creating or destroying message ends at the symbol.
    fn lifecycle(&mut self, s: &Message, g: &mut MessageX, starty: f64, line_y: f64) {
        let (Some(from), Some(to)) = (self.env.col(&s.from), self.env.col(&s.to)) else {
            return;
        };
        let m = self.env.m.clone();
        let stopy = self.b.y;
        let from_x = self.env.columns[from].x;
        let to_x = self.env.columns[to].x;
        let reach = |h: f64| stopy + half(h) + m.note_margin.y;
        let half_symbol = |env: &Env<'_>, c: usize| {
            let k = env.kind(c);
            if SYMBOL_WIDTH > 0.0
                && matches!(
                    k,
                    ParticipantKind::Actor
                        | ParticipantKind::Control
                        | ParticipantKind::Entity
                        | ParticipantKind::Database
                )
            {
                half(SYMBOL_WIDTH)
            } else {
                half(env.columns[c].width)
            }
        };
        let created = self.created_by(s);
        let destroyed = self.destroyed_by(s);
        let receiver = |b: &mut Bounds, g: &mut MessageX, cx: f64, ch: f64, adjust: f64| {
            if cx < from_x {
                b.insert(g.stopx - adjust, starty, g.startx, reach(ch));
            } else {
                b.insert(g.startx, starty, g.stopx + adjust, reach(ch));
            }
            g.stopx += if cx < from_x { adjust } else { -adjust };
        };
        let sender = |b: &mut Bounds, g: &mut MessageX, cx: f64, ch: f64, adjust: f64| {
            if cx < to_x {
                b.insert(g.startx - adjust, starty, g.stopx, reach(ch));
            } else {
                b.insert(g.stopx, starty, g.startx + adjust, reach(ch));
            }
            g.startx += if cx < to_x { adjust } else { -adjust };
        };
        if let Some(c) = created.filter(|&c| c == to) {
            let adjust = half_symbol(self.env, c) + CREATE_GAP;
            let (cx, ch) = (self.env.columns[c].x, self.env.columns[c].height);
            receiver(self.b, g, cx, ch, adjust);
            self.env.columns[c].top = line_y - half(ch);
            let off = lifeline_offset(self.env, c);
            self.b.bump(off - half(ch));
        } else if let Some(c) = destroyed.filter(|&c| c == from || c == to) {
            let (cx, ch) = (self.env.columns[c].x, self.env.columns[c].height);
            if self.env.mirror {
                let hs = half_symbol(self.env, c);
                if c == from {
                    sender(self.b, g, cx, ch, hs);
                } else {
                    receiver(self.b, g, cx, ch, hs + CREATE_GAP);
                }
            }
            self.env.columns[c].stopy = Some(line_y - half(ch));
            self.b.bump(half(ch));
        }
    }

    fn message(&mut self, s: &'a Message) {
        let Some(mut g) = self.geometry.messages[s.index].take() else {
            return;
        };
        let self_msg = s.from == s.to;
        let number = self.env.numbers[s.index];
        // The column a message creates, or destroys with a bottom box drawn at its row.
        let to = self.env.col(&s.to);
        let from = self.env.col(&s.from);
        let box_col = match self.created_by(s) {
            Some(c) if Some(c) == to => Some(c),
            _ => self
                .destroyed_by(s)
                .filter(|&c| self.env.mirror && (Some(c) == from || Some(c) == to)),
        };
        let badge = number.map(|v| (v, self.number_x(s, &g)));
        let lifted = if badge.is_some() && !g.label.lines.is_empty() {
            NUMBER_RADIUS + NUMBER_LABEL_GAP + g.label.height
        } else {
            0.0
        };
        let reserve = box_col
            .map_or(0.0, |c| half(self.env.columns[c].height))
            .max(lifted);
        let (starty, line_y) = self.bound_message(&g, self_msg, reserve);
        self.lifecycle(s, &mut g, starty, line_y);
        let label = (!g.label.lines.is_empty()).then(|| {
            let lo = g.startx.min(g.stopx);
            let hi = g.startx.max(g.stopx);
            let x = self.label_x(&g, lo, hi);
            let y = self.message_label_y(&g.label, self_msg, line_y);
            let y = match badge {
                Some((_, cx)) => Self::clear_of_number(&g.label, x, y, cx, line_y),
                None => y,
            };
            Placed::new(g.label.clone(), x, y)
        });
        if let Some(l) = &label {
            self.b.insert(l.x, l.y, l.x + l.width, l.y + l.height);
        }
        let self_loop = self_msg.then(|| self.self_loop(&g, line_y));
        self.messages.push(MessageLayout {
            msg: s,
            y: line_y,
            start_x: g.startx,
            stop_x: g.stopx,
            label,
            self_loop,
            number: badge,
        });
        match s.activation {
            Some(true) => self.activate(&s.to, None, Some(&s.ast)),
            Some(false) => self.deactivate(&s.from),
            None => {}
        }
        if matches!(s.central, Some(Central::To | Central::Both)) {
            self.activate(&s.to, None, Some(&s.ast));
        }
        if matches!(s.central, Some(Central::From | Central::Both)) {
            self.activate(&s.from, None, Some(&s.ast));
        }
    }

    /// The sequence number sits on the sender's lifeline, or the receiver's for a reverse arrow.
    fn number_x(&self, s: &Message, g: &MessageX) -> f64 {
        let id = if s.from != s.to && s.arrow.is_reverse() {
            &s.to
        } else {
            &s.from
        };
        self.env
            .col(id)
            .map_or(g.from_bounds + LIFELINE_HALF, |c| self.env.center(c))
    }

    fn note(&mut self, s: &'a Note) {
        let Some(g) = self.geometry.notes[s.index].take() else {
            return;
        };
        let m = self.env.m.clone();
        self.b.bump(m.box_margin.y);
        let y = self.b.y;
        let height = g.label.height + 2.0 * m.note_margin.y;
        let x = align_x(
            self.env.seq_value("noteAlign"),
            g.startx,
            g.startx + g.width,
            g.label.width,
            m.note_margin.x,
        );
        let width = g.width;
        self.b.bump(height);
        self.b.insert(g.startx, y, g.startx + width, y + height);
        let lh = g.label.height;
        self.notes.push(NoteLayout {
            note: s,
            rect: Rect {
                x: g.startx,
                y,
                width,
                height,
            },
            label: Placed::new(g.label, x, y + half(height - lh)),
        });
    }

    /// Closes a frame: it reaches past its last row and holds its tab.
    fn close_frame(&mut self, min_width: f64, min_bottom: impl FnOnce(f64) -> f64) -> Rect {
        let frame = self.b.frames.pop().unwrap_or_default();
        let min_bottom = min_bottom(frame.starty.unwrap_or(0.0));
        let empty = frame.startx.is_none() || frame.stopx.is_none();
        let (sx, stopx) = if empty {
            column_span(self.env)
        } else {
            (frame.startx.unwrap_or(0.0), frame.stopx.unwrap_or(0.0))
        };
        let ex = stopx.max(sx + min_width);
        let sy = frame.starty.unwrap_or(0.0);
        let ey = frame
            .stopy
            .unwrap_or(self.b.y)
            .max(self.b.y)
            .max(min_bottom);
        if empty || Some(ex) != frame.stopx || Some(ey) != frame.stopy {
            self.b.insert(sx, sy, ex, ey);
        }
        let dy = ey - self.b.y;
        self.b.bump(dy);
        Rect {
            x: sx,
            y: sy,
            width: ex - sx,
            height: ey - sy,
        }
    }

    /// v12 wraps a fragment's titles, in brackets, to the fragment's reach.
    fn title_of(&self, label: &str, s: &Fragment) -> Option<MeasuredLabel> {
        let reach = self.geometry.reach[s.index]?;
        if label.is_empty() {
            return None;
        }
        let m = &self.env.m;
        let max = (reach.width - 2.0 * m.wrap_padding).max(m.label_box_width);
        let font = &self.env.fonts.message;
        let read = self.env.measure(label, font, f64::INFINITY, false, false);
        if read.lines.iter().all(|line| {
            line.iter()
                .all(|run| crate::v13::core::svg::style::js_trim(&run.text).is_empty())
        }) {
            return None;
        }
        Some(self.env.measure(label, font, max, false, true))
    }

    /// The top of a frame title or section label hung from the line at `y`.
    fn frame_label_y(&self, label: &MeasuredLabel, y: f64) -> f64 {
        let m = &self.env.m;
        let top = y + m.box_margin.y + m.box_text_margin.y;
        top.min(y.max(top + half(m.box_text_margin.y) - label.baseline))
    }

    fn fragment(&mut self, s: &'a Fragment) {
        let m = self.env.m.clone();
        let title_room = |t: &Option<MeasuredLabel>| {
            t.as_ref().map_or(0.0, |t| t.height.max(m.label_box_height))
        };
        self.b.bump(m.box_margin.y);
        self.b.open();
        let title = self.title_of(&s.sections[0].label, s);
        self.b
            .bump(m.box_margin.y + m.box_text_margin.y + title_room(&title));
        let index = self.fragments.len();
        self.fragments.push(None);
        let mut sections: Vec<(Option<&'a str>, f64, Option<MeasuredLabel>)> = Vec::new();
        for (i, section) in s.sections.iter().enumerate() {
            if i > 0 {
                self.b.bump(m.box_margin.y + m.box_text_margin.y);
                let text = self.title_of(&section.label, s);
                let room = title_room(&text);
                sections.push((section.ast.as_deref(), self.b.y, text));
                self.b.bump(m.box_margin.y + room);
            }
            self.statements(&section.statements);
        }
        let font = self.env.fonts.message.clone();
        let kind = self
            .env
            .measure(s.fragment.tab(), &font, f64::INFINITY, false, false);
        let tab_w = m
            .label_box_width
            .max(kind.width + 2.0 * m.box_text_margin.x);
        let tab_h = m.label_box_height.max(kind.height) + m.label_box_extra;
        let beside = tab_w;
        let mut min_width = tab_w.max(title.as_ref().map_or(0.0, |t| t.width + beside));
        for (_, _, t) in &sections {
            min_width = min_width.max(t.as_ref().map_or(0.0, |t| t.width));
        }
        let text_y = |y: f64| y + m.box_margin.y + m.box_text_margin.y;
        let title_h = title.as_ref().map(|t| t.height);
        let mut sec_bottom = f64::NEG_INFINITY;
        for (_, y, t) in &sections {
            sec_bottom = sec_bottom.max(t.as_ref().map_or(0.0, |t| text_y(*y) + t.height));
        }
        let r = self.close_frame(min_width, |starty| {
            (starty + tab_h)
                .max(title_h.map_or(0.0, |h| text_y(starty) + h))
                .max(sec_bottom)
        });
        let title = title.map(|t| {
            let x = r.x + half(beside) + half(r.width) - half(t.width);
            let y = self.frame_label_y(&t, r.y);
            Placed::new(t, x, y)
        });
        let sections = sections
            .into_iter()
            .map(|(ast, y, t)| SectionLayout {
                ast,
                y,
                label: t.map(|t| {
                    let x = r.x + half(r.width - t.width);
                    let ly = self.frame_label_y(&t, y);
                    Placed::new(t, x, ly)
                }),
            })
            .collect();
        self.fragments[index] = Some(FragmentLayout {
            fragment: s,
            rect: r,
            tab: Placed {
                x: r.x,
                y: r.y,
                width: tab_w,
                height: tab_h,
                text: kind,
            },
            title,
            sections,
        });
    }

    fn rect(&mut self, s: &'a SeqRect) {
        let m = self.env.m.clone();
        self.b.bump(m.box_margin.y);
        self.b.open();
        self.b.bump(m.box_margin.y);
        let index = self.rects.len();
        self.rects.push(None);
        self.statements(&s.statements);
        let r = self.close_frame(0.0, |starty| starty);
        self.rects[index] = Some(RectLayout {
            rect_stmt: s,
            rect: r,
        });
    }
}
