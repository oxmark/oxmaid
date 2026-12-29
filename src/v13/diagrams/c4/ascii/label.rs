//! The relations' labels in cells (`placeLabel` and `relationLabel` of `src/ascii/draw.ts`):
//! near the middle of the line, wrapped or cut until one fits.

use super::grid::{BlockCounts, CellSet};
use super::text::{cut, lines_of, wrapped};
use super::{Line, Pen};
use crate::v13::core::ascii::{cell_width, draw_text, Cell, CellRect};
use crate::v13::core::svg::style::is_js_space;
use crate::v13::shared::ascii::{dir_of, widest};

/// `LABEL_ALONG`: how far from the middle of its line a label may go, along it.
const LABEL_ALONG: usize = 12;
/// `LABEL_BESIDE`: and beside it.
const LABEL_BESIDE: i64 = 2;
/// `LABEL_LEAST`: the narrowest a label is cut to.
const LABEL_LEAST: i64 = 6;

/// `straightCells`: the cells inside the line's straight runs.
fn straight_cells(cells: &[Cell]) -> CellSet {
    let mut out = CellSet::default();
    for c in cells.windows(3) {
        if dir_of(c[0], c[1]) == dir_of(c[1], c[2]) {
            out.add(c[1].x, c[1].y);
        }
    }
    out
}

/// `blocksAt`: the first cells of the `w` × `h` blocks `gap` cells from the cell (0, 0), the
/// most central first.
fn blocks_at(w: i64, h: i64, gap: i64) -> Vec<Cell> {
    let mut out = Vec::new();
    for y in 1 - h - gap..=gap {
        for x in 1 - w - gap..=gap {
            let dx = x.max(1 - x - w).max(0);
            let dy = y.max(1 - y - h).max(0);
            if dx.max(dy) == gap {
                out.push(Cell::new(x, y));
            }
        }
    }
    let (cx, cy) = (-(w / 2), -((h - 1) / 2));
    out.sort_unstable_by_key(|p| ((p.x - cx).abs() + (p.y - cy).abs(), p.y, p.x));
    out
}

/// `labelWidths`: the widths to try, from `natural` down to `least`.
fn label_widths(natural: i64, least: i64) -> Vec<i64> {
    let mut out = vec![natural];
    let mut w = natural;
    while w > least {
        w = (w - 1).min(w * 5 / 6).max(least);
        out.push(w);
    }
    out
}

/// Where a label goes.
struct Spot {
    at: Cell,
    lines: Vec<String>,
}

type Marked<'a> = &'a dyn Fn(i64, i64) -> bool;

/// `clearance`: whether a block of `w` × `h` cells covers nothing marked from a tier on.
struct Clearance<'a> {
    marked: [Marked<'a>; 3],
    counts: [Option<BlockCounts>; 3],
    region: CellRect,
    w: i64,
    h: i64,
}

impl<'a> Clearance<'a> {
    fn new(near: &[Cell], w: i64, h: i64, marked: [Marked<'a>; 3]) -> Clearance<'a> {
        let span = |of: fn(&Cell) -> i64, size: i64| {
            let least = near.iter().map(of).min().unwrap_or(0);
            let most = near.iter().map(of).max().unwrap_or(0);
            let from = (least - size + 1 - LABEL_BESIDE).max(0);
            (from, (most + LABEL_BESIDE + size - from).max(0))
        };
        let (x, width) = span(|c| c.x, w);
        let (y, height) = span(|c| c.y, h);
        Clearance {
            marked,
            counts: [None, None, None],
            region: CellRect::new(x, y, width, height),
            w,
            h,
        }
    }

    fn clear(&mut self, at: Cell, tier: usize) -> bool {
        at.x >= 0
            && at.y >= 0
            && (tier..self.marked.len()).rev().all(|t| {
                let marked = self.marked[t];
                let region = self.region;
                let counts = self.counts[t].get_or_insert_with(|| BlockCounts::new(region, marked));
                counts.count(at.x, at.y, self.w, self.h) == 0
            })
    }
}

/// `placeLabel`.
fn place_label(pen: &mut Pen, cells: &[Cell], others: &CellSet, text: Vec<String>) -> Spot {
    let own = straight_cells(cells);
    let mid = (cells.len() - 1) / 2;
    let mut near = vec![cells[mid]];
    for k in 1..=LABEL_ALONG {
        near.extend(mid.checked_sub(k).map(|i| cells[i]));
        near.extend(cells.get(mid + k));
    }
    let natural = widest(&text);
    let words = text.iter().flat_map(|t| t.split(is_js_space));
    let word = words.map(cell_width).max().unwrap_or(0);
    let (whole, least) = if pen.wrap {
        (label_widths(natural, LABEL_LEAST.max(word)), word)
    } else {
        (vec![natural], natural)
    };
    let cut_words = if least > LABEL_LEAST {
        label_widths(least - 1, LABEL_LEAST)
    } else {
        Vec::new()
    };
    let all = [&whole[..], &cut_words[..]].concat();

    let budget = &mut pen.budget;
    let (wrap, ellipsis) = (pen.wrap, pen.ellipsis);
    let (frames, blocks) = (&pen.frame_cells, &pen.label_blocks);
    let on_lines = |x: i64, y: i64| others.has(x, y) && !own.has(x, y);
    let on_frames = |x: i64, y: i64| frames.has(x, y);
    let on_blocks = |x: i64, y: i64| blocks.has(x, y);
    let marked: [Marked<'_>; 3] = [&on_lines, &on_frames, &on_blocks];
    // First clear of everything, then over other lines, then over the frames too.
    let phases: [(&[i64], &[usize]); 3] = [(&whole, &[0, 1]), (&cut_words, &[0, 1]), (&all, &[2])];
    for (widths, tiers) in phases {
        for &width in widths {
            if budget.done() {
                break;
            }
            let lines = if width == natural {
                text.clone()
            } else if wrap {
                wrapped(&text, width, ellipsis)
            } else {
                text.iter()
                    .map(|t| cut(t, width, ellipsis, false))
                    .collect()
            };
            let (w, h) = (widest(&lines) + 2, lines.len() as i64);
            let mut clearance = Clearance::new(&near, w, h, marked);
            let places: Vec<Vec<Cell>> = (0..=LABEL_BESIDE).map(|g| blocks_at(w, h, g)).collect();
            for &tier in tiers {
                for place in &places {
                    for c in &near {
                        for p in place {
                            let at = Cell::new(c.x + p.x, c.y + p.y);
                            budget.charge(w * h);
                            if clearance.clear(at, tier) {
                                return Spot { at, lines };
                            }
                        }
                    }
                }
            }
        }
    }
    let m = cells[mid];
    let at = Cell::new(
        (m.x - (natural + 2) / 2).max(0),
        (m.y - (text.len() as i64 - 1) / 2).max(0),
    );
    Spot { at, lines: text }
}

/// `relationLabel`: a relation's label and `[techn]`, over what is drawn.
pub(super) fn relation_label(pen: &mut Pen, line: &Line<'_>, line_cells: &CellSet) {
    let mut text = lines_of(line.rel.label.as_ref());
    text.extend(lines_of(line.rel.techn.as_ref()));
    if text.is_empty() {
        return;
    }
    let Spot { at, lines } = place_label(pen, &line.cells, line_cells, text);
    let width = widest(&lines) + 2;
    for y in at.y..at.y + lines.len() as i64 {
        for x in at.x..at.x + width {
            pen.canvas.set(x, y, ' ');
            pen.label_blocks.add(x, y);
        }
    }
    for (y, t) in (at.y..).zip(&lines) {
        let x = at.x + 1 + (width - 2 - cell_width(t)).div_euclid(2);
        draw_text(&mut pen.canvas, x, y, t);
    }
}
