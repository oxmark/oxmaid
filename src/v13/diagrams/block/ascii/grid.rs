//! The blocks' grid in cells, `src/ascii/grid.ts`: every column of a container as wide as its
//! widest child needs, the labels cut until the drawing fits.

use std::collections::BTreeMap;

use super::super::{Block, BlockModel, BlockType};
use super::{LABEL_CAP, TITLE_FRAME};
use crate::v13::core::ascii::CellRect;
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::style::js_trim;
use crate::v13::core::text::label_source;
use crate::v13::shared::ascii::{cell_label, cut, markdown_always, text_of, widest};

/// `minLabel`: the narrowest a label is cut to.
const MIN_LABEL: i64 = 2;

/// `TextSpacing`: the lengths as (x, y).
struct Spacing {
    pad: (i64, i64),
    gap: (i64, i64),
    margin: (i64, i64),
}

static COMPACT: Spacing = Spacing {
    pad: (1, 0),
    gap: (4, 2),
    margin: (2, 1),
};

static ROOMY: Spacing = Spacing {
    pad: (2, 1),
    gap: (6, 3),
    margin: (3, 1),
};

/// `TextBox`: a block placed, a parent before its children.
pub(super) struct TextBox<'a> {
    pub block: &'a Block,
    pub frame: bool,
    /// The box of the frame around it.
    pub parent: Option<usize>,
    pub rect: CellRect,
    /// The label's lines, as cut.
    pub lines: Vec<String>,
}

pub(super) struct BlockText<'a> {
    pub boxes: Vec<TextBox<'a>>,
    pub width: i64,
    pub height: i64,
}

/// `TextLabel`.
#[derive(Default)]
pub(super) struct TextLabel {
    pub lines: Vec<String>,
    width: i64,
}

/// `textLabel`.
pub(super) fn text_label(text: &str, ctx: &RenderContext<'_>) -> TextLabel {
    if text.is_empty() {
        return TextLabel::default();
    }
    let source = label_source(text, false, markdown_always(ctx.config));
    let label = cell_label(&source, f64::INFINITY, Some(&ctx.inline));
    let lines: Vec<String> = (0..label.lines.len())
        .map(|i| js_trim(&text_of(&label, i)).to_string())
        .collect();
    TextLabel {
        width: widest(&lines),
        lines,
    }
}

struct Node<'a> {
    block: &'a Block,
    space: bool,
    frame: bool,
    label: TextLabel,
    span: i64,
    cells: usize,
    children: Vec<usize>,
    w: i64,
    h: i64,
    /// The height of the box itself, above the children of a block that is no frame.
    own: i64,
    grid: Option<Grid>,
}

/// `Grid`: a container's columns and rows.
struct Grid {
    columns: i64,
    column: i64,
    rows: Vec<i64>,
    /// By child, its first column and its row, `None` for a space.
    at: Vec<(i64, Option<usize>)>,
}

impl Grid {
    /// `inner`: the size of the cells.
    fn size(&self, s: &Spacing) -> (i64, i64) {
        let rows = self.rows.len() as i64;
        let w = self.columns * self.column + (self.columns - 1) * s.gap.0;
        let h = self.rows.iter().sum::<i64>() + (rows - 1) * s.gap.1;
        (
            if self.columns > 0 { w } else { 0 },
            if rows > 0 { h } else { 0 },
        )
    }
}

/// `gridPosition`.
fn grid_position(columns: i64, pos: i64) -> (i64, i64) {
    match columns {
        ..=0 => (pos, 0),
        1 => (0, pos),
        _ => (pos % columns, pos / columns),
    }
}

/// `gridAdvance`.
fn grid_advance(columns: i64, pos: i64, span: i64) -> i64 {
    pos + if columns > 0 {
        span.min(columns - pos % columns)
    } else {
        span
    }
}

struct Layout<'a> {
    nodes: Vec<Node<'a>>,
    roots: Vec<usize>,
    columns: i64,
    spacing: &'static Spacing,
    mark: &'a str,
}

impl<'a> Layout<'a> {
    /// `tree`: the nodes, a parent before its children.
    fn new(model: &'a BlockModel, ctx: &RenderContext<'_>, mark: &'a str) -> Layout<'a> {
        let mut nodes: Vec<Node<'a>> = Vec::with_capacity(model.blocks.len());
        let mut roots = Vec::with_capacity(model.top.len());
        let mut stack: Vec<(usize, Option<usize>)> =
            model.top.iter().rev().map(|&b| (b, None)).collect();
        while let Some((b, parent)) = stack.pop() {
            let block = &model.blocks[b];
            let space = block.ty == BlockType::Space;
            let index = nodes.len();
            match parent {
                Some(p) => nodes[p].children.push(index),
                None => roots.push(index),
            }
            nodes.push(Node {
                block,
                space,
                frame: block.is_composite(),
                label: text_label(if space { "" } else { &block.label }, ctx),
                span: if space { 1 } else { block.span as i64 },
                cells: block.cells.unwrap_or(1.0) as usize,
                children: Vec::with_capacity(block.children.len()),
                w: 0,
                h: 0,
                own: 0,
                grid: None,
            });
            stack.extend(block.children.iter().rev().map(|&c| (c, Some(index))));
        }
        Layout {
            nodes,
            roots,
            columns: model.columns as i64,
            spacing: if ctx.ascii.roomy { &ROOMY } else { &COMPACT },
            mark,
        }
    }

    /// `gridOf`.
    fn grid_of(&self, children: &[usize], columns: i64) -> Grid {
        let (gap, _) = self.spacing.gap;
        // `positions`.
        let mut at = Vec::with_capacity(children.len());
        let mut pos = 0;
        let mut last_column = 0;
        let mut column = 0;
        let mut rows: BTreeMap<i64, i64> = BTreeMap::new();
        for &i in children {
            let c = &self.nodes[i];
            let (px, py) = grid_position(columns, pos);
            at.push((px, py));
            if c.space {
                for _ in 0..c.cells {
                    last_column = last_column.max(grid_position(columns, pos).0 + 1);
                    pos = grid_advance(columns, pos, 1);
                }
                continue;
            }
            last_column = last_column.max(px + c.span);
            pos = grid_advance(columns, pos, c.span);
            let share = (c.w - (c.span - 1) * gap) as f64 / c.span as f64;
            column = column.max(share.ceil() as i64);
            let row = rows.entry(py).or_insert(0);
            *row = (*row).max(c.h);
        }
        let index: BTreeMap<i64, usize> = rows.keys().copied().zip(0..).collect();
        Grid {
            columns: last_column,
            column,
            rows: rows.into_values().collect(),
            at: at
                .into_iter()
                .zip(children)
                .map(|((px, py), &c)| {
                    let row = index.get(&py).copied();
                    (px, row.filter(|_| !self.nodes[c].space))
                })
                .collect(),
        }
    }

    /// `measure`, a node's children being measured.
    fn measure(&mut self, i: usize, cap: i64) {
        let s = self.spacing;
        let node = &self.nodes[i];
        if node.space {
            return;
        }
        let grid = (!node.children.is_empty()).then(|| {
            let columns = node.block.columns.unwrap_or(-1.0) as i64;
            self.grid_of(&node.children, columns)
        });
        let (w, h) = grid.as_ref().map_or((0, 0), |g| g.size(s));
        let node = &mut self.nodes[i];
        node.grid = grid;
        let label = node.label.width.min(cap);
        if node.frame {
            let title = if label > 0 { label + TITLE_FRAME } else { 0 };
            node.w = (w + 2 * s.margin.0 + 2).max(title).max(4);
            node.h = h + 2 * s.margin.1 + 2;
        } else {
            node.own = (node.label.lines.len() as i64).max(1) + 2 * s.pad.1 + 2;
            node.w = (label.max(1) + 2 * s.pad.0 + 2).max(w);
            node.h = node.own + if h > 0 { s.gap.1 + h } else { 0 };
        }
    }

    /// `place`: the children of a grid in `area`, which they fill.
    fn place(&self, children: &[usize], g: &Grid, area: &CellRect) -> Vec<(usize, CellRect)> {
        let (gap_x, gap_y) = self.spacing.gap;
        let column = if g.columns > 0 {
            let fill = area.width - (g.columns - 1) * gap_x;
            g.column.max(fill.div_euclid(g.columns))
        } else {
            0
        };
        let n = g.rows.len() as i64;
        let spare = (area.height - g.size(self.spacing).1).max(0);
        let mut y = area.y;
        let rows: Vec<(i64, i64)> = (1..)
            .zip(&g.rows)
            .map(|(i, h)| {
                let h = h + spare / n + if i == n { spare % n } else { 0 };
                let top = y;
                y += h + gap_y;
                (top, h)
            })
            .collect();
        children
            .iter()
            .zip(&g.at)
            .filter_map(|(&c, &(px, row))| {
                let (top, height) = rows[row?];
                let span = self.nodes[c].span;
                let x = area.x + px * (column + gap_x);
                let width = span * column + (span - 1) * gap_x;
                Some((c, CellRect::new(x, top, width, height)))
            })
            .collect()
    }

    /// `childArea`.
    fn child_area(&self, node: &Node<'_>, cell: &CellRect) -> CellRect {
        let s = self.spacing;
        if node.frame {
            let (mx, my) = s.margin;
            CellRect::new(
                cell.x + 1 + mx,
                cell.y + 1 + my,
                cell.width - 2 - 2 * mx,
                cell.height - 2 - 2 * my,
            )
        } else {
            let y = cell.y + node.own + s.gap.1;
            CellRect::new(cell.x, y, cell.width, cell.y + cell.height - y)
        }
    }

    /// `layout`: the labels cut to `cap` cells.
    fn run(&mut self, cap: i64) -> BlockText<'a> {
        for i in (0..self.nodes.len()).rev() {
            self.measure(i, cap);
        }
        let g = self.grid_of(&self.roots, self.columns);
        let (width, height) = g.size(self.spacing);
        let area = CellRect::new(0, 0, width, height);
        let mut stack: Vec<(usize, CellRect, Option<usize>)> = Vec::new();
        let push = |stack: &mut Vec<_>, cells: Vec<(usize, CellRect)>, parent: Option<usize>| {
            stack.extend(cells.into_iter().rev().map(|(n, cell)| (n, cell, parent)));
        };
        push(&mut stack, self.place(&self.roots, &g, &area), None);
        let mut boxes: Vec<TextBox<'a>> = Vec::with_capacity(self.nodes.len());
        while let Some((n, cell, parent)) = stack.pop() {
            let node = &self.nodes[n];
            let mut rect = cell;
            if !node.frame && node.grid.is_some() {
                rect.height = node.own;
            }
            let lines = if !node.frame {
                let room = cap.min(rect.width - 2 - 2 * self.spacing.pad.0);
                let cut = |l: &String| cut(l, room, self.mark, true);
                node.label.lines.iter().map(cut).collect()
            } else if node.label.width > 0 {
                let room = cap.min(rect.width - TITLE_FRAME);
                vec![cut(&node.label.lines.join(" "), room, self.mark, true)]
            } else {
                Vec::new()
            };
            let index = boxes.len();
            boxes.push(TextBox {
                block: node.block,
                frame: node.frame,
                parent,
                rect,
                lines,
            });
            if let Some(g) = &node.grid {
                let cells = self.place(&node.children, g, &self.child_area(node, &cell));
                push(
                    &mut stack,
                    cells,
                    if node.frame { Some(index) } else { parent },
                );
            }
        }
        BlockText {
            boxes,
            width,
            height,
        }
    }
}

/// `blockTextGrid`: the grid, its labels cut as little as `ascii.maxWidth` allows.
pub(super) fn text_grid<'a>(
    model: &'a BlockModel,
    ctx: &RenderContext<'_>,
    mark: &'a str,
) -> BlockText<'a> {
    let mut layout = Layout::new(model, ctx, mark);
    let full = layout.run(LABEL_CAP);
    let Some(max) = ctx.ascii.max_width.filter(|&max| full.width > max) else {
        return full;
    };
    let (mut lo, mut hi) = (MIN_LABEL, LABEL_CAP - 1);
    let mut best = None;
    while lo <= hi {
        let mid = (lo + hi) / 2;
        let t = layout.run(mid);
        if t.width <= max {
            best = Some(t);
            lo = mid + 1;
        } else {
            hi = mid - 1;
        }
    }
    best.unwrap_or_else(|| layout.run(MIN_LABEL))
}
