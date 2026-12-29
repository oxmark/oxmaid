//! The text canvas: `packages/core/src/ascii/canvas.ts`, without the styled spans.

use std::cell::Cell;
use std::rc::Rc;

use super::glyphs::junction;
use crate::v13::core::pipeline::limit_error;
use crate::Result;

/// The right half of a wide grapheme.
const CONTINUATION: u32 = u32::MAX;
/// Entries from here on index the canvas's graphemes of several characters.
const INTERNED: u32 = 0x11_0000;
const BLANK: u32 = ' ' as u32;

/// The most cells of the drawings Mermaid sets no limit for: twice its longest output.
const MAX_CELLS: usize = 8_000_000;

/// `checkCellWork`: refuses text output that takes more cells or route steps than `max`.
pub(crate) fn check_cell_work(work: f64, max: usize) -> Result<()> {
    if work > max as f64 {
        return Err(work_error(work, max));
    }
    Ok(())
}

fn work_error(work: f64, max: usize) -> crate::Error {
    limit_error(format!(
        "Text rendering needs {work} cells or route steps, over the work limit of {max}."
    ))
}

/// `CellBudget`: the cells that the canvases of one drawing may take together.
#[derive(Debug, Clone)]
pub(crate) struct CellBudget {
    max: usize,
    used: Rc<Cell<usize>>,
}

impl CellBudget {
    pub(crate) fn new(max: usize) -> CellBudget {
        CellBudget {
            max,
            used: Rc::new(Cell::new(0)),
        }
    }

    /// Takes `cells`, or refuses.
    pub(crate) fn reserve(&self, cells: usize) -> Result<()> {
        let next = self.used.get().saturating_add(cells);
        check_cell_work(next as f64, self.max)?;
        self.used.set(next);
        Ok(())
    }
}

/// Rows and columns of cells, which grow on write. A canvas over its limit takes no more
/// writes, and [`Canvas::text`] returns the error.
pub(crate) struct Canvas {
    rows: Vec<Vec<u32>>,
    graphemes: Vec<Box<str>>,
    width: usize,
    budget: CellBudget,
    error: Option<crate::Error>,
    /// Added to every position.
    origin: (i64, i64),
}

impl Canvas {
    pub(crate) fn new() -> Canvas {
        Canvas::with_max(MAX_CELLS)
    }

    /// A canvas of at most `max` cells.
    pub(crate) fn with_max(max: usize) -> Canvas {
        Canvas::with_budget(&CellBudget::new(max))
    }

    /// A canvas that shares `budget` with others.
    pub(crate) fn with_budget(budget: &CellBudget) -> Canvas {
        Canvas {
            rows: Vec::new(),
            graphemes: Vec::new(),
            width: 0,
            budget: budget.clone(),
            error: None,
            origin: (0, 0),
        }
    }

    /// Moves every position given from now on by (dx, dy): a drawing that starts left of or
    /// above the origin would lose what lies there.
    pub(crate) fn shift(&mut self, dx: i64, dy: i64) {
        self.origin = (dx, dy);
    }

    /// The first column and row there are.
    pub(crate) fn first(&self) -> (i64, i64) {
        (-self.origin.0, -self.origin.1)
    }

    pub(crate) fn columns(&self) -> i64 {
        self.width as i64
    }

    pub(crate) fn rows(&self) -> i64 {
        self.rows.len() as i64
    }

    fn cell(&self, x: i64, y: i64) -> Option<u32> {
        let row = self.rows.get(usize::try_from(y + self.origin.1).ok()?)?;
        row.get(usize::try_from(x + self.origin.0).ok()?).copied()
    }

    /// The character at a cell: a space when empty or outside, `'\0'` in the right half of a
    /// wide one and U+FFFF for a grapheme of several characters.
    pub(crate) fn get(&self, x: i64, y: i64) -> char {
        match self.cell(x, y) {
            None => ' ',
            Some(CONTINUATION) => '\0',
            Some(c) => char::from_u32(c).unwrap_or('\u{ffff}'),
        }
    }

    /// Writes one grapheme `width` cells wide. A wide grapheme partly overwritten is blanked.
    /// Cells left of or above the origin are dropped.
    pub(crate) fn set_str(&mut self, x: i64, y: i64, grapheme: &str, width: i64) {
        let mut chars = grapheme.chars();
        let code = match (chars.next(), chars.next()) {
            (Some(c), None) => u32::from(c),
            _ => {
                if x + self.origin.0 < 0 || y + self.origin.1 < 0 || self.error.is_some() {
                    return;
                }
                self.graphemes.push(grapheme.into());
                INTERNED + (self.graphemes.len() - 1) as u32
            }
        };
        self.put(x, y, code, width);
    }

    /// Writes one character, one cell wide.
    pub(crate) fn set(&mut self, x: i64, y: i64, c: char) {
        self.put(x, y, u32::from(c), 1);
    }

    fn put(&mut self, x: i64, y: i64, code: u32, width: i64) {
        let (x, y) = (x + self.origin.0, y + self.origin.1);
        let (Ok(x), Ok(y)) = (usize::try_from(x), usize::try_from(y)) else {
            return;
        };
        let end = x.saturating_add(width.max(1) as usize);
        if self.error.is_some() || !self.grow(end, y.saturating_add(1)) {
            return;
        }
        let row = &mut self.rows[y];
        let mut head = x;
        while head > 0 && row[head] == CONTINUATION {
            head -= 1;
        }
        row[head..x].fill(BLANK);
        row[x] = code;
        row[x + 1..end].fill(CONTINUATION);
        for cell in row[end..].iter_mut() {
            if *cell != CONTINUATION {
                break;
            }
            *cell = BLANK;
        }
    }

    /// Erases a cell.
    pub(crate) fn clear(&mut self, x: i64, y: i64) {
        self.set(x, y, ' ');
    }

    /// Draws a line glyph, merged with the one already there (`junction`).
    pub(crate) fn draw(&mut self, x: i64, y: i64, glyph: char) {
        self.set(x, y, junction(self.get(x, y), glyph));
    }

    /// Grows the canvas to hold cell (x, y). Whether it may: a loop over a box asks first, as a
    /// box from the source can be far larger than any drawing.
    pub(crate) fn holds(&mut self, x: i64, y: i64) -> bool {
        let end = |v: i64| usize::try_from(v.saturating_add(1)).unwrap_or(0);
        self.error.is_none() && self.grow(end(x + self.origin.0), end(y + self.origin.1))
    }

    fn grow(&mut self, columns: usize, rows: usize) -> bool {
        if columns <= self.width && rows <= self.rows.len() {
            return true;
        }
        // Even an empty row counts.
        let width = columns.max(self.width);
        let cells = width.max(1).saturating_mul(rows.max(self.rows.len()));
        let had = self.width.max(1) * self.rows.len();
        if let Err(e) = self.budget.reserve(cells - had) {
            self.error = Some(e);
            return false;
        }
        if width > self.width {
            for row in &mut self.rows {
                row.resize(width, BLANK);
            }
            self.width = width;
        }
        while self.rows.len() < rows {
            self.rows.push(vec![BLANK; self.width]);
        }
        true
    }

    /// The rows, trailing spaces trimmed from each; the limit's error for a drawing over it.
    pub(crate) fn lines(&self) -> Result<Vec<String>> {
        if let Some(e) = &self.error {
            return Err(e.clone());
        }
        Ok(self
            .rows
            .iter()
            .map(|row| {
                let end = row
                    .iter()
                    .rposition(|&c| c != BLANK && c != CONTINUATION)
                    .map_or(0, |i| i + 1);
                let mut line = String::with_capacity(end);
                for &c in &row[..end] {
                    if c == CONTINUATION {
                        continue;
                    }
                    match char::from_u32(c) {
                        Some(c) => line.push(c),
                        None => line.push_str(&self.graphemes[(c - INTERNED) as usize]),
                    }
                }
                line
            })
            .collect())
    }

    /// `toString`: the rows joined with `\n`.
    pub(crate) fn text(&self) -> Result<String> {
        Ok(self.lines()?.join("\n"))
    }
}
