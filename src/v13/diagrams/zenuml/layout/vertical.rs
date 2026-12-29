//! `layout/core-vertical.ts` and `layout/core-return-debt.ts`: the height of each statement.

use std::collections::HashMap;

use super::super::model::{FragmentKind, Section, Stmt, What, ZenumlModel};
use super::measure::{
    self_call, Comment, Env, COMMENT_LINE_HEIGHT, FRAGMENT_GUARD, FRAGMENT_TAB_HEIGHT,
    STATEMENT_MARGIN,
};
use super::Work;
use crate::v13::core::svg::escape::js_max;
use crate::Result;

/// What a statement is, for the heights.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum RowKind {
    Sync,
    Create,
    Return,
    Other,
}

/// `CoreRow`: a statement, in the order of the text (a block's statements follow its owner).
pub(super) struct Row {
    pub kind: RowKind,
    pub depth: usize,
    pub top: f64,
    pub height: f64,
    pub comment_height: f64,
    pub comment: Option<Comment>,
    /// `1.2.3`, when the config shows the numbers.
    pub number: String,
    pub is_self: bool,
    pub has_block: bool,
    assignment: bool,
    in_sync: bool,
    section_reset: bool,
    /// The row after its last nested one.
    pub end: usize,
    /// What the returns above it add to its top (`computeReturnDebt`).
    pub debt: f64,
    /// What the returns in its block add to its height (`inner:`).
    pub inner_debt: f64,
}

impl Row {
    /// `isCollapsedCoreReturn`.
    pub(super) fn is_collapsed_return(&self) -> bool {
        self.kind == RowKind::Return
            && self.height - self.comment_height == if self.is_self { 4.0 } else { 0.0 }
    }
}

/// `CoreVerticalLayout`.
pub(super) struct Rows<'m> {
    pub rows: Vec<Row>,
    /// The top of the box of each created participant.
    pub creation_tops: HashMap<&'m str, f64>,
    pub total_height: f64,
}

/// `Block`.
#[derive(Clone, Copy)]
struct Block<'p> {
    top: f64,
    depth: usize,
    prefix: &'p str,
    inside_occurrence: bool,
    in_sync: bool,
    section_reset: bool,
    parallel: bool,
    offset: usize,
}

struct Walk<'a, 'c, 'm> {
    env: &'a Env<'a, 'c>,
    out: Rows<'m>,
}

/// `layoutCoreVertical`, then `computeReturnDebt`.
pub(super) fn layout_vertical<'m>(
    model: &'m ZenumlModel,
    env: &Env<'_, '_>,
    work: &mut Work,
) -> Result<Rows<'m>> {
    let mut walk = Walk {
        env,
        out: Rows {
            rows: Vec::with_capacity(model.size),
            creation_tops: HashMap::new(),
            total_height: 0.0,
        },
    };
    let total = walk.block(
        &model.statements,
        Block {
            top: 56.0,
            depth: 0,
            prefix: "",
            inside_occurrence: false,
            in_sync: false,
            section_reset: false,
            parallel: false,
            offset: 0,
        },
    );
    let mut out = walk.out;
    out.total_height = total;
    return_debt(&mut out.rows, work)?;
    Ok(out)
}

impl<'m> Walk<'_, '_, 'm> {
    /// `layoutBlock`: gives the bottom of the block.
    fn block(&mut self, statements: &'m [Stmt], block: Block<'_>) -> f64 {
        if statements.is_empty() {
            return block.top;
        }
        let mut cursor = block.top + STATEMENT_MARGIN;
        let mut skipped = 0;
        for (i, stmt) in statements.iter().enumerate() {
            if block.parallel && i != 0 {
                cursor += 1.0;
            }
            let number = if self.env.numbers {
                let n = block.offset + i + skipped + 1;
                if block.prefix.is_empty() {
                    n.to_string()
                } else {
                    format!("{}.{n}", block.prefix)
                }
            } else {
                String::new()
            };
            let at = Block {
                top: cursor,
                section_reset: block.section_reset && i == 0,
                ..block
            };
            let height = self.row(stmt, at, number, i + 1 == statements.len());
            skipped += stmt.empty_after;
            cursor += height
                + STATEMENT_MARGIN
                + stmt.empty_after as f64
                    * (STATEMENT_MARGIN + if block.parallel { 1.0 } else { 0.0 });
        }
        cursor
    }

    /// `measureRow` and `measureStatement`.
    fn row(&mut self, stmt: &'m Stmt, block: Block<'_>, number: String, last: bool) -> f64 {
        let call = match &stmt.what {
            What::Call(c) => Some(&**c),
            _ => None,
        };
        let virtual_starter = call.is_some_and(|c| c.targets_virtual_starter);
        let is_self = !virtual_starter && stmt.ends().is_some_and(|(from, to)| from == to);
        // An empty pair of braces makes no constructor block.
        let has_block =
            call.is_some_and(|c| !c.statements.is_empty() || (!c.create && c.has_block));
        let comment = stmt.drawn_comment().map(|c| self.env.comment(c));
        let comment_height = comment
            .as_ref()
            .map_or(0.0, |c| c.lines.len().max(1) as f64 * COMMENT_LINE_HEIGHT);
        let index = self.out.rows.len();
        self.out.rows.push(Row {
            kind: match (&stmt.what, call) {
                (What::Return { .. }, _) => RowKind::Return,
                (_, Some(c)) if c.create => RowKind::Create,
                (_, Some(_)) => RowKind::Sync,
                _ => RowKind::Other,
            },
            depth: block.depth,
            top: block.top,
            height: 0.0,
            comment_height,
            comment,
            number: String::new(),
            is_self,
            has_block,
            assignment: call.is_some_and(|c| c.assigned()),
            in_sync: block.in_sync,
            section_reset: block.section_reset,
            end: 0,
            debt: 0.0,
            inner_debt: 0.0,
        });
        let collapses = last && block.inside_occurrence;
        let height = match &stmt.what {
            What::Call(c) => {
                let top = block.top + comment_height;
                if c.create {
                    self.out.creation_tops.insert(&c.to, top);
                }
                let height = match (c.create, is_self) {
                    (true, _) => 40.0,
                    (_, true) => self_call(false).height,
                    _ => 16.0,
                };
                let start = top + height;
                let body = if has_block {
                    let bottom = self.block(
                        &c.statements,
                        Block {
                            top: start,
                            depth: block.depth + 1,
                            prefix: &number,
                            inside_occurrence: true,
                            in_sync: !c.create,
                            section_reset: false,
                            parallel: false,
                            offset: 0,
                        },
                    );
                    bottom - start + 2.0
                } else {
                    22.0
                };
                let returned = match c.assigned() && (c.create || !is_self) {
                    // A constructor's block holds the full row of its return.
                    true if c.create && has_block => 16.0,
                    true => 12.0,
                    false => 0.0,
                };
                comment_height + height + body + returned
            }
            What::Async { .. } => {
                comment_height
                    + if is_self {
                        self_call(true).height
                    } else {
                        16.0
                    }
            }
            What::Return { .. } => {
                comment_height
                    + match (is_self, collapses) {
                        (true, true) => 4.0,
                        (true, false) => 20.0,
                        (false, true) => 0.0,
                        (false, false) => 16.0,
                    }
            }
            What::Divider { .. } => comment_height + 40.0,
            What::Ref { label, .. } => {
                let text = self.env.text(label, &self.env.fonts.bold).height;
                comment_height + js_max(74.0, 54.0 + text)
            }
            What::Fragment { kind, sections, .. } => {
                self.fragment(*kind, sections, block, &number, comment_height)
            }
        };
        let end = self.out.rows.len();
        let row = &mut self.out.rows[index];
        row.height = height;
        row.number = number;
        row.end = end;
        height
    }

    /// `measureFragment`.
    fn fragment(
        &mut self,
        kind: FragmentKind,
        sections: &'m [Section],
        block: Block<'_>,
        number: &str,
        comment_height: f64,
    ) -> f64 {
        let mut cursor = block.top + 1.0 + FRAGMENT_TAB_HEIGHT + comment_height;
        let mut offset = 0;
        for (i, section) in sections.iter().enumerate() {
            let labelled = section.label.as_deref().is_some_and(|l| !l.is_empty());
            cursor += match kind {
                FragmentKind::Alt => FRAGMENT_GUARD,
                FragmentKind::Try if i > 0 => 20.0,
                FragmentKind::Try | FragmentKind::Section => 0.0,
                _ if labelled => FRAGMENT_GUARD,
                _ => 0.0,
            };
            if i > 0 {
                cursor += 9.0;
            }
            cursor = self.block(
                &section.statements,
                Block {
                    top: cursor,
                    depth: block.depth + 1,
                    prefix: number,
                    offset,
                    inside_occurrence: block.inside_occurrence,
                    in_sync: false,
                    section_reset: i > 0,
                    parallel: kind == FragmentKind::Par,
                },
            );
            offset += section
                .statements
                .iter()
                .map(|s| 1 + s.empty_after)
                .sum::<usize>();
        }
        cursor - block.top + 10.0 + 1.0
    }
}

/// The debt of the returns of an open block.
#[derive(Clone, Copy, Default)]
struct Debt {
    all: f64,
    direct: f64,
    /// The row whose block it is, and whether that is a synchronous call.
    owner: Option<(usize, bool)>,
    has_assignment: bool,
}

/// The height a return is drawn with, where Core's positions give it none.
const RETURN_HEIGHT: f64 = 16.0;

/// `closeBlock`.
fn close_block(debts: &mut Vec<Debt>, shifts: &mut Vec<f64>, rows: &mut [Row]) {
    let Some(closed) = debts.pop() else { return };
    shifts.pop();
    let Some((owner, is_sync)) = closed.owner else {
        return;
    };
    let inner = closed.all - closed.direct + js_max(closed.direct - RETURN_HEIGHT, 0.0);
    if inner > 0.0 {
        rows[owner].inner_debt = inner;
    }
    if let (true, Some(parent)) = (is_sync, debts.last_mut()) {
        parent.all += inner;
        if closed.has_assignment {
            parent.all += 4.0;
        }
    }
}

/// `computeReturnDebt`: Core gives most returns no height and draws them 16 pixels high. The
/// statements after them move down.
fn return_debt(rows: &mut [Row], work: &mut Work) -> Result<()> {
    let mut debts = vec![Debt::default()];
    // `nbAssignShift`. An owner's block has no entry of its own, as in Mermaid.
    let mut shifts = vec![0.0];
    for i in 0..rows.len() {
        let depth = rows[i].depth;
        while debts.len() > depth + 1 {
            close_block(&mut debts, &mut shifts, rows);
        }
        while debts.len() < depth + 1 {
            debts.push(Debt::default());
            shifts.push(0.0);
        }
        if rows[i].section_reset {
            debts[depth].all = 0.0;
            debts[depth].direct = 0.0;
        }
        work.spend(depth + 1)?;
        let mut total = 0.0;
        for (d, debt) in debts.iter().enumerate() {
            total += debt.all + shifts.get(d).copied().unwrap_or(0.0);
        }
        let row = &mut rows[i];
        row.debt = total;
        if row.kind == RowKind::Return && !row.is_self && row.height <= 0.0 {
            let debt = &mut debts[depth];
            if debt.direct == 0.0 && total != 0.0 && row.in_sync {
                if shifts.len() <= depth {
                    shifts.resize(depth + 1, 0.0);
                }
                shifts[depth] += 1.0;
            }
            debt.all += RETURN_HEIGHT;
            debt.direct += RETURN_HEIGHT;
        }
        if matches!(row.kind, RowKind::Sync | RowKind::Create) && row.has_block {
            let is_sync = row.kind == RowKind::Sync;
            debts.push(Debt {
                owner: Some((i, is_sync)),
                has_assignment: is_sync && row.assignment && !row.is_self,
                ..Debt::default()
            });
        }
    }
    while debts.len() > 1 {
        close_block(&mut debts, &mut shifts, rows);
    }
    Ok(())
}
