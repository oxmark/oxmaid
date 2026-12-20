//! Ports `packages/layout-grid/src/frame.ts` (Mermaid 13.0.0): one container's grid (D879).
//! Tracks are the occupied rows and columns only, in coordinate order; a column is as wide as
//! its widest stack, a row as tall as its tallest; the gap after a track is `rowGap` or
//! `columnGap`, or more where a labelled edge between neighbouring tracks needs the room. A
//! stack sits in its cell by its vertical alignment and each item in it by its horizontal one.

use std::collections::HashMap;

use super::cells::Cell;
use super::settings::GridSettings;
use crate::v13::core::layout::types::{Point, Size};
use crate::v13::core::svg::escape::js_max;

/// Room a label needs along its edge beyond its own length: v12's 12 at each end, and 2.
const LABEL_ROOM: f64 = 12.0 + 12.0 + 2.0;

/// `LabelledEdge`: a labelled edge between two direct children of the container.
#[derive(Clone, Copy, Debug)]
pub(crate) struct LabelledEdge<'a> {
    pub source: &'a str,
    pub target: &'a str,
    pub label: Size,
}

/// `Insets`: where a container's content starts inside it, and its least width.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Insets {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
    /// The least width, for a title wider than the content.
    pub min_width: f64,
}

/// `Frame`: a container's size and each child's centre from its top left.
#[derive(Clone, Debug, Default)]
pub(crate) struct Frame<'a> {
    pub width: f64,
    pub height: f64,
    /// In the cells' order, each stack top to bottom.
    pub centres: Vec<(&'a str, Point)>,
}

/// A track's key (0 and -0 are one).
fn bits(v: f64) -> u64 {
    if v == 0.0 {
        0
    } else {
        v.to_bits()
    }
}

/// Tracks in coordinate order, each with its size and its start (with `gap` between them).
struct Tracks {
    /// `(track, size)`, sorted by track.
    list: Vec<(f64, f64)>,
    index: HashMap<u64, usize>,
}

impl Tracks {
    fn new(cells: &[Cell<'_>], row: bool, sizes: &[f64]) -> Tracks {
        let mut list: Vec<(f64, f64)> = Vec::new();
        let mut index: HashMap<u64, usize> = HashMap::new();
        for (c, &size) in cells.iter().zip(sizes) {
            let t = if row { c.row } else { c.column };
            match index.get(&bits(t)) {
                Some(&i) => list[i].1 = js_max(list[i].1, size),
                None => {
                    index.insert(bits(t), list.len());
                    list.push((t, js_max(0.0, size)));
                }
            }
        }
        list.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        let index = list
            .iter()
            .enumerate()
            .map(|(i, (t, _))| (bits(*t), i))
            .collect();
        Tracks { list, index }
    }

    fn at(&self, t: f64) -> usize {
        self.index[&bits(t)]
    }

    /// `fitsAcross`: whether a label `cross` wide, centred on `track`, stays off every other
    /// track. The tracks are in order and apart, so only the neighbours can be in the way.
    fn fits_across(&self, track: f64, cross: f64, starts: &[f64]) -> bool {
        let k = self.at(track);
        let mid = starts[k] + self.list[k].1 / 2.0;
        let off = |i: usize| {
            mid + cross / 2.0 <= starts[i] || mid - cross / 2.0 >= starts[i] + self.list[i].1
        };
        // Tracks are in order and their spans do not overlap (each starts where the one before
        // ends, or later), so the tracks beside `track` are the nearest: if the label clears
        // them it clears every other.
        (k == 0 || off(k - 1)) && (k + 1 >= self.list.len() || off(k + 1))
    }

    /// The tracks' starts from 0 with `gap` after each, as `fitsAcross` lays them.
    fn starts(&self, gap: f64) -> Vec<f64> {
        let mut at = 0.0;
        self.list
            .iter()
            .map(|(_, size)| {
                let s = at;
                at += size + gap;
                s
            })
            .collect()
    }
}

/// `labelGaps`: the gap after each track that a labelled edge between it and the next track
/// widens, by the track's index.
fn label_gaps(
    cells: &[Cell<'_>],
    edges: &[LabelledEdge<'_>],
    rows: &Tracks,
    columns: &Tracks,
    s: &GridSettings,
) -> (Vec<f64>, Vec<f64>) {
    let mut at: HashMap<&str, usize> = HashMap::new();
    for (i, c) in cells.iter().enumerate() {
        for p in &c.items {
            at.insert(p.item.id, i);
        }
    }
    let mut row = vec![0.0; rows.list.len()];
    let mut column = vec![0.0; columns.list.len()];
    let row_starts = rows.starts(s.row_gap);
    let column_starts = columns.starts(s.column_gap);
    let neighbours = |t: &Tracks, a: f64, b: f64| t.at(js_max(a, b)) == t.at(a.min(b)) + 1;
    for e in edges {
        let (Some(&a), Some(&b)) = (at.get(e.source), at.get(e.target)) else {
            continue;
        };
        let (a, b) = (&cells[a], &cells[b]);
        let across = a.row == b.row && neighbours(columns, a.column, b.column);
        let down = !across && a.column == b.column && neighbours(rows, a.row, b.row);
        if across && rows.fits_across(a.row, e.label.height, &row_starts) {
            let k = columns.at(a.column.min(b.column));
            column[k] = js_max(column[k], e.label.width + LABEL_ROOM);
        }
        if down && columns.fits_across(a.column, e.label.width, &column_starts) {
            let k = rows.at(a.row.min(b.row));
            row[k] = js_max(row[k], e.label.height + LABEL_ROOM);
        }
    }
    (row, column)
}

/// `origins`: each track's start, from 0, with the gap after each but the last; and the end.
fn origins(t: &Tracks, gap: impl Fn(usize) -> f64) -> (Vec<f64>, f64) {
    let mut out = Vec::with_capacity(t.list.len());
    let mut at = 0.0;
    for (k, (_, size)) in t.list.iter().enumerate() {
        if k > 0 {
            at += gap(k - 1);
        }
        out.push(at);
        at += size;
    }
    (out, at)
}

/// `layoutFrame`: lays the cells of one container out inside `insets`.
pub(crate) fn layout_frame<'a>(
    cells: &[Cell<'a>],
    edges: &[LabelledEdge<'_>],
    insets: &Insets,
    s: &GridSettings,
) -> Frame<'a> {
    let stack_widths: Vec<f64> = cells
        .iter()
        .map(|c| c.items.iter().fold(0.0, |w, p| js_max(w, p.item.width)))
        .collect();
    let stack_heights: Vec<f64> = cells
        .iter()
        .map(|c| {
            c.items.iter().fold(0.0, |sum, p| sum + p.item.height)
                + s.cell_gap * (c.items.len() as f64 - 1.0)
        })
        .collect();
    let columns = Tracks::new(cells, false, &stack_widths);
    let rows = Tracks::new(cells, true, &stack_heights);
    let (row_gaps, column_gaps) = label_gaps(cells, edges, &rows, &columns, s);
    let (column_at, content_width) = origins(&columns, |k| js_max(s.column_gap, column_gaps[k]));
    let (row_at, content_height) = origins(&rows, |k| js_max(s.row_gap, row_gaps[k]));
    let width = js_max(content_width + insets.left + insets.right, insets.min_width);
    // A title wider than the content centres the content between the insets.
    let left = insets.left + (width - insets.left - insets.right - content_width) / 2.0;
    let mut centres = Vec::new();
    for (i, cell) in cells.iter().enumerate() {
        let ck = columns.at(cell.column);
        let rk = rows.at(cell.row);
        let x0 = left + column_at[ck];
        let w = columns.list[ck].1;
        let mut y = insets.top
            + row_at[rk]
            + (rows.list[rk].1 - stack_heights[i]) * cell.vertical_align.factor();
        for p in &cell.items {
            let item = &p.item;
            centres.push((
                item.id,
                Point {
                    x: x0 + (w - item.width) * p.horizontal_align.factor() + item.width / 2.0,
                    y: y + item.height / 2.0,
                },
            ));
            y += item.height + s.cell_gap;
        }
    }
    Frame {
        width,
        height: content_height + insets.top + insets.bottom,
        centres,
    }
}
