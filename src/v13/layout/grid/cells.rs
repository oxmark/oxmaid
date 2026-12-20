//! Ports `packages/layout-grid/src/cells.ts` (Mermaid 13.0.0): which cell each direct child of
//! one container takes (D879). Explicit cells are reserved first; then, in order, an item with
//! only a `row` takes the first free column of that row, one with only a `column` the first
//! free row of that column, and the rest fill cells row by row, `grid.columns` wide (or
//! `ceil(sqrt(n))` when it is 0). Siblings that name one cell stack in it.

use std::collections::HashMap;

use super::placements::GridPlacement;
use super::settings::{GridSettings, HAlign, VAlign};
use crate::v13::core::layout::js_number;
use crate::v13::core::layout::types::LayoutError;

/// `Item`: a direct child of a container, a node or a group already laid out.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Item<'a> {
    pub id: &'a str,
    pub width: f64,
    pub height: f64,
    pub placement: Option<GridPlacement>,
}

/// `Placed`: an item in a cell, with its horizontal alignment.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Placed<'a> {
    pub item: Item<'a>,
    pub horizontal_align: HAlign,
}

/// `Cell`: one occupied cell, its tracks and the items stacked in it, top to bottom.
#[derive(Clone, Debug)]
pub(crate) struct Cell<'a> {
    pub row: f64,
    pub column: f64,
    pub items: Vec<Placed<'a>>,
    pub vertical_align: VAlign,
}

/// A cell's key: its two tracks, as `${row}:${column}` names them (0 and -0 are one).
fn key(row: f64, column: f64) -> (u64, u64) {
    let bits = |v: f64| if v == 0.0 { 0 } else { v.to_bits() };
    (bits(row), bits(column))
}

/// `GRID_CELL_ALIGNMENT_CONFLICT`.
fn conflict(cell: &Cell<'_>, item: &Item<'_>, align: VAlign, container: &str) -> LayoutError {
    let names: Vec<String> = cell
        .items
        .iter()
        .map(|p| p.item.id)
        .chain(std::iter::once(item.id))
        .map(|id| format!("\"{id}\""))
        .collect();
    LayoutError::new(format!(
        "Conflicting vertical alignment in cell ({}, {}) of {container}: {} ask for \"{}\" and \"{}\".",
        js_number(cell.row),
        js_number(cell.column),
        names.join(", "),
        cell.vertical_align.as_str(),
        align.as_str()
    ))
}

struct Grid<'a> {
    cells: Vec<Cell<'a>>,
    at: HashMap<(u64, u64), usize>,
}

impl<'a> Grid<'a> {
    fn has(&self, row: f64, column: f64) -> bool {
        self.at.contains_key(&key(row, column))
    }

    fn take(
        &mut self,
        row: f64,
        column: f64,
        item: Item<'a>,
        s: &GridSettings,
        container: &str,
    ) -> Result<(), LayoutError> {
        let p = item.placement;
        let vertical_align = p.and_then(|p| p.vertical_align).unwrap_or(s.vertical_align);
        let placed = Placed {
            item,
            horizontal_align: p
                .and_then(|p| p.horizontal_align)
                .unwrap_or(s.horizontal_align),
        };
        match self.at.get(&key(row, column)) {
            None => {
                self.at.insert(key(row, column), self.cells.len());
                self.cells.push(Cell {
                    row,
                    column,
                    items: vec![placed],
                    vertical_align,
                });
            }
            Some(&i) => {
                let cell = &mut self.cells[i];
                if cell.vertical_align != vertical_align {
                    return Err(conflict(cell, &item, vertical_align, container));
                }
                cell.items.push(placed);
            }
        }
        Ok(())
    }
}

/// `firstFree`: the first `n >= from` for which `taken(n)` is false.
fn first_free(from: f64, taken: impl Fn(f64) -> bool) -> f64 {
    let mut n = from;
    while taken(n) {
        n += 1.0;
    }
    n
}

/// `assignCells`: the cells `items` take in a container named `container` (for the error),
/// sorted by row and then column.
pub(crate) fn assign_cells<'a>(
    items: &[Item<'a>],
    s: &GridSettings,
    container: &str,
) -> Result<Vec<Cell<'a>>, LayoutError> {
    let mut g = Grid {
        cells: Vec::new(),
        at: HashMap::new(),
    };
    for item in items {
        if let Some(GridPlacement {
            row: Some(r),
            column: Some(c),
            ..
        }) = item.placement
        {
            g.take(r, c, *item, s, container)?;
        }
    }
    let width = if s.columns > 0.0 {
        s.columns
    } else {
        (items.len() as f64).sqrt().ceil().max(1.0)
    };
    let mut next_column: HashMap<u64, f64> = HashMap::new();
    let mut next_row: HashMap<u64, f64> = HashMap::new();
    let mut next = 0.0;
    let bits = |v: f64| if v == 0.0 { 0 } else { v.to_bits() };
    for item in items {
        let p = item.placement.unwrap_or_default();
        match (p.row, p.column) {
            (Some(_), Some(_)) => {}
            (Some(row), None) => {
                let from = next_column.get(&bits(row)).copied().unwrap_or(1.0);
                let column = first_free(from, |c| g.has(row, c));
                next_column.insert(bits(row), column + 1.0);
                g.take(row, column, *item, s, container)?;
            }
            (None, Some(column)) => {
                let from = next_row.get(&bits(column)).copied().unwrap_or(1.0);
                let row = first_free(from, |r| g.has(r, column));
                next_row.insert(bits(column), row + 1.0);
                g.take(row, column, *item, s, container)?;
            }
            (None, None) => {
                next = first_free(next, |i| g.has((i / width).floor() + 1.0, i % width + 1.0));
                g.take(
                    (next / width).floor() + 1.0,
                    next % width + 1.0,
                    *item,
                    s,
                    container,
                )?;
                next += 1.0;
            }
        }
    }
    let mut cells = g.cells;
    cells.sort_by(|a, b| {
        a.row
            .partial_cmp(&b.row)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(
                a.column
                    .partial_cmp(&b.column)
                    .unwrap_or(std::cmp::Ordering::Equal),
            )
    });
    Ok(cells)
}
