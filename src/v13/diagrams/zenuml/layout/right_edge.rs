//! `layout/core-right-edge.ts`: how wide the diagram and its frames are.

use super::super::emoji;
use super::super::model::{FragmentKind, Stmt, What};
use super::columns::Columns;
use super::measure::{call_label, typed_assignee, Env, FRAGMENT_PADDING, LABEL_PADDING};
use super::rows::{Fragment, Message, Placed};
use super::Work;
use crate::v13::core::svg::escape::{js_max, js_round};
use crate::Result;

fn bottom(f: &Fragment<'_>) -> f64 {
    f.rect.y + f.rect.height
}

/// `containY`.
fn contains_y(outer: &Fragment<'_>, inner: &Fragment<'_>) -> bool {
    outer.rect.y <= inner.rect.y && bottom(outer) >= bottom(inner)
}

/// `fragmentMinimumWidth`.
fn minimum_width(f: &Fragment<'_>, env: &Env<'_, '_>) -> f64 {
    let guard = |condition: &str, keyword: f64| {
        let gap = if keyword != 0.0 && !condition.is_empty() {
            4.0
        } else {
            0.0
        };
        (10.0 + env.width(&emoji::resolve(condition), &env.fonts.bold) + keyword + gap).ceil()
    };
    let mut width = f.tab.width.ceil() + 22.0;
    if !f.guard.is_empty() {
        let keyword = f.guard_keyword.as_ref().map_or(0.0, |k| k.width);
        width = js_max(width, guard(&f.guard, keyword));
    }
    for s in &f.sections {
        let keyword = s.keyword.as_ref().map_or(0.0, |k| k.width);
        if matches!(s.kind, "catch" | "finally") {
            width = js_max(width, keyword + s.condition_width + 18.0);
        }
        if f.kind == FragmentKind::Alt {
            width = js_max(width, guard(&s.condition, keyword));
        }
    }
    width
}

struct SelfWidths<'a, 'c, 'm> {
    env: &'a Env<'a, 'c>,
    cols: &'a Columns<'m>,
    right: f64,
    extra: f64,
}

impl SelfWidths<'_, '_, '_> {
    /// `measureSelf`.
    fn add(&mut self, id: &str, signature: &str, creation: bool) {
        let Some(col) = self.cols.get(id) else {
            return;
        };
        let padding = if creation { col.slot / 2.0 } else { 0.0 };
        let width = self.env.gap_width(signature) + padding;
        self.extra = js_max(self.extra, width - (self.right - col.center));
    }

    /// `visit`. `created` is the participant whose constructor holds the statements.
    fn visit(&mut self, statements: &[Stmt], created: Option<&str>) {
        for stmt in statements {
            match &stmt.what {
                What::Fragment { sections, .. } => {
                    for s in sections {
                        self.visit(&s.statements, created);
                    }
                }
                What::Call(c) => {
                    self.visit(&c.statements, c.create.then_some(&c.to));
                    if c.from != c.to || c.targets_virtual_starter {
                        continue;
                    }
                    let mut label = call_label(c);
                    if c.assignee.is_some() {
                        label = format!("{} = {label}", typed_assignee(c));
                    }
                    self.add(&c.from, &label, c.create);
                }
                What::Async { from, to, label } if from == to => self.add(from, label, false),
                What::Return {
                    from,
                    to,
                    label,
                    explicit_arrow,
                } if from == to || (!explicit_arrow && created == Some(from)) => {
                    self.add(from, label, false);
                }
                _ => {}
            }
        }
    }
}

/// `coreContextWidth`.
fn context_width(statements: &[Stmt], cols: &Columns<'_>, env: &Env<'_, '_>) -> f64 {
    let Some(last) = cols.list.last() else {
        return 0.0;
    };
    let mut widths = SelfWidths {
        env,
        cols,
        right: last.slot_right(),
        extra: 0.0,
    };
    widths.visit(statements, None);
    js_max(100.0, widths.right) + widths.extra
}

/// `FragmentSpan`.
struct Span {
    right: f64,
    depth: usize,
}

/// `fitSelfCalls`: widens the innermost frame around each self call.
fn fit_self_calls(
    messages: &[Message<'_>],
    fragments: &[Fragment<'_>],
    spans: &mut [Span],
    env: &Env<'_, '_>,
    work: &mut Work,
) -> Result<f64> {
    let mut right = 0.0;
    for m in messages {
        let Some((top, _, loop_bottom)) = m.self_loop else {
            continue;
        };
        let signature_x = m
            .assignment
            .as_ref()
            .map_or(m.from_x + 6.0, |a| a.signature_x);
        let width = env.width(&emoji::resolve(&m.label), &env.fonts.main);
        let content = js_round(js_max(m.from_x + 29.5, signature_x + width)) + LABEL_PADDING;
        right = js_max(right, content);
        work.spend(spans.len())?;
        let mut owner: Option<usize> = None;
        for (i, f) in fragments.iter().enumerate() {
            if top >= f.rect.y
                && loop_bottom <= bottom(f)
                && owner.is_none_or(|o| f.rect.height < fragments[o].rect.height)
            {
                owner = Some(i);
            }
        }
        if let Some(o) = owner {
            spans[o].right = js_max(spans[o].right, content);
        }
    }
    Ok(right)
}

/// `measureCoreRightEdge`: sets the widths of the frames, and gives the right edge.
pub(super) fn fit_right_edge(
    placed: &mut Placed<'_>,
    statements: &[Stmt],
    cols: &Columns<'_>,
    border: f64,
    env: &Env<'_, '_>,
    work: &mut Work,
) -> Result<f64> {
    let mut right = context_width(statements, cols, env);
    // `fitMessageLabels`
    for m in placed.messages.iter().filter(|m| m.self_loop.is_none()) {
        right = js_max(right, m.label_x + m.label_box.width / 2.0 + LABEL_PADDING);
    }
    let fragments = &mut placed.fragments;
    let mut spans: Vec<Span> = fragments
        .iter()
        .map(|f| Span {
            right: f.rect.x + f.rect.width,
            depth: 0,
        })
        .collect();
    work.spend(2 * spans.len() * spans.len())?;
    // `countContainingSpans`
    for i in 0..spans.len() {
        let inner = &fragments[i];
        spans[i].depth = (0..spans.len())
            .filter(|&o| {
                o != i
                    && contains_y(&fragments[o], inner)
                    && fragments[o].rect.x <= inner.rect.x
                    && spans[o].right >= spans[i].right
            })
            .count();
    }
    for span in &mut spans {
        let target = right + border - span.depth as f64 * FRAGMENT_PADDING;
        if span.right >= target - 20.0 && span.right < target {
            span.right = target;
        }
    }
    let content = fit_self_calls(&placed.messages, fragments, &mut spans, env, work)?;
    right = js_max(right, content - border);

    let mut order: Vec<usize> = (0..spans.len()).collect();
    order.sort_by(|&a, &b| {
        fragments[a]
            .rect
            .height
            .total_cmp(&fragments[b].rect.height)
    });
    for i in order {
        let f = &fragments[i];
        let own = js_max(
            js_max(spans[i].right, f.rect.x + minimum_width(f, env)),
            f.tab.x + f.tab.width,
        );
        spans[i].right = own;
        for (parent, span) in fragments.iter().zip(&mut spans) {
            if parent.rect.y < f.rect.y && parent.rect.x <= f.rect.x && contains_y(parent, f) {
                span.right = js_max(span.right, own + FRAGMENT_PADDING);
            }
        }
        right = js_max(right, own - border);
    }
    for (f, span) in fragments.iter_mut().zip(&spans) {
        f.rect.width = span.right - f.rect.x;
    }
    Ok(right)
}
