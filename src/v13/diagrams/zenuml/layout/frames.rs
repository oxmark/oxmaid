//! `layout/core-frame.ts`: the columns that the frame of each fragment and reference spans.

use super::super::model::{Stmt, What, IMPLICIT_STARTER};
use super::columns::Columns;
use super::measure::FRAGMENT_PADDING;
use super::Work;
use crate::v13::core::svg::escape::js_max;
use crate::Result;

/// The horizontal place of a frame.
#[derive(Clone, Copy)]
pub(super) struct FrameBox {
    pub x1: f64,
    pub x2: f64,
    pub content_inset: f64,
}

/// The frames of `measureCoreFrames`.
pub(super) struct Frames {
    /// By the row of its statement.
    pub boxes: Vec<Option<FrameBox>>,
    /// The widest borders at the sides of the diagram.
    pub left: f64,
    pub right: f64,
}

/// The first and last columns of something.
#[derive(Clone, Copy)]
struct Range {
    left: usize,
    /// One past the last; 0 for none.
    right: usize,
}

impl Range {
    const NONE: Range = Range {
        left: usize::MAX,
        right: 0,
    };

    fn touch(&mut self, column: Option<&usize>) {
        if let Some(&i) = column {
            self.join(Range {
                left: i,
                right: i + 1,
            });
        }
    }

    fn join(&mut self, other: Range) {
        self.left = self.left.min(other.left);
        self.right = self.right.max(other.right);
    }
}

/// A frame, with the most frames nested along each of its sides (`longestPath`) and the steps
/// Mermaid counts to find them.
#[derive(Clone, Copy)]
struct Frame {
    range: Range,
    left_depth: usize,
    right_depth: usize,
    left_steps: usize,
    right_steps: usize,
}

struct Walk<'a, 'm> {
    cols: &'a Columns<'m>,
    boxes: Vec<Option<FrameBox>>,
    steps: usize,
    row: usize,
}

/// `measureCoreFrames`.
pub(super) fn measure_frames(
    statements: &[Stmt],
    cols: &Columns<'_>,
    rows: usize,
    work: &mut Work,
) -> Result<Frames> {
    let mut walk = Walk {
        cols,
        boxes: vec![None; rows],
        steps: 0,
        row: 0,
    };
    let mut roots = Vec::new();
    walk.collect(statements, IMPLICIT_STARTER, &mut roots);
    work.spend(walk.steps)?;
    let border = |depth: fn(&Frame) -> usize| {
        roots.iter().map(depth).max().unwrap_or(0) as f64 * FRAGMENT_PADDING
    };
    Ok(Frames {
        left: border(|f| f.left_depth),
        right: border(|f| f.right_depth),
        boxes: walk.boxes,
    })
}

impl Walk<'_, '_> {
    /// `collectFrame`.
    fn collect(&mut self, statements: &[Stmt], origin: &str, frames: &mut Vec<Frame>) -> Range {
        let mut range = Range::NONE;
        let index = &self.cols.index;
        for stmt in statements {
            let row = self.row;
            self.row += 1;
            if let Some((from, to)) = stmt.ends() {
                range.touch(index.get(from));
                let to_caller = matches!(
                    stmt.what,
                    What::Return {
                        explicit_arrow: false,
                        ..
                    }
                );
                if !to_caller {
                    range.touch(index.get(to));
                }
            }
            match &stmt.what {
                What::Call(c) => {
                    range.join(self.collect(&c.statements, &c.to, frames));
                }
                What::Fragment { sections, .. } => {
                    let mut children = Vec::new();
                    let mut own = Range::NONE;
                    for s in sections {
                        own.join(self.collect(&s.statements, origin, &mut children));
                    }
                    own.touch(index.get(origin));
                    range.join(own);
                    let frame = self.frame(row, own, &children);
                    frames.push(frame);
                }
                What::Ref { participants, .. } => {
                    let mut own = Range::NONE;
                    for id in participants {
                        own.touch(index.get(id.as_str()));
                    }
                    // A single participant's frame reaches the caller too.
                    if own.left.saturating_add(1) >= own.right {
                        own.touch(index.get(origin));
                    }
                    range.join(own);
                    let frame = self.frame(row, own, &[]);
                    frames.push(frame);
                }
                _ => {}
            }
        }
        range
    }

    fn frame(&mut self, row: usize, range: Range, children: &[Frame]) -> Frame {
        let mut frame = Frame {
            range,
            left_depth: 1,
            right_depth: 1,
            left_steps: children.len() + 1,
            right_steps: children.len() + 1,
        };
        for c in children {
            if c.range.left == range.left {
                frame.left_depth = frame.left_depth.max(c.left_depth + 1);
                frame.left_steps += c.left_steps;
            }
            if c.range.right == range.right {
                frame.right_depth = frame.right_depth.max(c.right_depth + 1);
                frame.right_steps += c.right_steps;
            }
        }
        self.steps += frame.left_steps + frame.right_steps;
        let left = frame.left_depth as f64 * FRAGMENT_PADDING;
        let right = frame.right_depth as f64 * FRAGMENT_PADDING;
        let list = &self.cols.list;
        let last = range.right.checked_sub(1).and_then(|i| list.get(i));
        self.boxes[row] = Some(match (list.get(range.left), last) {
            (Some(l), Some(r)) => {
                let span = l.center - l.slot / 2.0;
                FrameBox {
                    x1: span - left,
                    content_inset: left + l.slot / 2.0,
                    x2: js_max(r.slot_right(), span + 100.0) + right,
                }
            }
            _ => {
                let width = list.last().map_or(0.0, |c| c.slot_right());
                FrameBox {
                    x1: -left,
                    x2: js_max(200.0, width) - left,
                    content_inset: left,
                }
            }
        });
        frame
    }
}
