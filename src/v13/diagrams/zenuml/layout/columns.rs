//! `layout/columns.ts`, `layout/core-participant.ts` and `layout/span-positions.ts`: the
//! columns of the participants.

use std::collections::HashMap;

use super::super::emoji;
use super::super::model::{Kind, Participant, Stmt, What, ZenumlModel, IMPLICIT_STARTER};
use super::super::render::reserved::reserves_icon;
use super::measure::{
    assignment_return, call_label, Env, GLYPH_HEIGHT, MESSAGE_LABEL_PAD_X, PARTICIPANT_EMOJI_WIDTH,
    PARTICIPANT_LINE_GAP, PARTICIPANT_MIN_HEIGHT, PARTICIPANT_MIN_WIDTH, PARTICIPANT_PAD_X,
    PARTICIPANT_PAD_Y,
};
use super::Work;
use crate::v13::core::svg::escape::{js_max, js_round};
use crate::v13::core::text::MeasuredLabel;
use crate::Result;

/// `MeasuredColumn`.
pub(in crate::v13::diagrams::zenuml) struct Column<'m> {
    pub id: &'m str,
    /// `None` for the implicit starter.
    pub participant: Option<&'m Participant>,
    pub kind: Kind,
    pub label: MeasuredLabel,
    pub label_width: f64,
    pub emoji: Option<&'m str>,
    pub stereotype: Option<MeasuredLabel>,
    pub badge: Option<MeasuredLabel>,
    pub glyph_band: Option<f64>,
    pub reserved_icon: bool,
    pub width: f64,
    pub slot: f64,
    pub height: f64,
    pub x: f64,
    pub center: f64,
}

impl Column<'_> {
    /// The right edge of the slot.
    pub(super) fn slot_right(&self) -> f64 {
        self.center + self.slot / 2.0
    }
}

/// `ColumnLayoutResult`.
pub(super) struct Columns<'m> {
    pub list: Vec<Column<'m>>,
    pub index: HashMap<&'m str, usize>,
    pub header_height: f64,
}

impl<'m> Columns<'m> {
    pub(super) fn get(&self, id: &str) -> Option<&Column<'m>> {
        self.index.get(id).map(|&i| &self.list[i])
    }

    /// The centre of a participant's column.
    pub(super) fn center(&self, id: &str) -> Option<f64> {
        self.get(id).map(|c| c.center)
    }
}

/// `badgeTextOf`.
fn badge_text(p: &Participant, kind: Kind, reserved: bool) -> Option<String> {
    let name = match (&p.annotator, kind) {
        _ if reserved => return None,
        (Some(a), Kind::Cloud | Kind::Participant) => a,
        (None, Kind::Cloud) => "Cloud",
        _ => return None,
    };
    Some(format!("@{name}"))
}

/// `coreParticipantWidth` and `coreParticipantSlot`: the box and the slot of a participant.
fn core_widths(
    text: f64,
    icon: bool,
    emoji: bool,
    stereotype: Option<f64>,
    margin: f64,
) -> (f64, f64) {
    let pick = |on: bool, w: f64| if on { w } else { 0.0 };
    let width = js_max(
        js_max(
            text + 16.0 + pick(icon, 28.0) + pick(emoji, PARTICIPANT_EMOJI_WIDTH),
            stereotype.map_or(0.0, |w| w + 8.0),
        ),
        PARTICIPANT_MIN_WIDTH,
    )
    .min(250.0);
    let slot = js_max(
        js_max(
            js_round(text) + pick(icon, 40.0) + pick(emoji, 24.0),
            js_round(stereotype.unwrap_or(0.0)),
        ),
        PARTICIPANT_MIN_WIDTH,
    );
    (width, slot + margin)
}

/// `measureParticipant`.
fn measure<'m>(p: &'m Participant, env: &Env<'_, '_>) -> Column<'m> {
    let fonts = &env.fonts;
    // `visualParticipant`: a typed participant keeps its icon as the starter.
    let kind = match &p.annotator {
        Some(a) if p.kind == Kind::Starter && Kind::of_annotator(a).has_glyph() => {
            Kind::of_annotator(a)
        }
        _ => p.kind,
    };
    let reserved_icon = reserves_icon(p.annotator.as_deref());
    let band = if env.glyph_band > 0.0 {
        env.glyph_band
    } else {
        GLYPH_HEIGHT
    };
    let badge = badge_text(p, kind, reserved_icon);
    let stereotype_text = p
        .stereotype
        .as_ref()
        .filter(|s| !s.is_empty())
        .map(|s| format!("«{s}»"));
    // `separateEmojiRow`
    let separate = stereotype_text.is_none()
        && badge.is_none()
        && (matches!(kind, Kind::Participant | Kind::Starter)
            || (kind.has_glyph() && band == GLYPH_HEIGHT));
    let glyph = p.emoji.as_deref().map(emoji::glyph);
    let label = match glyph {
        Some(g) if !separate => env.label(&format!("{g} {}", p.label), &fonts.bold),
        _ => env.label(&p.label, &fonts.bold),
    };
    let stereotype = stereotype_text.as_ref().map(|t| env.text(t, &fonts.small));
    let badge = badge.map(|t| env.text(&t, &fonts.small));
    let boxes = || {
        [Some(&label), stereotype.as_ref(), badge.as_ref()]
            .into_iter()
            .flatten()
    };
    let text_width = boxes().map(|b| b.width).fold(f64::NEG_INFINITY, js_max);
    let stack_height = boxes().map(|b| b.height).sum::<f64>()
        + (boxes().count() - 1) as f64 * PARTICIPANT_LINE_GAP;

    let icon = kind.has_glyph() || reserved_icon;
    let own_emoji = glyph.filter(|_| separate);
    let label_width = js_max(
        env.width(&emoji::resolve(&p.label), &fonts.bold),
        label.width,
    );
    let default_band = env.glyph_band == 0.0 || env.glyph_band == GLYPH_HEIGHT;
    let core_shape = p.width.is_none() && default_band && badge.is_none();
    let (width, slot) = if core_shape {
        let stereotype = stereotype_text.as_ref().map(|t| env.width(t, &fonts.bold));
        core_widths(
            label_width,
            icon,
            own_emoji.is_some(),
            stereotype,
            env.actor_margin,
        )
    } else {
        let extra = if icon { band + 4.0 } else { 0.0 };
        let emoji = if own_emoji.is_some_and(|e| !e.is_empty()) {
            20.0
        } else {
            0.0
        };
        let text = text_width + extra + emoji + 2.0 * PARTICIPANT_PAD_X;
        let width = js_max(js_max(PARTICIPANT_MIN_WIDTH, text), p.width.unwrap_or(0.0));
        (width, width + env.actor_margin)
    };
    // `participantHeight`
    let own_band = (kind.has_glyph() && env.glyph_band > 0.0).then_some(env.glyph_band);
    let height = if core_shape && label.lines.len() == 1 {
        PARTICIPANT_MIN_HEIGHT
    } else if kind.has_glyph() {
        js_max(
            PARTICIPANT_MIN_HEIGHT,
            js_max(band, stack_height) + 2.0 * PARTICIPANT_PAD_Y,
        )
    } else {
        js_max(
            PARTICIPANT_MIN_HEIGHT,
            stack_height + 2.0 * PARTICIPANT_PAD_Y,
        )
    };
    Column {
        id: &p.id,
        participant: Some(p),
        kind,
        label,
        label_width,
        emoji: own_emoji.filter(|e| !e.is_empty()),
        stereotype,
        badge,
        glyph_band: own_band,
        reserved_icon,
        width,
        slot,
        height,
        x: 0.0,
        center: 0.0,
    }
}

/// `measureImplicitStarter`.
fn implicit_starter<'m>(env: &Env<'_, '_>) -> Column<'m> {
    Column {
        id: IMPLICIT_STARTER,
        participant: None,
        kind: Kind::Starter,
        label: env.label("", &env.fonts.main),
        label_width: 0.0,
        emoji: None,
        stereotype: None,
        badge: None,
        glyph_band: None,
        reserved_icon: false,
        width: PARTICIPANT_MIN_WIDTH,
        slot: PARTICIPANT_MIN_WIDTH + env.actor_margin,
        height: PARTICIPANT_MIN_HEIGHT,
        x: 0.0,
        center: 0.0,
    }
}

/// `SpanConstraint`: the least distance between two columns.
struct Span {
    from: usize,
    to: usize,
    length: f64,
}

struct Demands<'a, 'c, 'm> {
    env: &'a Env<'a, 'c>,
    slots: Vec<f64>,
    index: &'a HashMap<&'m str, usize>,
    spans: Vec<Span>,
}

impl Demands<'_, '_, '_> {
    fn push(&mut self, from: &str, to: &str, label: &str, creation: bool) {
        let (Some(&from), Some(&to)) = (self.index.get(from), self.index.get(to)) else {
            return;
        };
        if from == to {
            return;
        }
        let creation = if creation { self.slots[to] / 2.0 } else { 0.0 };
        self.spans.push(Span {
            from: from.min(to),
            to: from.max(to),
            length: self.env.gap_width(label) + creation + MESSAGE_LABEL_PAD_X,
        });
    }

    /// `collectMessageDemands`.
    fn collect(&mut self, statements: &[Stmt]) {
        for stmt in statements {
            match &stmt.what {
                What::Call(c) => {
                    self.push(&c.from, &c.to, &call_label(c), c.create);
                    self.collect(&c.statements);
                    if let Some(name) = assignment_return(c) {
                        self.push(&c.to, &c.from, name, false);
                    }
                }
                What::Async { from, to, label }
                | What::Return {
                    from, to, label, ..
                } => self.push(from, to, label, false),
                What::Fragment { sections, .. } => {
                    for s in sections {
                        self.collect(&s.statements);
                    }
                }
                What::Ref { .. } | What::Divider { .. } => {}
            }
        }
    }
}

/// `layoutColumns`.
pub(super) fn layout_columns<'m>(
    model: &'m ZenumlModel,
    env: &Env<'_, '_>,
    work: &mut Work,
) -> Result<Columns<'m>> {
    let mut list = Vec::with_capacity(model.participants.len() + 1);
    if model.has_implicit_starter || model.participants.is_empty() {
        list.push(implicit_starter(env));
    }
    list.extend(model.participants.iter().map(|p| measure(p, env)));
    let index: HashMap<&str, usize> = list.iter().enumerate().map(|(i, c)| (c.id, i)).collect();

    let slots: Vec<f64> = list.iter().map(|c| c.slot).collect();
    let spans = slots
        .windows(2)
        .enumerate()
        .map(|(i, w)| Span {
            from: i,
            to: i + 1,
            length: (w[0] + w[1]) / 2.0,
        })
        .collect();
    let mut demands = Demands {
        env,
        slots,
        index: &index,
        spans,
    };
    demands.collect(&model.statements);
    let origin = demands.slots.first().map_or(0.0, |s| s / 2.0);
    let positions = solve_positions(list.len(), demands.spans, work)?;
    for (c, position) in list.iter_mut().zip(positions) {
        c.center = origin + position;
        c.x = c.center - c.width / 2.0;
    }

    let on_top = |c: &Column<'_>| c.participant.is_none_or(|p| p.created_by.is_none());
    let any_on_top = list.iter().any(on_top);
    let header_height = list
        .iter()
        .filter(|c| !any_on_top || on_top(c))
        .map(|c| c.height)
        .fold(0.0, js_max);
    for c in list.iter_mut().filter(|c| on_top(c)) {
        c.height = header_height;
    }
    Ok(Columns {
        list,
        index,
        header_height,
    })
}

#[derive(Clone, Copy)]
struct Gap {
    position: f64,
    velocity: f64,
}

#[derive(Clone, Copy)]
struct Step {
    position: f64,
    velocity: f64,
    predecessor: Option<usize>,
}

/// `Math.sqrt(Number.EPSILON)`: 2^-26.
const EPSILON: f64 = 1.0 / 67_108_864.0;

/// `pathAt`: the longest path to each column, and when a faster one overtakes it.
fn path_at(gaps: &[Gap], incoming: &[Vec<Span>], path: &mut Vec<Step>) -> f64 {
    path.clear();
    path.push(Step {
        position: 0.0,
        velocity: 0.0,
        predecessor: None,
    });
    let mut next_change = f64::INFINITY;
    for to in 1..incoming.len() {
        let (before, gap) = (path[to - 1], gaps[to - 1]);
        let mut best = Step {
            position: before.position + gap.position,
            velocity: before.velocity + gap.velocity,
            predecessor: None,
        };
        for edge in &incoming[to] {
            let entry = path[edge.from];
            let candidate = Step {
                position: entry.position + edge.length,
                velocity: entry.velocity,
                predecessor: Some(edge.from),
            };
            let difference = best.position - candidate.position;
            if difference < -EPSILON
                || (difference.abs() <= EPSILON && best.velocity < candidate.velocity)
            {
                if best.velocity > candidate.velocity {
                    next_change =
                        next_change.min(-difference / (best.velocity - candidate.velocity));
                }
                best = candidate;
            } else if candidate.velocity > best.velocity {
                next_change = next_change.min(difference / (candidate.velocity - best.velocity));
            }
        }
        path.push(best);
    }
    next_change
}

/// `solveSpanPositions`: ZenUML Core's gap solver. It gives the least total width, then spreads
/// the room left between the gaps that can grow. The positions are relative to the first.
fn solve_positions(count: usize, spans: Vec<Span>, work: &mut Work) -> Result<Vec<f64>> {
    if count == 0 {
        return Ok(Vec::new());
    }
    let steps = count + spans.len();
    let mut gaps = vec![
        Gap {
            position: 0.0,
            velocity: 1.0,
        };
        count - 1
    ];
    let mut incoming: Vec<Vec<Span>> = (0..count).map(|_| Vec::new()).collect();
    for span in spans {
        incoming[span.to].push(span);
    }
    for edges in &mut incoming {
        edges.sort_by_key(|e| e.from);
    }
    let mut path = Vec::with_capacity(count);
    loop {
        work.spend(steps)?;
        let next_change = path_at(&gaps, &incoming, &mut path);
        if next_change.is_finite() {
            if path[count - 1].velocity > 0.0 {
                // `freezeCriticalGaps`
                let mut at = count - 1;
                while at > 0 {
                    if let Some(from) = path[at].predecessor {
                        at = from;
                    } else {
                        at -= 1;
                        gaps[at].velocity = 0.0;
                    }
                }
                continue;
            }
            // `advanceGaps`
            let mut advanced = false;
            for gap in &mut gaps {
                let next = gap.position + gap.velocity * next_change;
                if next > gap.position {
                    advanced = true;
                    gap.position = next;
                }
            }
            if advanced {
                continue;
            }
        }
        return Ok(path.iter().map(|s| s.position).collect());
    }
}
