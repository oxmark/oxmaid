//! `layout/*.ts` with the cell profile: the layout of the text output.
//!
//! The px layout follows ZenUML Core; in cells Mermaid keeps its own, simpler layout, so the
//! two share nothing but the model.

use std::collections::HashMap;

use super::super::emoji;
use super::super::model::{
    Call, FragmentKind, Kind, Participant, Section, Stmt, What, ZenumlModel, IMPLICIT_STARTER,
};
use crate::v13::core::config::{ConfigExt, Value};
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::style::js_trim;
use crate::v13::core::text::{label_source, MeasuredLabel};
use crate::v13::shared::ascii::{cell_label, markdown_always};
use crate::v13::shared::config::readers::config_number;
use crate::v13::shared::layout::{Rect, RectUnion};

// `CELL` of `layout/metrics.ts`; a length of 0 or 1 stands for itself where it is used.
const ACTOR_MARGIN: f64 = 6.0;
const MIN_ACTOR_MARGIN: f64 = 4.0;
const PARTICIPANT_MIN_WIDTH: f64 = 5.0;
const PARTICIPANT_MIN_HEIGHT: f64 = 3.0;
const PARTICIPANT_PAD_X: f64 = 2.0;
const PARTICIPANT_PAD_Y: f64 = 1.0;
const STARTER_WIDTH: f64 = 5.0;
const STARTER_HEIGHT: f64 = 4.0;
const GROUP_PAD_X: f64 = 2.0;
const GROUP_PAD_TOP: f64 = 2.0;
const GROUP_PAD_BOTTOM: f64 = 1.0;
const GROUP_LABEL_GAP: f64 = 1.0;
const FIRST_ROW_GAP: f64 = 2.0;
const MESSAGE_ROW_GAP: f64 = 2.0;
const MESSAGE_LABEL_GAP: f64 = 1.0;
const MESSAGE_LABEL_PAD_X: f64 = 4.0;
const SELF_LOOP_REACH: f64 = 4.0;
const SELF_LOOP_DROP: f64 = 2.0;
const SELF_LOOP_AFTER_GAP: f64 = 1.0;
const ACTIVATION_WIDTH: f64 = 2.0;
const ACTIVATION_STEP_X: f64 = 1.0;
const ACTIVATION_MIN_HEIGHT: f64 = 2.0;
const ACTIVATION_PAD_BOTTOM: f64 = 1.0;
const COMMENT_PAD_X: f64 = 2.0;
const COMMENT_PAD_Y: f64 = 1.0;
const COMMENT_GAP_Y: f64 = 1.0;
const COMMENT_MAX_WIDTH: f64 = 40.0;
const FRAGMENT_PAD_X: f64 = 2.0;
const FRAGMENT_PAD_Y: f64 = 1.0;
const FRAGMENT_NEST_STEP_X: f64 = 2.0;
const FRAGMENT_TAB_PAD_X: f64 = 1.0;
const FRAGMENT_TAB_HEIGHT: f64 = 1.0;
const FRAGMENT_GUARD_GAP_X: f64 = 2.0;
const FRAGMENT_SECTION_GAP_Y: f64 = 1.0;
const FRAGMENT_SECTION_HEADER: f64 = 2.0;
const FRAGMENT_AFTER_GAP: f64 = 1.0;
const REF_HEIGHT: f64 = 3.0;
const REF_PAD_X: f64 = 2.0;
const REF_GAP_Y: f64 = 1.0;
const DIVIDER_PAD_X: f64 = 2.0;
const DIVIDER_GAP_Y: f64 = 2.0;
const TITLE_GAP_Y: f64 = 1.0;
const DIAGRAM_MARGIN: f64 = 1.0;
const FOOTER_GAP_Y: f64 = 2.0;
const EMPTY_WIDTH: f64 = 12.0;
const EMPTY_HEIGHT: f64 = 4.0;

const MAX_CONFIG: f64 = 1e4;

/// `half`: half a length, in whole cells.
fn half(v: f64) -> f64 {
    (v / 2.0).floor()
}

/// `ParticipantLayout`, first of all a `MeasuredColumn`.
pub(super) struct Column<'m> {
    pub id: &'m str,
    /// `None` for the implicit starter.
    participant: Option<&'m Participant>,
    group: Option<u32>,
    /// The badge, the stereotype, then the label.
    pub labels: Vec<MeasuredLabel>,
    pub x: f64,
    pub center: f64,
    pub width: f64,
    pub height: f64,
    pub top: f64,
    pub bottom: f64,
    /// Drawn where a `new` creates it.
    pub created: bool,
}

impl Column<'_> {
    pub(super) fn is_implicit_starter(&self) -> bool {
        self.participant.is_none()
    }

    fn created_by(&self) -> Option<&str> {
        self.participant?.created_by.as_deref()
    }

    pub(super) fn right(&self) -> f64 {
        self.x + self.width
    }

    pub(super) fn lifeline_top(&self) -> f64 {
        self.top + self.height
    }
}

/// `MessageLayoutKind`, as far as the drawing tells them apart.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum MessageKind {
    Sync,
    Async,
    Create,
    Return,
}

/// `MessageLayout`; its ends are columns.
pub(super) struct Message {
    pub kind: MessageKind,
    pub from: usize,
    pub to: usize,
    pub from_x: f64,
    pub to_x: f64,
    pub y: f64,
    /// The right and the bottom of a self call's loop.
    pub self_loop: Option<(f64, f64)>,
    pub label: MeasuredLabel,
    pub label_x: f64,
    pub label_y: f64,
}

/// `ActivationLayout`.
pub(super) struct Activation {
    pub column: usize,
    pub rect: Rect,
}

/// A label and the centre it is drawn at.
pub(super) struct Placed {
    pub label: MeasuredLabel,
    pub x: f64,
    pub y: f64,
}

/// `CommentLayout`.
pub(super) struct Comment {
    pub rect: Rect,
    pub label: MeasuredLabel,
}

/// `FragmentLayout`.
pub(super) struct Fragment {
    pub rect: Rect,
    pub tab_rect: Rect,
    pub tab: MeasuredLabel,
    pub guard: Option<Placed>,
    /// `FragmentSectionLayout`: the rule over each section but the first, and its label.
    pub sections: Vec<(f64, Placed)>,
}

/// `RefLayout`.
pub(super) struct Reference {
    pub rect: Rect,
    pub tab_rect: Rect,
    pub tab: MeasuredLabel,
    pub label: MeasuredLabel,
}

/// `DividerLayout`.
pub(super) struct Divider {
    pub x1: f64,
    pub x2: f64,
    pub y: f64,
    pub label_rect: Rect,
    pub label: MeasuredLabel,
}

/// `ZenumlLayout`.
pub(super) struct Layout<'m> {
    pub participants: Vec<Column<'m>>,
    pub groups: Vec<(Rect, Option<MeasuredLabel>)>,
    pub messages: Vec<Message>,
    pub activations: Vec<Activation>,
    pub comments: Vec<Comment>,
    pub fragments: Vec<Fragment>,
    pub refs: Vec<Reference>,
    pub dividers: Vec<Divider>,
    pub title: Option<Placed>,
    pub mirror_actors: bool,
    pub bounds: Rect,
}

/// `measureText`, with the metrics that the config sets.
struct Env<'a, 'c> {
    ctx: &'a RenderContext<'c>,
    always: bool,
    numbers: bool,
    actor_margin: f64,
}

impl<'a, 'c> Env<'a, 'c> {
    fn new(ctx: &'a RenderContext<'c>) -> Self {
        let margin = config_number(ctx.config.at("zenuml.actorMargin"), 0.0, MAX_CONFIG, true);
        Env {
            always: markdown_always(ctx.config),
            numbers: flag(ctx, "zenuml.showSequenceNumbers"),
            actor_margin: margin
                .map_or(ACTOR_MARGIN, |px| ctx.units.x_from_px(px, MIN_ACTOR_MARGIN)),
            ctx,
        }
    }

    /// A text whose shortcodes are already resolved.
    fn label(&self, text: &str, max_width: f64) -> MeasuredLabel {
        let source = label_source(text, false, self.always);
        cell_label(&source, max_width, Some(&self.ctx.inline))
    }

    fn text(&self, text: &str) -> MeasuredLabel {
        self.label(&emoji::resolve(text), f64::INFINITY)
    }
}

fn flag(ctx: &RenderContext<'_>, path: &str) -> bool {
    matches!(ctx.config.at(path), Some(Value::Bool(true)))
}

/// `formatSyncLabel` or, for a creation, `formatCreateLabel`.
fn call_label(call: &Call) -> String {
    let args = call.args.as_deref();
    if !call.create {
        return match args {
            None => call.method.clone(),
            Some(args) => format!("{}({args})", call.method),
        };
    }
    // An assigned creation's participant is named `assignee:Type`.
    let kind = match &call.assignee {
        None => &call.to[..],
        Some(a) => call.to.get(a.len() + 1..).unwrap_or(""),
    };
    format!("new {kind}({})", args.unwrap_or(""))
}

/// `assignmentReturn`: the variable whose return a call draws.
fn assignment_return(call: &Call) -> Option<&str> {
    call.assignee.as_deref().filter(|_| call.from != call.to)
}

/// `measureParticipant`.
fn measure<'m>(p: &'m Participant, group: Option<u32>, env: &Env<'_, '_>) -> Column<'m> {
    let name = match &p.emoji {
        Some(e) => env.label(&format!("{} {}", emoji::glyph(e), p.label), f64::INFINITY),
        None => env.label(&p.label, f64::INFINITY),
    };
    let badge = match &p.annotator {
        Some(a) if !a.is_empty() => Some(format!("@{a}")),
        None if p.kind == Kind::Cloud => Some("@Cloud".to_string()),
        _ => None,
    };
    let stereotype = p.stereotype.as_ref().filter(|s| !s.is_empty());
    let mut labels = Vec::with_capacity(3);
    labels.extend(badge.map(|t| env.text(&t)));
    labels.extend(stereotype.map(|s| env.text(&format!("<<{s}>>"))));
    labels.push(name);
    let text = labels.iter().map(|l| l.width).fold(0.0, f64::max);
    let stack: f64 = labels.iter().map(|l| l.height).sum();
    let explicit = p
        .width
        .map_or(0.0, |w| env.ctx.units.x_from_px(w, PARTICIPANT_MIN_WIDTH));
    let mut width = (text + 2.0 * PARTICIPANT_PAD_X)
        .max(PARTICIPANT_MIN_WIDTH)
        .max(explicit);
    // An odd width has a cell in its middle, for the lifeline.
    if width % 2.0 == 0.0 {
        width += 1.0;
    }
    Column {
        id: &p.id,
        participant: Some(p),
        group,
        labels,
        x: 0.0,
        center: 0.0,
        width: width.ceil(),
        height: (stack + 2.0 * PARTICIPANT_PAD_Y)
            .max(PARTICIPANT_MIN_HEIGHT)
            .ceil(),
        top: 0.0,
        bottom: 0.0,
        created: false,
    }
}

/// `measureImplicitStarter`.
fn implicit_starter<'m>() -> Column<'m> {
    Column {
        id: IMPLICIT_STARTER,
        participant: None,
        group: None,
        labels: Vec::new(),
        x: 0.0,
        center: 0.0,
        width: STARTER_WIDTH,
        height: STARTER_HEIGHT,
        top: 0.0,
        bottom: 0.0,
        created: false,
    }
}

/// `ColumnLayoutResult`.
struct Columns<'m> {
    list: Vec<Column<'m>>,
    index: HashMap<&'m str, usize>,
    /// The label of each group.
    groups: Vec<Option<MeasuredLabel>>,
    header_height: f64,
    group_header_height: f64,
}

impl Columns<'_> {
    fn x1(&self) -> f64 {
        self.list.first().map_or(0.0, |c| c.x)
    }

    fn x2(&self) -> Option<f64> {
        self.list.last().map(Column::right)
    }
}

/// The columns and the gaps between them, while they grow.
struct Gaps<'a, 'c, 'm> {
    env: &'a Env<'a, 'c>,
    list: &'a mut [Column<'m>],
    index: &'a HashMap<&'m str, usize>,
    gaps: Vec<f64>,
}

impl Gaps<'_, '_, '_> {
    /// `expandGapsForMessages`, of one message: makes room for its label.
    fn message(&mut self, from: &str, to: &str, label: &str) {
        let (Some(&from), Some(&to)) = (self.index.get(from), self.index.get(to)) else {
            return;
        };
        let label = self.env.text(label).width;
        let halves = |a: usize, b: usize| half(self.list[a].width) + half(self.list[b].width);
        if from == to {
            // `expandSelfGap`
            if from < self.gaps.len() {
                let need = SELF_LOOP_REACH.max(label) + MESSAGE_LABEL_PAD_X;
                let current = halves(from, from + 1) + self.gaps[from];
                self.gaps[from] += (need - current).ceil().max(0.0);
            }
            return;
        }
        // `expandSpanGaps`
        let (lo, hi) = (from.min(to), from.max(to));
        let span = halves(lo, hi)
            + self.gaps[lo..hi].iter().sum::<f64>()
            + self.list[lo + 1..hi].iter().map(|c| c.width).sum::<f64>();
        self.spread(lo, hi, label + MESSAGE_LABEL_PAD_X - span);
    }

    /// Shares what a span lacks between its gaps.
    fn spread(&mut self, lo: usize, hi: usize, missing: f64) {
        if missing > 0.0 {
            let share = (missing / (hi - lo) as f64).ceil();
            self.gaps[lo..hi].iter_mut().for_each(|g| *g += share);
        }
    }

    /// `collectMessageDemands`.
    fn messages(&mut self, statements: &[Stmt]) {
        for stmt in statements {
            match &stmt.what {
                What::Call(c) => {
                    self.message(&c.from, &c.to, &call_label(c));
                    self.messages(&c.statements);
                    if let Some(name) = assignment_return(c) {
                        self.message(&c.to, &c.from, name);
                    }
                }
                What::Async { from, to, label }
                | What::Return {
                    from, to, label, ..
                } => self.message(from, to, label),
                What::Fragment { sections, .. } => {
                    for s in sections {
                        self.messages(&s.statements);
                    }
                }
                What::Ref { .. } | What::Divider { .. } => {}
            }
        }
    }

    /// `expandSingleGroup`: makes room for a group's label.
    fn group(&mut self, participants: &[String], label: &MeasuredLabel) {
        let members = || {
            participants
                .iter()
                .filter_map(|id| self.index.get(id.as_str()).copied())
        };
        let (Some(lo), Some(hi)) = (members().min(), members().max()) else {
            return;
        };
        let span = self.list[lo..=hi].iter().map(|c| c.width).sum::<f64>()
            + self.gaps[lo..hi].iter().sum::<f64>();
        let missing = label.width + 2.0 * GROUP_PAD_X - span;
        if lo == hi {
            self.list[lo].width += missing.ceil().max(0.0);
        } else {
            self.spread(lo, hi, missing.ceil());
        }
    }
}

/// `layoutColumns`.
fn layout_columns<'m>(model: &'m ZenumlModel, env: &Env<'_, '_>) -> Columns<'m> {
    // A participant is in the last group that declares it: their ids are `g:<ordinal>`.
    let mut group_of: HashMap<&str, u32> = HashMap::new();
    for (i, g) in model.groups.iter().enumerate() {
        let ordinal = g.id[2..].parse().unwrap_or(i as u32);
        for id in &g.participants {
            let of = group_of.entry(id).or_insert(ordinal);
            *of = ordinal.max(*of);
        }
    }
    let mut list = Vec::with_capacity(model.participants.len() + 1);
    if model.has_implicit_starter {
        list.push(implicit_starter());
    }
    for p in &model.participants {
        list.push(measure(p, group_of.get(p.id.as_str()).copied(), env));
    }
    let index: HashMap<&str, usize> = list.iter().enumerate().map(|(i, c)| (c.id, i)).collect();
    let groups: Vec<_> = model
        .groups
        .iter()
        .map(|g| g.label.as_ref().map(|l| env.text(l)))
        .collect();

    // `initialGaps`
    let natural = list.iter().map(|c| c.width).sum::<f64>()
        + env.actor_margin * list.len().saturating_sub(1) as f64;
    let tight = env.ctx.ascii.max_width.is_some_and(|w| natural > w as f64);
    let margin = if tight { 1.0 } else { env.actor_margin };
    let gaps = list
        .windows(2)
        .map(|w| {
            let sides = [w[0].group, w[1].group];
            let pad = if sides[0] == sides[1] {
                0.0
            } else {
                sides.iter().flatten().count() as f64 * GROUP_PAD_X
            };
            margin + pad
        })
        .collect();
    let mut room = Gaps {
        env,
        list: &mut list,
        index: &index,
        gaps,
    };
    room.messages(&model.statements);
    for (g, label) in model.groups.iter().zip(&groups) {
        if let Some(label) = label {
            room.group(&g.participants, label);
        }
    }
    // `placePositions`
    let gaps = room.gaps;
    let mut cursor = 0.0;
    for (i, c) in list.iter_mut().enumerate() {
        c.x = cursor;
        c.center = cursor + half(c.width);
        cursor += c.width + gaps.get(i).copied().unwrap_or(0.0);
    }

    let any_on_top = list.iter().any(|c| c.created_by().is_none());
    let header_height = list
        .iter()
        .filter(|c| !any_on_top || c.created_by().is_none())
        .map(|c| c.height)
        .fold(0.0, f64::max);
    for c in list.iter_mut().filter(|c| c.created_by().is_none()) {
        c.height = header_height;
    }
    let label = groups
        .iter()
        .flatten()
        .map(|l| l.height)
        .fold(0.0, f64::max);
    let gap = if label > 0.0 { GROUP_LABEL_GAP } else { 0.0 };
    Columns {
        group_header_height: if groups.is_empty() {
            0.0
        } else {
            (GROUP_PAD_TOP + label + gap).ceil()
        },
        list,
        index,
        groups,
        header_height,
    }
}

/// `OpenActivation`.
struct Bar {
    column: usize,
    x: f64,
    top: f64,
}

/// `OpenFrame`: what an open fragment spans so far.
#[derive(Clone, Copy)]
struct Frame {
    left: f64,
    right: f64,
}

/// `MessageRows` and `RowWalker`.
struct Rows<'a, 'c, 'm> {
    env: &'a Env<'a, 'c>,
    cols: &'a Columns<'m>,
    y: f64,
    number: usize,
    /// The left edges of each column's open activations.
    bars: Vec<Vec<f64>>,
    frames: Vec<Frame>,
    /// The top of each created participant.
    created: HashMap<&'m str, f64>,
    messages: Vec<Message>,
    activations: Vec<Activation>,
    comments: Vec<Comment>,
    fragments: Vec<Fragment>,
    refs: Vec<Reference>,
    dividers: Vec<Divider>,
}

impl<'m> Rows<'_, '_, 'm> {
    fn walk(&mut self, statements: &'m [Stmt]) {
        for stmt in statements {
            if let Some(text) = stmt.drawn_comment() {
                self.comment(stmt, text);
            }
            match &stmt.what {
                What::Call(c) if c.create => self.create(stmt, c),
                What::Call(c) => {
                    let label = call_label(c);
                    let bottom = self.message(MessageKind::Sync, &c.from, &c.to, &label, true);
                    self.body(c, bottom, true);
                }
                What::Async { from, to, label } => {
                    self.message(MessageKind::Async, from, to, label, true);
                }
                What::Return {
                    from, to, label, ..
                } => {
                    self.message(MessageKind::Return, from, to, label, true);
                }
                What::Fragment {
                    kind,
                    label,
                    sections,
                } => self.fragment(*kind, label.as_deref(), sections),
                What::Ref {
                    participants,
                    label,
                } => self.reference(participants, label),
                What::Divider { label } => self.divider(label),
            }
        }
    }

    /// `expandFrames`.
    fn expand(&mut self, x1: f64, x2: f64) {
        for f in &mut self.frames {
            f.left = f.left.min(x1.min(x2));
            f.right = f.right.max(x1.max(x2));
        }
    }

    fn column(&self, id: &str) -> Option<usize> {
        self.cols.index.get(id).copied()
    }

    /// `anchorX`: a side of the innermost activation of a column.
    fn anchor(&self, column: usize, right: bool) -> f64 {
        match self.bars[column].last() {
            Some(x) if right => x + ACTIVATION_WIDTH,
            Some(x) => *x,
            None => self.cols.list[column].center,
        }
    }

    /// `pushActivation`.
    fn open(&mut self, id: &str, top: f64) -> Option<Bar> {
        let column = self.column(id)?;
        let depth = self.bars[column].len() as f64;
        let x = self.cols.list[column].center - half(ACTIVATION_WIDTH) + depth * ACTIVATION_STEP_X;
        self.bars[column].push(x);
        self.expand(x, x + ACTIVATION_WIDTH);
        Some(Bar { column, x, top })
    }

    /// `popActivation`.
    fn close(&mut self, bar: Option<Bar>, end: f64) {
        let Some(bar) = bar else { return };
        self.bars[bar.column].pop();
        let height = ACTIVATION_MIN_HEIGHT.max(end - bar.top).ceil();
        self.activations.push(Activation {
            column: bar.column,
            rect: Rect::new(bar.x, bar.top, ACTIVATION_WIDTH, height),
        });
        self.expand(bar.x, bar.x + ACTIVATION_WIDTH);
    }

    /// `placeComment`.
    fn comment(&mut self, stmt: &Stmt, text: &str) {
        let anchor = match &stmt.what {
            What::Ref { participants, .. } if !participants.is_empty() => {
                self.column(&participants[0])
            }
            _ => match stmt.ends() {
                Some((from, to)) => self.column(to).or_else(|| self.column(from)),
                None => (!self.cols.list.is_empty()).then_some(0),
            },
        };
        let label = self.env.label(&emoji::resolve(text), COMMENT_MAX_WIDTH);
        let width = (label.width + 2.0 * COMMENT_PAD_X).ceil();
        let height = (label.height + 2.0 * COMMENT_PAD_Y).ceil();
        let center = anchor.map_or(half(width), |c| self.cols.list[c].center);
        let rect = Rect::new((center - half(width)).max(0.0), self.y, width, height);
        self.expand(rect.x, rect.x + width);
        self.comments.push(Comment { rect, label });
        self.y += height + COMMENT_GAP_Y;
    }

    /// `emitMessage`, `numbered` unless it is the return of an assignment. Gives the bottom of
    /// its line.
    fn message(
        &mut self,
        kind: MessageKind,
        from: &str,
        to: &str,
        label: &str,
        numbered: bool,
    ) -> f64 {
        self.message_to(kind, from, to, label, numbered, false)
    }

    fn message_to(
        &mut self,
        kind: MessageKind,
        from: &str,
        to: &str,
        label: &str,
        numbered: bool,
        box_edge: bool,
    ) -> f64 {
        let label = if self.env.numbers && numbered {
            self.number += 1;
            self.env.text(&format!("{}. {label}", self.number))
        } else {
            self.env.text(label)
        };
        let y = (self.y + label.height + MESSAGE_LABEL_GAP).ceil();
        // The parser gives every end of a message a column.
        let (Some(from), Some(to)) = (self.column(from), self.column(to)) else {
            return y;
        };
        let label_y = y - MESSAGE_LABEL_GAP - label.height / 2.0;
        let width = label.width;
        let mut message = Message {
            kind,
            from,
            to,
            from_x: 0.0,
            to_x: 0.0,
            y,
            self_loop: None,
            label,
            label_x: 0.0,
            label_y,
        };
        if from == to {
            // `emitSelfMessage`
            let start = self.anchor(from, true);
            let (right, bottom) = (start + SELF_LOOP_REACH, y + SELF_LOOP_DROP);
            message.from_x = start;
            message.to_x = start;
            message.self_loop = Some((right, bottom));
            message.label_x = start + (SELF_LOOP_REACH / 2.0).max(width / 2.0);
            self.expand(start, right.max(message.label_x + width / 2.0));
            self.messages.push(message);
            self.y = bottom + SELF_LOOP_AFTER_GAP;
            return bottom;
        }
        let target = &self.cols.list[to];
        let rightward = self.cols.list[from].center <= target.center;
        let x1 = self.anchor(from, rightward);
        let x2 = match (box_edge, rightward) {
            (true, true) => target.x,
            (true, false) => target.right(),
            (false, _) => self.anchor(to, !rightward),
        };
        let middle = (x1 + x2) / 2.0;
        message.from_x = x1;
        message.to_x = x2;
        message.label_x = middle;
        self.expand(
            x1.min(x2).min(middle - width / 2.0),
            x1.max(x2).max(middle + width / 2.0),
        );
        self.messages.push(message);
        self.y = y + MESSAGE_ROW_GAP;
        y
    }

    /// `runCallBody` and `finishCallActivation`.
    fn body(&mut self, call: &'m Call, top: f64, always: bool) {
        let nested = !call.statements.is_empty();
        let active = always || nested || call.assignee.is_some();
        let bar = active.then(|| self.open(&call.to, top)).flatten();
        if nested {
            self.walk(&call.statements);
        } else if bar.is_some() || always {
            self.y = self.y.max(top + ACTIVATION_MIN_HEIGHT);
        }
        if let Some(name) = assignment_return(call) {
            let y = self.message(MessageKind::Return, &call.to, &call.from, name, false);
            self.close(bar, y);
            return;
        }
        if bar.is_none() && !always {
            return;
        }
        let end = (top + ACTIVATION_MIN_HEIGHT).max(self.y - MESSAGE_ROW_GAP / 2.0);
        self.close(bar, end);
        self.y = self.y.max(end + ACTIVATION_PAD_BOTTOM);
    }

    /// `placeCreate`.
    fn create(&mut self, stmt: &'m Stmt, call: &'m Call) {
        let cols = self.cols;
        let label = call_label(call);
        let column = self
            .column(&call.to)
            .map(|i| &cols.list[i])
            .filter(|c| c.created_by() == Some(&stmt.ast))
            .filter(|c| call.from != call.to && !self.created.contains_key(c.id));
        let Some(c) = column else {
            let bottom = self.message(MessageKind::Create, &call.from, &call.to, &label, true);
            self.body(call, bottom, false);
            return;
        };
        // `placeCreatedBox`
        let top = self.y.ceil();
        let height = self.env.text(&label).height;
        self.y = self
            .y
            .max(top + half(c.height) - height - MESSAGE_LABEL_GAP);
        let y = self.message_to(
            MessageKind::Create,
            &call.from,
            &call.to,
            &label,
            true,
            true,
        );
        let top = top.max((y - half(c.height)).ceil());
        self.created.insert(c.id, top);
        self.expand(c.x, c.right());
        let bar = top + c.height;
        self.y = self.y.max(bar + MESSAGE_ROW_GAP / 2.0);
        self.body(call, bar, false);
    }

    /// `placeFragment`.
    fn fragment(&mut self, kind: FragmentKind, label: Option<&str>, sections: &'m [Section]) {
        let depth = self.frames.len() as f64;
        let top = self.y.ceil();
        let (tab, tab_width, tab_height) = self.tab(kind.name());
        // `measureFragmentGuard`
        let guard = sections.first().and_then(|s| s.label.as_deref()).or(label);
        let guard = guard
            .map(emoji::resolve)
            .filter(|g| !g.is_empty())
            .map(|g| self.env.label(&format!("[{g}]"), f64::INFINITY));
        let header = guard
            .as_ref()
            .map_or(0.0, |g| g.height + 1.0)
            .max(tab_height);

        self.frames.push(Frame {
            left: f64::INFINITY,
            right: f64::NEG_INFINITY,
        });
        self.y = top + header + FRAGMENT_PAD_Y;
        let mut rules = Vec::new();
        for (i, s) in sections.iter().enumerate() {
            if i > 0 {
                rules.push(self.section(s));
            }
            self.walk(&s.statements);
        }
        let frame = self.frames.pop();

        // `fragmentHorizontalSpan`
        let pad = FRAGMENT_PAD_X + depth * FRAGMENT_NEST_STEP_X;
        let (x1, mut x2) = match frame {
            Some(f) if f.left <= f.right => ((f.left - pad).ceil(), (f.right + pad).ceil()),
            _ => (self.cols.x1(), self.cols.x2().unwrap_or(EMPTY_WIDTH)),
        };
        let guard_width = guard.as_ref().map_or(0.0, |g| g.width);
        let mut least = tab_width + FRAGMENT_TAB_PAD_X;
        if guard_width > 0.0 {
            least += FRAGMENT_GUARD_GAP_X + guard_width + FRAGMENT_TAB_PAD_X;
        }
        for (_, label) in &rules {
            least = least.max(label.width + 2.0 * FRAGMENT_TAB_PAD_X);
        }
        if x2 - x1 < least {
            x2 = (x1 + least).ceil();
        }
        let bottom = (self.y + FRAGMENT_PAD_Y)
            .max(top + header + 2.0 * FRAGMENT_PAD_Y)
            .ceil();
        self.fragments.push(Fragment {
            rect: Rect::new(x1, top, x2 - x1, bottom - top),
            tab_rect: Rect::new(x1, top, tab_width, tab_height),
            tab,
            guard: guard.map(|label| Placed {
                x: x1 + tab_width + FRAGMENT_GUARD_GAP_X + label.width / 2.0,
                y: top + tab_height / 2.0,
                label,
            }),
            sections: rules
                .into_iter()
                .map(|(y, label)| {
                    let placed = Placed {
                        x: x1 + FRAGMENT_TAB_PAD_X + label.width / 2.0,
                        y: y + FRAGMENT_SECTION_HEADER / 2.0,
                        label,
                    };
                    (y, placed)
                })
                .collect(),
        });
        self.expand(x1, x2);
        self.y = bottom + FRAGMENT_AFTER_GAP;
    }

    /// `placeFragmentDivider`: the rule over a section, and its label.
    fn section(&mut self, section: &Section) -> (f64, MeasuredLabel) {
        let y = self.y.ceil();
        let label = section.label.as_deref().map(emoji::resolve);
        let text = match label.filter(|l| !l.is_empty()) {
            Some(label) => format!("[{} {label}]", section.kind),
            None => format!("[{}]", section.kind),
        };
        let label = self.env.label(&text, f64::INFINITY);
        self.y = y + FRAGMENT_SECTION_HEADER.max(label.height + FRAGMENT_SECTION_GAP_Y);
        (y, label)
    }

    /// `measureTab`: the label of a tab, its width and its height.
    fn tab(&self, name: &str) -> (MeasuredLabel, f64, f64) {
        let label = self.env.text(name);
        let width = (label.width + 2.0 * FRAGMENT_TAB_PAD_X).ceil();
        let height = FRAGMENT_TAB_HEIGHT.max(label.height).ceil();
        (label, width, height)
    }

    /// `placeRef`.
    fn reference(&mut self, participants: &[String], label: &str) {
        let (tab, tab_width, tab_height) = self.tab("ref");
        let label = self.env.label(label, f64::INFINITY);
        // `refSpan` and `fitRefSpan`
        let mut x1 = f64::INFINITY;
        let mut x2 = f64::NEG_INFINITY;
        for i in participants.iter().filter_map(|id| self.column(id)) {
            let c = &self.cols.list[i];
            x1 = x1.min(c.x);
            x2 = x2.max(c.right());
        }
        if x1 > x2 {
            x1 = self.cols.x1();
            x2 = self.cols.x2().unwrap_or(EMPTY_WIDTH);
        }
        let least = (tab_width + REF_PAD_X).max(label.width + 2.0 * REF_PAD_X);
        let extra = ((least - (x2 - x1)) / 2.0).ceil().max(0.0);
        (x1, x2) = (x1 - extra, x2 + extra);
        let top = self.y.ceil();
        let height = REF_HEIGHT.max(tab_height + label.height + REF_GAP_Y).ceil();
        self.refs.push(Reference {
            rect: Rect::new(x1, top, x2 - x1, height),
            tab_rect: Rect::new(x1, top, tab_width, tab_height),
            tab,
            label,
        });
        self.expand(x1, x2);
        self.y = top + height + REF_GAP_Y;
    }

    /// `placeDivider`.
    fn divider(&mut self, label: &str) {
        let label = self.env.text(label);
        let width = (label.width + 2.0 * DIVIDER_PAD_X).ceil();
        let height = label.height.ceil();
        let x1 = self.cols.x1();
        let x2 = self.cols.x2().unwrap_or(EMPTY_WIDTH.max(width));
        let center = (x1 + x2) / 2.0;
        let x1 = x1.min(center - width / 2.0 - DIVIDER_PAD_X);
        let x2 = x2.max(center + width / 2.0 + DIVIDER_PAD_X);
        let top = self.y.ceil();
        self.dividers.push(Divider {
            x1,
            x2,
            y: top + half(height),
            label_rect: Rect::new(center - width / 2.0, top, width, height),
            label,
        });
        self.expand(x1, x2);
        self.y = top + height + DIVIDER_GAP_Y;
    }
}

/// `rectFromBounds`.
fn between(x1: f64, y1: f64, x2: f64, y2: f64) -> Rect {
    Rect::new(x1, y1, (x2 - x1).max(0.0), (y2 - y1).max(0.0))
}

/// The box of a label drawn at a centre.
fn around(label: &MeasuredLabel, x: f64, y: f64) -> Rect {
    Rect::new(
        x - label.width / 2.0,
        y - label.height / 2.0,
        label.width,
        label.height,
    )
}

fn divider_extent(d: &Divider) -> Rect {
    let r = &d.label_rect;
    between(d.x1, r.y, d.x2, r.y + r.height)
}

/// `computeContentExtent`.
fn content_extent(l: &Layout<'_>) -> RectUnion {
    let mut all = RectUnion::new();
    for p in &l.participants {
        all.add(&between(p.x, p.top, p.right(), p.bottom));
        if l.mirror_actors && !p.is_implicit_starter() {
            all.add(&Rect::new(p.x, p.bottom, p.width, p.height));
        }
    }
    l.groups.iter().for_each(|(r, _)| all.add(r));
    l.activations.iter().for_each(|a| all.add(&a.rect));
    l.comments.iter().for_each(|c| all.add(&c.rect));
    for f in &l.fragments {
        all.add(&f.rect);
        all.add(&f.tab_rect);
    }
    l.refs.iter().for_each(|r| all.add(&r.rect));
    l.dividers.iter().for_each(|d| all.add(&divider_extent(d)));
    for m in &l.messages {
        let (right, bottom) = m.self_loop.unwrap_or((f64::NEG_INFINITY, m.y));
        let right = right.max(m.from_x).max(m.to_x);
        all.add(&between(m.from_x.min(m.to_x), m.y, right, bottom));
        all.add(&around(&m.label, m.label_x, m.label_y));
    }
    all
}

/// `finiteRect`.
fn finite(all: &RectUnion) -> Rect {
    let r = all.rect();
    if r.x.is_finite() && r.y.is_finite() {
        r
    } else {
        Rect::new(0.0, 0.0, EMPTY_WIDTH, EMPTY_HEIGHT)
    }
}

/// `layoutZenuml`.
pub(super) fn layout<'m>(model: &'m ZenumlModel, ctx: &RenderContext<'_>) -> Layout<'m> {
    let env = &Env::new(ctx);
    let title = model.title.as_deref().map(js_trim);
    let title = title.filter(|t| !t.is_empty()).map(|t| env.text(t));
    let title_band = title
        .as_ref()
        .map_or(0.0, |t| (t.height + TITLE_GAP_Y).ceil());

    let cols = layout_columns(model, env);
    let header_top = title_band + cols.group_header_height;
    let mut rows = Rows {
        env,
        cols: &cols,
        y: header_top + cols.header_height + FIRST_ROW_GAP,
        number: 0,
        bars: vec![Vec::new(); cols.list.len()],
        frames: Vec::new(),
        created: HashMap::new(),
        messages: Vec::new(),
        activations: Vec::new(),
        comments: Vec::new(),
        fragments: Vec::new(),
        refs: Vec::new(),
        dividers: Vec::new(),
    };
    rows.walk(&model.statements);
    let Rows {
        y: end,
        created,
        messages,
        activations,
        comments,
        fragments,
        refs,
        dividers,
        ..
    } = rows;

    // `placeLifelines`
    let mirror_actors = flag(ctx, "zenuml.mirrorActors");
    let bottom = if cols.list.is_empty() && model.statements.is_empty() {
        EMPTY_HEIGHT
    } else {
        end.max(header_top + cols.header_height + FOOTER_GAP_Y)
            .ceil()
    };
    let Columns {
        list: mut participants,
        index,
        groups,
        ..
    } = cols;
    let mut footer: f64 = 0.0;
    for p in &mut participants {
        let top = created.get(p.id).copied();
        p.created = top.is_some();
        p.top = top.unwrap_or(header_top);
        p.bottom = bottom.max(p.lifeline_top());
        if mirror_actors && !p.is_implicit_starter() {
            footer = footer.max(p.height);
        }
    }
    let group_bottom = bottom + footer + GROUP_PAD_BOTTOM;
    let groups = model
        .groups
        .iter()
        .zip(groups)
        .filter_map(|(g, label)| {
            let mut left = f64::INFINITY;
            let mut right = f64::NEG_INFINITY;
            for &i in g
                .participants
                .iter()
                .filter_map(|id| index.get(id.as_str()))
            {
                left = left.min(participants[i].x);
                right = right.max(participants[i].right());
            }
            let rect = Rect::new(
                left - GROUP_PAD_X,
                title_band,
                right - left + 2.0 * GROUP_PAD_X,
                group_bottom - title_band,
            );
            (left <= right).then_some((rect, label))
        })
        .collect();

    let mut layout = Layout {
        participants,
        groups,
        messages,
        activations,
        comments,
        fragments,
        refs,
        dividers,
        title: None,
        mirror_actors,
        bounds: Rect::default(),
    };
    let mut all = content_extent(&layout);
    let content = finite(&all);
    // `stretchDividers`
    for d in &mut layout.dividers {
        d.x1 = d.x1.min(content.x);
        d.x2 = d.x2.max(content.x + content.width);
        d.label_rect.x = (d.x1 + d.x2) / 2.0 - d.label_rect.width / 2.0;
        all.add(&divider_extent(d));
    }
    let mut least = 10.0;
    if let Some(label) = title {
        let x = content.x + content.width / 2.0;
        let y = label.height / 2.0;
        all.add(&around(&label, x, y));
        least += label.width;
        layout.title = Some(Placed { label, x, y });
    }
    // `placeBounds`
    let r = finite(&all);
    layout.bounds = Rect::new(
        (r.x - DIAGRAM_MARGIN).floor(),
        (r.y - DIAGRAM_MARGIN).floor(),
        (r.width.max(least) + 2.0 * DIAGRAM_MARGIN).ceil(),
        (r.height + 2.0 * DIAGRAM_MARGIN).ceil(),
    );
    layout
}
