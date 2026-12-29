//! `layout/message-rows.ts` and `layout/rows.ts`, with `layout/core-comment.ts`,
//! `layout/core-return.ts`, `layout/fragment-labels.ts` and `layout/frame-tab.ts`: places each
//! statement.

use std::collections::HashMap;

use super::super::emoji;
use super::super::model::{Call, FragmentKind, Section, Stmt, What, IMPLICIT_STARTER};
use super::super::parser::whole_string;
use super::columns::Columns;
use super::frames::{FrameBox, Frames};
use super::measure::{
    assignment_return, call_label, self_call, typed_assignee, Comment, Env, FragmentText,
    ACTIVATION_MIN_HEIGHT, ACTIVATION_SIDE, ACTIVATION_WIDTH, COMMENT_FONT_ASCENT,
    COMMENT_LINE_HEIGHT, DIVIDER_BOX_HEIGHT, DIVIDER_PADDING_X, FRAGMENT_GUARD,
    FRAGMENT_TAB_HEIGHT, FRAME_HEADER, FRAME_TAB_CUT, HEADER_TOP, REF_BODY_PADDING,
};
use super::vertical::{Row, Rows};
use crate::v13::core::svg::escape::js_max;
use crate::v13::core::text::MeasuredLabel;
use crate::v13::shared::layout::Rect;

/// `MessageLayoutKind`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::v13::diagrams::zenuml) enum MessageKind {
    Sync,
    Async,
    Create,
    Return,
}

/// `selfAssignment`: `name = signature`, drawn in three pieces.
pub(in crate::v13::diagrams::zenuml) struct SelfAssignment {
    pub name: String,
    pub equals_x: f64,
    pub signature_x: f64,
}

/// `sequenceBadge`.
pub(in crate::v13::diagrams::zenuml) struct Badge {
    pub rect: Rect,
    pub text: String,
}

/// `MessageLayout`.
pub(in crate::v13::diagrams::zenuml) struct Message<'m> {
    pub kind: MessageKind,
    pub ast: &'m str,
    /// From a participant to itself.
    pub to_self: bool,
    pub from_x: f64,
    pub to_x: f64,
    pub y: f64,
    /// A self call's loop: the top of its row, then its right and its bottom.
    pub self_loop: Option<(f64, f64, f64)>,
    pub return_type: Option<&'m str>,
    pub assignment: Option<SelfAssignment>,
    pub label: String,
    pub label_box: MeasuredLabel,
    pub label_x: f64,
    pub label_y: f64,
    pub badge: Option<Badge>,
    /// From the line of a return to the bottom of the diagram.
    pub bottom_pad: f64,
}

/// `ActivationLayout`.
pub(in crate::v13::diagrams::zenuml) struct Activation<'m> {
    pub ast: &'m str,
    pub depth: usize,
    pub rect: Rect,
}

/// `CommentLayout`.
pub(in crate::v13::diagrams::zenuml) struct PlacedComment<'m> {
    pub ast: &'m str,
    pub rect: Rect,
    pub comment: Comment,
    pub baseline: f64,
}

/// `FragmentSectionLayout`.
pub(in crate::v13::diagrams::zenuml) struct SectionLine<'m> {
    /// `None` for the line between two statements of a `par`.
    pub ast: Option<&'m str>,
    pub kind: &'m str,
    pub y: f64,
    pub condition: String,
    pub condition_width: f64,
    pub keyword: Option<FragmentText>,
    pub inset: f64,
}

/// `FragmentLayout`, of a fragment or a reference.
pub(in crate::v13::diagrams::zenuml) struct Fragment<'m> {
    pub ast: &'m str,
    pub kind: FragmentKind,
    pub depth: usize,
    pub rect: Rect,
    pub tab: Rect,
    pub tab_label: FragmentText,
    /// Its sequence number, and the width of the text.
    pub number: Option<(String, f64)>,
    pub ref_title: Option<MeasuredLabel>,
    pub ref_inset: f64,
    pub guard: String,
    pub guard_keyword: Option<FragmentText>,
    pub sections: Vec<SectionLine<'m>>,
}

/// `DividerLayout`.
pub(in crate::v13::diagrams::zenuml) struct Divider<'m> {
    pub ast: &'m str,
    pub label: String,
    pub label_width: f64,
    pub x1: f64,
    pub x2: f64,
    pub y: f64,
    pub label_rect: Rect,
}

/// `RowLayoutResult`.
#[derive(Default)]
pub(super) struct Placed<'m> {
    pub messages: Vec<Message<'m>>,
    pub activations: Vec<Activation<'m>>,
    pub comments: Vec<PlacedComment<'m>>,
    /// The fragments, and the references between them.
    pub fragments: Vec<Fragment<'m>>,
    pub dividers: Vec<Divider<'m>>,
    pub created: HashMap<&'m str, f64>,
}

/// `fragmentNumberInset`.
pub(in crate::v13::diagrams::zenuml) fn number_inset(number: Option<&(String, f64)>) -> f64 {
    number.map_or(0.0, |(_, width)| width + 14.0)
}

/// `fragmentTabRect`.
fn tab_rect(x: f64, y: f64, label: &FragmentText, number: Option<&(String, f64)>) -> Rect {
    Rect::new(
        x,
        y,
        26.0 + number_inset(number) + label.width + 4.0 + FRAME_TAB_CUT,
        FRAGMENT_TAB_HEIGHT,
    )
}

/// `refBodyOffset`: the title of a reference is centred between the first lifeline and the
/// right edge.
pub(in crate::v13::diagrams::zenuml) fn ref_body_offset(inset: f64) -> f64 {
    (inset - REF_BODY_PADDING) / 2.0
}

/// A message to place (`emitMessage`).
struct Emit<'m> {
    kind: MessageKind,
    ast: &'m str,
    from: &'m str,
    to: &'m str,
    label: String,
    /// The variable a self call assigns, with its type.
    assignee: Option<String>,
    virtual_starter: bool,
}

struct Walker<'a, 'c, 'm> {
    env: &'a Env<'a, 'c>,
    cols: &'a Columns<'m>,
    rows: Vec<Row>,
    creation_tops: HashMap<&'m str, f64>,
    boxes: Vec<Option<FrameBox>>,
    out: Placed<'m>,
    /// The left edges of the open activation bars.
    open: HashMap<&'m str, Vec<f64>>,
    /// The row of the next statement.
    next: usize,
    /// The row of the current statement.
    row: usize,
    /// The fragments around the current statement.
    depth: usize,
    /// The vertical position in the current row.
    y: f64,
}

/// `layoutRows`.
pub(super) fn layout_rows<'m>(
    statements: &'m [Stmt],
    env: &Env<'_, '_>,
    cols: &Columns<'m>,
    rows: Rows<'m>,
    frames: &mut Frames,
) -> Placed<'m> {
    let mut walker = Walker {
        env,
        cols,
        rows: rows.rows,
        creation_tops: rows.creation_tops,
        boxes: std::mem::take(&mut frames.boxes),
        out: Placed::default(),
        open: HashMap::new(),
        next: 0,
        row: 0,
        depth: 0,
        y: 0.0,
    };
    walker.walk(statements);
    walker.out
}

fn sign(x: f64) -> f64 {
    if x > 0.0 {
        1.0
    } else if x < 0.0 {
        -1.0
    } else {
        x
    }
}

impl<'m> Walker<'_, '_, 'm> {
    fn row(&self) -> &Row {
        &self.rows[self.row]
    }

    /// `rowTop`.
    fn row_top(&self) -> f64 {
        let row = self.row();
        FRAME_HEADER + row.top + row.debt
    }

    /// `activeDepth`.
    fn active_depth(&self, id: &str) -> usize {
        self.open.get(id).map_or(0, Vec::len)
    }

    /// `anchorX`, on the left or the right of the innermost bar.
    fn anchor_x(&self, id: &str, right: bool) -> f64 {
        let Some(center) = self.cols.center(id) else {
            return 0.0;
        };
        match self.open.get(id).and_then(|s| s.last()) {
            None => center,
            Some(x) if right => x + ACTIVATION_WIDTH,
            Some(x) => *x,
        }
    }

    fn walk(&mut self, statements: &'m [Stmt]) {
        for stmt in statements {
            let enclosing = self.row;
            self.row = self.next;
            self.next += 1;
            self.y = self.row_top();
            self.statement(stmt);
            self.row = enclosing;
        }
    }

    fn statement(&mut self, stmt: &'m Stmt) {
        if !matches!(stmt.what, What::Fragment { .. }) {
            self.comment(stmt);
        }
        match &stmt.what {
            What::Call(c) if c.create => self.create(&stmt.ast, c),
            What::Call(c) => {
                let named = c.assigned().then(|| typed_assignee(c));
                self.emit(Emit {
                    kind: MessageKind::Sync,
                    ast: &stmt.ast,
                    from: &c.from,
                    to: &c.to,
                    label: call_label(c),
                    assignee: named,
                    virtual_starter: c.targets_virtual_starter,
                });
                let start = match self.out.messages.last() {
                    Some(m) if m.self_loop.is_none() => m.y,
                    _ => self.row_top() + self.row().comment_height + self_call(false).height - 0.5,
                };
                self.call_body(&stmt.ast, c, start);
            }
            What::Async { from, to, label } => self.emit(Emit {
                kind: MessageKind::Async,
                ast: &stmt.ast,
                from,
                to,
                label: label.clone(),
                assignee: None,
                virtual_starter: false,
            }),
            What::Return {
                from, to, label, ..
            } => self.emit(Emit {
                kind: MessageKind::Return,
                ast: &stmt.ast,
                from,
                to,
                label: label.clone(),
                assignee: None,
                virtual_starter: false,
            }),
            What::Fragment {
                kind,
                label,
                sections,
            } => self.fragment(&stmt.ast, *kind, label.as_deref(), sections),
            What::Ref { label, .. } => self.reference(&stmt.ast, label),
            What::Divider { label } => self.divider(&stmt.ast, label),
        }
    }

    /// `placeCoreComment`, with `coreCommentPosition`.
    fn comment(&mut self, stmt: &'m Stmt) {
        let Some(comment) = self.rows[self.row].comment.take() else {
            return;
        };
        let first = || self.cols.list.first().map(|c| c.center);
        let mut inside = false;
        let anchor = match &stmt.what {
            What::Ref { participants, .. } => match participants.first() {
                Some(id) => self.cols.center(id),
                None => first(),
            },
            What::Divider { .. } | What::Fragment { .. } => first(),
            _ => stmt.ends().and_then(|(from, to)| {
                inside = self.active_depth(from) > 0;
                let (from, to) = (self.cols.center(from), self.cols.center(to));
                match (&stmt.what, from, to) {
                    (What::Call(c), Some(f), Some(t)) if c.create && f > t => Some(t),
                    _ => from,
                }
            }),
        };
        let top = js_max(self.y, HEADER_TOP + self.cols.header_height);
        let height = comment.lines.len().max(1) as f64 * COMMENT_LINE_HEIGHT;
        let shift = if inside { ACTIVATION_SIDE + 1.0 } else { 1.0 };
        self.out.comments.push(PlacedComment {
            ast: &stmt.ast,
            rect: Rect::new(anchor.unwrap_or(10.0) + shift, top, comment.width, height),
            baseline: top + COMMENT_FONT_ASCENT,
            comment,
        });
        self.y += height;
    }

    /// `measureSequenceBadge`. `ordinal` numbers the return of an assigned call.
    fn badge(&self, m: &Message<'_>, ordinal: Option<usize>) -> Option<Badge> {
        if !self.env.numbers {
            return None;
        }
        let number = &self.row().number;
        let text = match ordinal {
            Some(n) => format!("{number}.{n}"),
            None => number.clone(),
        };
        let width = self.env.width(&text, &self.env.fonts.small) + 8.0;
        let inset = if m.kind != MessageKind::Return || m.self_loop.is_some() {
            1.0
        } else {
            0.0
        };
        let edge = m.from_x.min(m.to_x) - 4.0 + inset;
        // The label of the starter can be wider than the way to the first lifeline.
        let right = edge.min(m.label_x - m.label_box.width / 2.0 - 3.0);
        let baseline = match (m.self_loop, m.kind) {
            (Some((top, ..)), _) => top + 12.0,
            (_, MessageKind::Return) => m.y.floor() - 3.0,
            (_, MessageKind::Create) => m.y - 3.0,
            _ => m.y - 3.5,
        };
        Some(Badge {
            text,
            rect: Rect::new(right - width, baseline - 12.0, width, 16.0),
        })
    }

    /// `recordMessage`.
    fn record(&mut self, mut m: Message<'m>, ordinal: Option<usize>) {
        m.badge = self.badge(&m, ordinal);
        self.out.messages.push(m);
    }

    /// `coreReturnEndpoints`.
    fn return_ends(&self, from: &str, to: &str) -> Option<(f64, f64)> {
        let side = ACTIVATION_SIDE;
        let wall = |id: &str| Some((self.cols.center(id)?, self.active_depth(id) as f64));
        let right = |(x, layers): (f64, f64)| x + side * layers;
        let left = |(x, layers): (f64, f64)| {
            if layers == 0.0 {
                x
            } else if layers <= 1.0 {
                x - side
            } else {
                x + side * (layers - 1.0) - side
            }
        };
        let (from, to) = (wall(from)?, wall(to)?);
        Some(if to.0 < from.0 {
            (left(from), right(to) + 1.0)
        } else {
            (right(from) + 1.0, left(to))
        })
    }

    /// `resolveMessageEndpoints`.
    fn message_ends(&self, e: &Emit<'_>) -> (f64, f64) {
        if e.kind == MessageKind::Return {
            if let Some(ends) = self.return_ends(e.from, e.to) {
                return ends;
            }
        }
        let (from, to) = (self.cols.center(e.from), self.cols.center(e.to));
        let ltr = from.unwrap_or(0.0) <= to.unwrap_or(0.0);
        let depth = self.active_depth(e.from) as f64;
        let from_x = match from {
            Some(x) if depth > 0.0 && e.kind != MessageKind::Return => {
                x + (depth - if ltr { 0.0 } else { 2.0 }) * ACTIVATION_SIDE
            }
            _ => self.anchor_x(e.from, ltr),
        };
        let direction = if ltr { -1.0 } else { 1.0 };
        let depth = self.active_depth(e.to) as f64;
        let to_x = match (to, e.kind) {
            (Some(x), MessageKind::Sync) => {
                x + (direction * ACTIVATION_SIDE + depth * ACTIVATION_SIDE)
            }
            (Some(x), MessageKind::Async) => x + direction * depth * ACTIVATION_SIDE,
            _ => self.anchor_x(e.to, !ltr),
        };
        (from_x, to_x)
    }

    /// `emitMessage`.
    fn emit(&mut self, e: Emit<'m>) {
        let label_box = self.env.text(&e.label, &self.env.fonts.main);
        let to_self = e.from == e.to;
        let is_return = e.kind == MessageKind::Return;
        if to_self && !is_return && !e.virtual_starter {
            self.emit_self(e, label_box);
            return;
        }
        let (from_x, to_x) = if e.virtual_starter {
            (self.anchor_x(e.from, false), ACTIVATION_SIDE)
        } else {
            self.message_ends(&e)
        };
        // `messageY`
        let row = self.row();
        let top = self.row_top() + row.comment_height;
        let collapsed = row.is_collapsed_return();
        let y = match e.kind {
            MessageKind::Sync | MessageKind::Async => top + 16.0 - 0.5,
            MessageKind::Return => top + if collapsed { 16.5 } else { 15.5 },
            MessageKind::Create => self.y + 15.0 * label_box.lines.len() as f64 + 0.5,
        };
        let direction = sign(to_x - from_x);
        let label_x = if to_self && is_return {
            from_x + 20.0 + label_box.width / 2.0
        } else {
            (from_x + to_x) / 2.0 + (if is_return { 0.0 } else { 0.5 } - direction * 3.5)
        };
        let half = label_box.height / 2.0;
        let label_y = (y - 2.5 + half - label_box.baseline).min(y - half);
        self.record(
            Message {
                kind: e.kind,
                ast: e.ast,
                to_self,
                from_x,
                to_x,
                y,
                self_loop: None,
                return_type: None,
                assignment: None,
                label: e.label,
                label_box,
                label_x,
                label_y,
                badge: None,
                bottom_pad: if is_return && collapsed { 45.5 } else { 44.5 },
            },
            None,
        );
    }

    /// `emitSelfMessage`.
    fn emit_self(&mut self, e: Emit<'m>, mut label_box: MeasuredLabel) {
        let start = match self.cols.center(e.from) {
            Some(x) => x + self.active_depth(e.from) as f64 * ACTIVATION_SIDE,
            None => self.anchor_x(e.from, true),
        };
        let row = self.row();
        let top = FRAME_HEADER + row.top + row.comment_height;
        let offsets = self_call(e.kind == MessageKind::Async);
        let y = top + offsets.arrow_top + 2.0;
        let label_x = start + 6.0 + label_box.width / 2.0;
        let half = label_box.height / 2.0;
        let label_y = (y - half).min(top + offsets.label_baseline - label_box.baseline + half);
        let assignment = e.assignee.map(|name| {
            let width = |text: &str| self.env.width(text, &self.env.fonts.main);
            let equals_x = start + 6.0 + width(&name) + 4.0;
            SelfAssignment {
                signature_x: equals_x + width("=") + 4.0,
                equals_x,
                name,
            }
        });
        if let Some(a) = &assignment {
            label_box.width += a.signature_x - start - 6.0;
        }
        self.record(
            Message {
                kind: e.kind,
                ast: e.ast,
                to_self: true,
                from_x: start,
                to_x: start,
                y,
                self_loop: Some((top, start + 29.0, top + (offsets.arrow_top + 15.0))),
                return_type: None,
                assignment,
                label: e.label,
                label_box,
                label_x,
                label_y,
                badge: None,
                bottom_pad: 0.0,
            },
            None,
        );
    }

    /// `placeCreate`.
    fn create(&mut self, ast: &'m str, c: &'m Call) {
        let col = self.cols.get(&c.to).filter(|col| {
            col.participant
                .is_some_and(|p| p.created_by.as_deref() == Some(ast))
                && c.from != c.to
                && !self.out.created.contains_key(c.to.as_str())
        });
        let Some(col) = col else {
            self.emit(Emit {
                kind: MessageKind::Create,
                ast,
                from: &c.from,
                to: &c.to,
                label: call_label(c),
                assignee: None,
                virtual_starter: false,
            });
            let start = self
                .out
                .messages
                .last()
                .map_or(0.0, |m| m.self_loop.map_or(m.y, |l| l.2));
            self.call_body(ast, c, start);
            return;
        };
        // `placeCreatedBox`
        let creation_top = self.creation_tops.get(c.to.as_str());
        let top = js_max(
            HEADER_TOP,
            FRAME_HEADER + creation_top.copied().unwrap_or(self.row().top),
        );
        let label = call_label(c);
        let label_box = self.env.text(&label, &self.env.fonts.main);
        let from = self.cols.center(&c.from).unwrap_or(0.0);
        let ltr = from <= col.center;
        let depth = self.active_depth(&c.from) as f64;
        let from_x = from + if ltr { 1.0 } else { -1.0 } * depth * ACTIVATION_SIDE;
        let to_x = if ltr { col.x } else { col.x + col.width };
        let y = top + col.height / 2.0;
        let bottom = top + col.height;
        let half = label_box.height / 2.0;
        let label_y = (y - half).min(y - 3.0 + half - label_box.baseline);
        self.out.created.insert(&c.to, top);
        self.record(
            Message {
                kind: MessageKind::Create,
                ast,
                to_self: false,
                from_x,
                to_x,
                y,
                self_loop: None,
                return_type: None,
                assignment: None,
                label,
                label_x: (from_x + to_x) / 2.0 + if ltr { -2.5 } else { 3.5 },
                label_box,
                label_y,
                badge: None,
                bottom_pad: 0.0,
            },
            None,
        );
        self.call_body(ast, c, bottom);
    }

    /// `runCoreCallBody`: the activation bar of a call, its block and its return.
    fn call_body(&mut self, ast: &'m str, c: &'m Call, start: f64) {
        let top = start - if c.create { 2.0 } else { 1.5 };
        let id = if c.targets_virtual_starter {
            IMPLICIT_STARTER
        } else {
            c.to.as_str()
        };
        let center = if c.targets_virtual_starter {
            Some(0.0)
        } else {
            self.cols.center(id)
        };
        let bar = center.map(|center| {
            let stack = self.open.entry(id).or_default();
            let depth = stack.len();
            let x = center - ACTIVATION_SIDE + depth as f64 * ACTIVATION_SIDE;
            stack.push(x);
            (depth, x)
        });
        self.walk(&c.statements);
        let row = self.row();
        // A name typed as nothing (`""`) draws no return.
        let returned = assignment_return(c).filter(|n| !n.is_empty());
        let height = if c.create {
            js_max(self.row_top() + row.height - top, 24.0)
        } else {
            let message = if row.is_self {
                self_call(false).height
            } else {
                16.0
            };
            row.height - message - row.comment_height
                + 2.0
                + row.inner_debt
                + if returned.is_some() && row.has_block {
                    4.0
                } else {
                    0.0
                }
        };
        let end = top + height;
        if let Some((depth, x)) = bar {
            if let Some(stack) = self.open.get_mut(id) {
                stack.pop();
            }
            self.out.activations.push(Activation {
                ast,
                depth,
                rect: Rect::new(
                    x,
                    top,
                    ACTIVATION_WIDTH,
                    js_max(ACTIVATION_MIN_HEIGHT, end - top),
                ),
            });
        }
        if let Some(name) = returned {
            self.assignment_return(ast, c, name, end - 2.0, bar.map_or(0, |b| b.0));
        }
    }

    /// `emitCoreAssignmentReturn`: the return of an assigned call, at the bottom of its bar.
    fn assignment_return(&mut self, ast: &'m str, c: &'m Call, name: &str, y: f64, depth: usize) {
        // `assignmentReturnEndpoints`
        let side = ACTIVATION_SIDE;
        let from = self.cols.center(&c.to).unwrap_or(0.0);
        let to = self.cols.center(&c.from).unwrap_or(0.0);
        let ltr = to < from;
        let from_x = from + if ltr { -side } else { side } + 1.0 + depth as f64 * side;
        let sender = self.active_depth(&c.from) as f64;
        let shift = match (c.create, sender > 0.0) {
            (true, false) => 0.0,
            (true, true) => (sender - 1.0) * side + if ltr { side + 2.0 } else { -side },
            (false, false) => {
                if ltr {
                    2.0
                } else {
                    1.0
                }
            }
            (false, true) if ltr => sender * side + 2.0,
            (false, true) => (sender - 2.0) * side,
        };
        let to_x = to + shift;

        let font = &self.env.fonts.main;
        let mut label_box = self.env.text(name, font);
        let direction = if from_x > to_x { 1.0 } else { -1.0 };
        let mut label_x = (from_x + to_x) / 2.0 + direction * 3.5;
        let half = label_box.height / 2.0;
        let label_y = (y - half).min(y - 3.0 + half - label_box.baseline);
        let return_type = c.assignee_type.as_deref();
        if let Some(t) = return_type {
            let width = |text: &str| self.env.width(text, font);
            // An empty type counts for nothing.
            let typed = if t.is_empty() {
                0.0
            } else {
                width(name) + width(":") + width(t)
            };
            if typed + 16.0 > (to_x - from_x).abs() - 7.0 {
                label_x = from_x.min(to_x)
                    + if direction > 0.0 { 7.0 } else { 0.0 }
                    + (typed + 16.0) / 2.0;
            }
            if !t.is_empty() {
                label_box.width = typed + 8.0;
            }
        }
        self.record(
            Message {
                kind: MessageKind::Return,
                ast,
                to_self: false,
                from_x,
                to_x,
                y,
                self_loop: None,
                return_type,
                assignment: None,
                label: name.to_string(),
                label_box,
                label_x,
                label_y,
                badge: None,
                bottom_pad: 46.0,
            },
            Some(c.statements.len() + 1),
        );
    }

    // Fragments, references and dividers.

    /// The sequence number of the current row, and its width.
    fn number(&self) -> Option<(String, f64)> {
        self.env.numbers.then(|| {
            let number = self.row().number.clone();
            let width = self.env.number_width(&number);
            (number, width)
        })
    }

    /// `placeFragment`.
    fn fragment(
        &mut self,
        ast: &'m str,
        kind: FragmentKind,
        label: Option<&'m str>,
        sections: &'m [Section],
    ) {
        let env = self.env;
        let top = self.y;
        let row = self.row();
        let (height, comment_height) = (row.height, row.comment_height);
        let depth = self.depth;
        self.depth += 1;
        let mut lines = self.sections(kind, sections, top);
        self.depth = depth;
        let Some(frame) = self.boxes[self.row] else {
            return;
        };
        if lines.is_empty() && kind == FragmentKind::Par {
            // `addCoreParallelSeparators`
            let mut row = self.row + 1;
            for _ in sections
                .first()
                .map_or(&[][..], |s| &s.statements)
                .iter()
                .skip(1)
            {
                row = self.rows[row].end;
                lines.push(SectionLine {
                    ast: None,
                    kind: "par",
                    y: FRAME_HEADER + self.rows[row].top - 1.0,
                    condition: String::new(),
                    condition_width: 0.0,
                    keyword: None,
                    inset: frame.content_inset,
                });
            }
        }
        // `placeCoreFragmentComment`
        if let Some(comment) = self.rows[self.row].comment.take() {
            self.out.comments.push(PlacedComment {
                ast,
                rect: Rect::new(frame.x1 + 1.0, top + 1.0, comment.width, comment_height),
                comment,
                baseline: top + 16.0,
            });
        }

        // `fragmentHeading`: a section's label is its title.
        let title = label
            .filter(|l| kind == FragmentKind::Section && !l.is_empty())
            .map(|l| {
                let text = whole_string(l);
                emoji::resolve(text.as_deref().unwrap_or(l)).into_owned()
            })
            .filter(|t| !t.is_empty());
        let first = sections.first();
        // `fragmentGuardText`
        let written = first.and_then(|s| s.label.as_deref()).or(label);
        let written = written.filter(|w| !w.is_empty() && title.is_none());
        let guard = written.map_or(String::new(), |w| emoji::resolve(w).into_owned());
        let keyword = match kind {
            _ if written.is_none() => None,
            FragmentKind::Alt | FragmentKind::Opt => Some("if"),
            FragmentKind::Loop => Some(first.map_or("loop", |s| &s.kind)),
            _ => None,
        };
        let number = self.number();
        let tab_label = match title {
            Some(text) => FragmentText {
                width: env.width(&text, &env.fonts.bold),
                font_size: env.fonts.bold.size,
                text,
            },
            None => env.small_caps(kind.name(), &env.fonts.bold),
        };
        self.out.fragments.push(Fragment {
            ast,
            kind,
            depth,
            rect: Rect::new(
                frame.x1,
                top,
                frame.x2 - frame.x1,
                self.row_top() + height - top,
            ),
            tab: tab_rect(
                frame.x1 + 1.0,
                top + 1.0 + comment_height,
                &tab_label,
                number.as_ref(),
            ),
            tab_label,
            number,
            ref_title: None,
            ref_inset: 0.0,
            guard,
            guard_keyword: keyword.map(|k| env.small_caps(k, &env.fonts.small)),
            sections: lines,
        });
    }

    /// `walkFragmentSections`: places the sections, and gives the lines between them.
    fn sections(
        &mut self,
        kind: FragmentKind,
        sections: &'m [Section],
        top: f64,
    ) -> Vec<SectionLine<'m>> {
        let env = self.env;
        let is_try = kind == FragmentKind::Try;
        let mut lines: Vec<SectionLine<'m>> = Vec::new();
        for (i, section) in sections.iter().enumerate() {
            if i > 0 {
                // `placeFragmentDivider`
                let guard = if is_try { 20.0 } else { FRAGMENT_GUARD };
                let y = if section.statements.is_empty() {
                    lines.last().map_or(top, |l| l.y)
                } else {
                    FRAME_HEADER + self.rows[self.next].top - guard - 17.0
                };
                let label = section.label.as_deref().unwrap_or("");
                let condition = emoji::resolve(label).into_owned();
                let font = if is_try {
                    &env.fonts.bold
                } else {
                    &env.fonts.small
                };
                lines.push(SectionLine {
                    ast: Some(&section.ast),
                    kind: &section.kind,
                    y,
                    condition_width: if is_try {
                        env.width(&condition, &env.fonts.bold)
                    } else {
                        0.0
                    },
                    condition,
                    keyword: Some(env.small_caps(&section.kind, font)),
                    inset: 0.0,
                });
            }
            self.walk(&section.statements);
        }
        lines
    }

    /// `placeRef`.
    fn reference(&mut self, ast: &'m str, label: &str) {
        let env = self.env;
        let title = env.label(label, &env.fonts.bold);
        let number = self.number();
        let tab_label = env.small_caps("ref", &env.fonts.bold);
        let Some(frame) = self.boxes[self.row] else {
            return;
        };
        let inset = frame.content_inset;
        let tab = tab_rect(frame.x1 + 1.0, self.y + 1.0, &tab_label, number.as_ref());
        // The title is off centre, and still needs its padding on the tighter side.
        let padding = 2.0 * (ref_body_offset(inset).abs() + REF_BODY_PADDING);
        let least = js_max(tab.width.ceil() + 22.0, title.width + padding);
        // `fitRefSpan`
        let x2 = if frame.x2 - frame.x1 >= least {
            frame.x2
        } else {
            frame.x1 + least
        };
        let row = self.row();
        let height = row.height - row.comment_height;
        self.out.fragments.push(Fragment {
            ast,
            kind: FragmentKind::Ref,
            depth: self.depth,
            rect: Rect::new(frame.x1, self.y, x2 - frame.x1, height),
            tab,
            tab_label,
            number,
            ref_title: Some(title),
            ref_inset: inset,
            guard: String::new(),
            guard_keyword: None,
            sections: Vec::new(),
        });
    }

    /// `placeDivider`.
    fn divider(&mut self, ast: &'m str, label: &str) {
        let (Some(first), Some(last)) = (self.cols.list.first(), self.cols.list.last()) else {
            return;
        };
        let row = self.row();
        let y = self.y + (row.height - row.comment_height) / 2.0;
        let x1 = first.center - first.slot / 2.0;
        let x2 = js_max(x1 + 200.0, last.slot_right());
        let label = emoji::resolve(label).into_owned();
        let label_width = self.env.width(&label, &self.env.fonts.bold);
        let width = label_width + 2.0 * (DIVIDER_PADDING_X + 1.0);
        self.out.dividers.push(Divider {
            ast,
            label,
            label_width,
            x1,
            x2,
            y,
            label_rect: Rect::new(
                (x1 + x2 - width) / 2.0,
                y - DIVIDER_BOX_HEIGHT / 2.0,
                width,
                DIVIDER_BOX_HEIGHT,
            ),
        });
    }
}
