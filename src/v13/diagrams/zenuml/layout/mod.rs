//! `layout/layout.ts` and `layout/core-group.ts`: the layout of a ZenUML diagram, in px.
//!
//! Most of it follows ZenUML Core, as Mermaid's does: adapted from
//! <https://github.com/mermaid-js/zenuml-core> (MIT), Copyright (c) 2022 Peng Xiao. See
//! LICENSE-ZENUML-CORE.

mod columns;
mod compat;
mod frames;
pub(super) mod measure;
mod right_edge;
pub(super) mod rows;
mod vertical;

use std::borrow::Cow;

use self::columns::{layout_columns, Column, Columns};
use self::frames::measure_frames;
use self::measure::{Env, FRAME_HEADER, FRAME_TAB_CUT, HEADER_TOP};
use self::right_edge::fit_right_edge;
use self::rows::{Activation, Divider, Fragment, Message, MessageKind, Placed, PlacedComment};
use self::vertical::layout_vertical;
use super::emoji;
use super::model::{FragmentKind, Group, ZenumlModel};
use crate::v13::core::pipeline::{limit_error, Limits, RenderContext};
use crate::v13::core::svg::escape::js_max;
use crate::v13::core::svg::style::{is_js_space, js_trim};
use crate::v13::core::text::MeasuredLabel;
use crate::v13::shared::layout::Rect;
use crate::v13::shared::layout::RectUnion;
use crate::Result;

/// The steps of a layout, against `maxLayoutWork` (`withWorkLimit`).
struct Work {
    left: usize,
}

impl Work {
    fn spend(&mut self, steps: usize) -> Result<()> {
        match self.left.checked_sub(steps) {
            Some(left) => {
                self.left = left;
                Ok(())
            }
            None => Err(limit_error(
                "ZenUML layout exceeded its work limit. Reduce the number of calls or nested fragments.",
            )),
        }
    }
}

/// `ParticipantLayout`.
pub(super) struct PlacedParticipant<'m> {
    pub column: Column<'m>,
    pub top: f64,
    /// The bottom end of the lifeline.
    pub bottom: f64,
    /// Drawn where a `new` creates it.
    pub created: bool,
}

impl PlacedParticipant<'_> {
    pub(super) fn lifeline_top(&self) -> f64 {
        self.top + self.column.height
    }
}

/// `TitleLayout`.
pub(super) struct Title<'m> {
    pub text: &'m str,
    pub label: MeasuredLabel,
    pub y: f64,
    pub tab: Rect,
}

/// `ZenumlLayout`.
pub(super) struct Layout<'m> {
    pub participants: Vec<PlacedParticipant<'m>>,
    pub groups: Vec<(&'m Group, Rect)>,
    pub messages: Vec<Message<'m>>,
    pub activations: Vec<Activation<'m>>,
    pub comments: Vec<PlacedComment<'m>>,
    /// The fragments, then the references.
    pub fragments: Vec<Fragment<'m>>,
    pub dividers: Vec<Divider<'m>>,
    pub title: Option<Title<'m>>,
    pub mirror_actors: bool,
    pub bounds: Rect,
}

/// `projectCoreCompatibility`: the model as ZenUML Core draws it.
pub(super) fn drawn_model(model: &ZenumlModel) -> Cow<'_, ZenumlModel> {
    compat::project(model, usize::MAX).unwrap_or(Cow::Borrowed(model))
}

/// The diagrams of at most this many messages, fragments and participants stay far below
/// `maxLayoutWork`.
const SMALL: usize = 250;

/// The limits that Mermaid checks while it lays the diagram out.
pub(super) fn check_limits<'a>(
    model: &ZenumlModel,
    limits: &Limits,
    ctx: impl FnOnce() -> RenderContext<'a>,
) -> Result<()> {
    // A call becomes at most four, and a late alias two.
    let most = model
        .edge_count
        .saturating_mul(4)
        .saturating_add(2 * model.late_aliases.len());
    if model.size + model.participants.len() <= SMALL && most <= limits.max_edges {
        return Ok(());
    }
    let drawn = compat::project(model, limits.max_edges)?;
    layout_within(&drawn, &ctx(), limits.max_layout_work).map(drop)
}

/// `layoutZenuml`, of a diagram [`check_limits`] accepts.
pub(super) fn layout<'m>(model: &'m ZenumlModel, ctx: &RenderContext<'_>) -> Option<Layout<'m>> {
    layout_within(model, ctx, usize::MAX).ok()
}

/// `coreDiagramHeight`.
fn diagram_height(placed: &Placed<'_>, rows_height: f64) -> f64 {
    let mut occurrences = 0.0;
    let mut others = 0.0;
    let mut returns = 0.0;
    for a in &placed.activations {
        occurrences = js_max(occurrences, a.rect.y + a.rect.height - FRAME_HEADER);
    }
    for m in &placed.messages {
        match m.kind {
            MessageKind::Return => returns = js_max(returns, m.y - FRAME_HEADER + m.bottom_pad),
            MessageKind::Create => others = js_max(others, m.y + 40.0 - FRAME_HEADER),
            _ => others = js_max(others, m.self_loop.map_or(m.y, |l| l.2) - FRAME_HEADER),
        }
    }
    for f in &placed.fragments {
        others = js_max(others, f.rect.y + f.rect.height - FRAME_HEADER);
    }
    for d in &placed.dividers {
        others = js_max(others, d.y - FRAME_HEADER);
    }
    js_max(
        js_max(rows_height + 28.0, occurrences + 13.0),
        js_max(others + 13.0, returns),
    )
}

/// `coreFrameBounds`: the view of a diagram without mirrored participants.
fn frame_bounds(placed: &Placed<'_>, height: f64, right: f64, borders: (f64, f64)) -> Rect {
    let mut left = 11.0 + borders.0;
    let mut content_left: f64 = 0.0;
    let mut extent = 0.0;
    for r in placed
        .dividers
        .iter()
        .map(|d| &d.label_rect)
        .chain(placed.comments.iter().map(|c| &c.rect))
    {
        content_left = content_left.min(r.x);
        extent = js_max(extent, r.x + r.width);
    }
    for m in &placed.messages {
        if let Some(b) = &m.badge {
            content_left = content_left.min(b.rect.x);
        }
        if m.self_loop.is_none() {
            content_left = content_left.min(m.label_x - m.label_box.width / 2.0);
        }
    }
    left += js_max(0.0, 10.0 - left - content_left);
    Rect::new(
        -left,
        0.0,
        js_max(right, extent) + left + 11.0 + borders.1,
        height + 47.0,
    )
}

fn between(x1: f64, y1: f64, x2: f64, y2: f64) -> Rect {
    Rect::new(x1, y1, js_max(0.0, x2 - x1), js_max(0.0, y2 - y1))
}

/// `computeContentExtent`, then the bounds `placeBounds` gives mirrored participants.
fn mirrored_bounds(l: &Layout<'_>) -> Rect {
    let mut all = RectUnion::new();
    for p in &l.participants {
        let c = &p.column;
        all.add(&between(c.x, p.top, c.x + c.width, p.bottom));
        if c.participant.is_some() {
            all.add(&Rect::new(c.x, p.bottom, c.width, c.height));
        }
    }
    for (_, r) in &l.groups {
        all.add(r);
    }
    for a in &l.activations {
        all.add(&a.rect);
    }
    for c in &l.comments {
        all.add(&c.rect);
    }
    for f in &l.fragments {
        all.add(&f.rect);
        if f.kind != FragmentKind::Ref {
            all.add(&f.tab);
        }
    }
    for d in &l.dividers {
        let r = &d.label_rect;
        all.add(&between(d.x1, r.y, d.x2, r.y + r.height));
    }
    for m in &l.messages {
        if let Some(b) = &m.badge {
            all.add(&b.rect);
        }
        let mut right = js_max(m.from_x, m.to_x);
        let mut bottom = m.y;
        if let Some((_, r, b)) = m.self_loop {
            right = js_max(right, r);
            bottom = b;
        }
        all.add(&between(m.from_x.min(m.to_x), m.y, right, bottom));
        let label = &m.label_box;
        all.add(&Rect::new(
            m.label_x - label.width / 2.0,
            m.label_y - label.height / 2.0,
            label.width,
            label.height,
        ));
    }
    let r = all.rect();
    let title = l.title.as_ref().map_or(0.0, |t| t.label.width) + 10.0;
    Rect::new(
        (r.x - 21.0).floor(),
        0.0,
        js_max(1.0, (js_max(js_max(r.width, 1.0), title) + 42.0).ceil()),
        js_max(1.0, (r.y + r.height + 1.0).ceil()),
    )
}

/// `coreGroupGeometry`.
fn group_rect(
    group: &Group,
    cols: &Columns<'_>,
    tops: impl Fn(&str) -> f64,
    bottom: f64,
) -> Option<Rect> {
    let mut left = f64::INFINITY;
    let mut right = f64::NEG_INFINITY;
    let mut top = f64::INFINITY;
    for id in &group.participants {
        if let Some(c) = cols.get(id) {
            left = left.min(c.x);
            right = right.max(c.x + c.width);
            top = top.min(tops(id));
        }
    }
    if left == f64::INFINITY {
        return None;
    }
    let y = top - 20.0 + 1.5;
    Some(Rect::new(
        left - 2.0,
        y,
        right - left + 4.0,
        js_max(0.0, bottom - y),
    ))
}

/// `diagramTitleTab`: the tab of the title, its white space collapsed.
fn title_tab(title: &str, env: &Env<'_, '_>) -> Rect {
    let mut line = String::with_capacity(title.len());
    for c in title.chars() {
        let space = is_js_space(c);
        if !space {
            line.push(c);
        } else if !line.ends_with(' ') {
            line.push(' ');
        }
    }
    let width = env.width(&emoji::resolve(&line), &env.fonts.bold);
    Rect::new(1.0, 1.0, width + 8.0 + FRAME_TAB_CUT, FRAME_HEADER - 1.0)
}

fn layout_within<'m>(
    model: &'m ZenumlModel,
    ctx: &RenderContext<'_>,
    max_work: usize,
) -> Result<Layout<'m>> {
    let env = &Env::new(ctx);
    let work = &mut Work { left: max_work };
    let title = model
        .title
        .as_deref()
        .map(js_trim)
        .filter(|t| !t.is_empty())
        .map(|text| Title {
            text,
            label: env.text(text, &env.fonts.bold),
            y: (FRAME_HEADER - 0.5) / 2.0,
            tab: title_tab(text, env),
        });
    let cols = layout_columns(model, env, work)?;
    let rows = layout_vertical(model, env, work)?;
    let rows_height = rows.total_height;
    let mut frames = measure_frames(&model.statements, &cols, rows.rows.len(), work)?;
    let mut placed = rows::layout_rows(&model.statements, env, &cols, rows, &mut frames);

    // A reference counts with the width it has before the frames around it are fitted.
    let refs_right = placed
        .fragments
        .iter()
        .filter(|f| f.kind == FragmentKind::Ref)
        .map(|f| f.rect.x + f.rect.width - frames.right)
        .fold(f64::NEG_INFINITY, js_max);
    let right = fit_right_edge(
        &mut placed,
        &model.statements,
        &cols,
        frames.right,
        env,
        work,
    )?;

    // `placeLifelines`
    let height = diagram_height(&placed, rows_height);
    let bottom = js_max(height + 46.0, HEADER_TOP + cols.header_height + 16.0);
    let created = &placed.created;
    let groups = model
        .groups
        .iter()
        .filter_map(|g| {
            let top = |id: &str| created.get(id).copied().unwrap_or(HEADER_TOP);
            Some((g, group_rect(g, &cols, top, height + 47.0)?))
        })
        .collect();
    let mut bounds = frame_bounds(
        &placed,
        height,
        js_max(right, refs_right),
        (frames.left, frames.right),
    );
    let participants = cols
        .list
        .into_iter()
        .map(|column| {
            let created = placed.created.get(column.id).copied();
            let top = created.unwrap_or(HEADER_TOP);
            PlacedParticipant {
                top,
                bottom: js_max(bottom, top + column.height),
                created: created.is_some(),
                column,
            }
        })
        .collect();
    let mut fragments = placed.fragments;
    fragments.sort_by_key(|f| f.kind == FragmentKind::Ref);
    let mut layout = Layout {
        participants,
        groups,
        messages: placed.messages,
        activations: placed.activations,
        comments: placed.comments,
        fragments,
        dividers: placed.dividers,
        title,
        mirror_actors: env.mirror_actors,
        bounds: Rect::default(),
    };
    if layout.mirror_actors {
        bounds = mirrored_bounds(&layout);
    }
    if let Some(t) = &layout.title {
        bounds.width = js_max(bounds.width, t.tab.width.ceil() + 2.0);
    }
    layout.bounds = bounds;
    Ok(layout)
}
