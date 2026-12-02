//! `Cell`: the common part of all cells, and the cell arena.

use super::atomic_cell::AtomicCell;
use super::grid_container_cell::GridContainerCell;
use super::label_cell::LabelCell;
use super::strip_container_cell::StripContainerCell;
use crate::elk::math::{ElkRectangle, Spacing};

/// A cell in a [`CellSystem`].
pub(crate) type CellId = usize;

/// The concrete cell class.
#[derive(Clone, Debug)]
pub(crate) enum CellKind {
    Atomic(AtomicCell),
    Label(LabelCell),
    Grid(GridContainerCell),
    Strip(StripContainerCell),
}

/// `Cell`: a padding, a cell rectangle and size contribution flags.
#[derive(Clone, Debug)]
pub(crate) struct Cell {
    pub padding: Spacing,
    pub cell_rectangle: ElkRectangle,
    pub contributes_to_minimum_width: bool,
    pub contributes_to_minimum_height: bool,
    pub kind: CellKind,
}

/// All cells of a node's cell system.
#[derive(Clone, Debug, Default)]
pub(crate) struct CellSystem {
    pub cells: Vec<Cell>,
}

impl std::ops::Index<CellId> for CellSystem {
    type Output = Cell;
    fn index(&self, i: CellId) -> &Cell {
        &self.cells[i]
    }
}

impl std::ops::IndexMut<CellId> for CellSystem {
    fn index_mut(&mut self, i: CellId) -> &mut Cell {
        &mut self.cells[i]
    }
}

impl CellSystem {
    /// Adds a new cell of the given kind.
    pub fn add(&mut self, kind: CellKind) -> CellId {
        self.cells.push(Cell {
            padding: Spacing::default(),
            cell_rectangle: ElkRectangle::default(),
            contributes_to_minimum_width: false,
            contributes_to_minimum_height: false,
            kind,
        });
        self.cells.len() - 1
    }

    /// `Cell.getMinimumWidth()`.
    pub fn minimum_width(&self, c: CellId) -> f64 {
        let cell = &self[c];
        match &cell.kind {
            CellKind::Atomic(x) => {
                x.minimum_content_area_size.x + cell.padding.left + cell.padding.right
            }
            CellKind::Label(x) => {
                x.minimum_content_area_size.x + cell.padding.left + cell.padding.right
            }
            CellKind::Grid(_) => self.grid_minimum_width(c),
            CellKind::Strip(_) => self.strip_minimum_width(c),
        }
    }

    /// `Cell.getMinimumHeight()`.
    pub fn minimum_height(&self, c: CellId) -> f64 {
        let cell = &self[c];
        match &cell.kind {
            CellKind::Atomic(x) => {
                x.minimum_content_area_size.y + cell.padding.top + cell.padding.bottom
            }
            CellKind::Label(x) => {
                x.minimum_content_area_size.y + cell.padding.top + cell.padding.bottom
            }
            CellKind::Grid(_) => self.grid_minimum_height(c),
            CellKind::Strip(_) => self.strip_minimum_height(c),
        }
    }

    /// The atomic cell `c`.
    pub fn atomic(&self, c: CellId) -> &AtomicCell {
        match &self[c].kind {
            CellKind::Atomic(x) => x,
            _ => panic!("not an atomic cell"),
        }
    }

    /// The atomic cell `c`, mutably.
    pub fn atomic_mut(&mut self, c: CellId) -> &mut AtomicCell {
        match &mut self[c].kind {
            CellKind::Atomic(x) => x,
            _ => panic!("not an atomic cell"),
        }
    }

    /// The label cell `c`.
    pub fn label(&self, c: CellId) -> &LabelCell {
        match &self[c].kind {
            CellKind::Label(x) => x,
            _ => panic!("not a label cell"),
        }
    }

    /// The label cell `c`, mutably.
    pub fn label_mut(&mut self, c: CellId) -> &mut LabelCell {
        match &mut self[c].kind {
            CellKind::Label(x) => x,
            _ => panic!("not a label cell"),
        }
    }

    /// The grid container cell `c`.
    pub fn grid(&self, c: CellId) -> &GridContainerCell {
        match &self[c].kind {
            CellKind::Grid(x) => x,
            _ => panic!("not a grid container cell"),
        }
    }

    /// The grid container cell `c`, mutably.
    pub fn grid_mut(&mut self, c: CellId) -> &mut GridContainerCell {
        match &mut self[c].kind {
            CellKind::Grid(x) => x,
            _ => panic!("not a grid container cell"),
        }
    }

    /// The strip container cell `c`.
    pub fn strip(&self, c: CellId) -> &StripContainerCell {
        match &self[c].kind {
            CellKind::Strip(x) => x,
            _ => panic!("not a strip container cell"),
        }
    }

    /// The strip container cell `c`, mutably.
    pub fn strip_mut(&mut self, c: CellId) -> &mut StripContainerCell {
        match &mut self[c].kind {
            CellKind::Strip(x) => x,
            _ => panic!("not a strip container cell"),
        }
    }

    /// `ContainerCell.layoutChildrenHorizontally()` (no-op for other cells).
    pub fn layout_children_horizontally(&mut self, c: CellId) {
        match self[c].kind {
            CellKind::Grid(_) => self.grid_layout_children_horizontally(c),
            CellKind::Strip(_) => self.strip_layout_children_horizontally(c),
            _ => {}
        }
    }

    /// `ContainerCell.layoutChildrenVertically()` (no-op for other cells).
    pub fn layout_children_vertically(&mut self, c: CellId) {
        match self[c].kind {
            CellKind::Grid(_) => self.grid_layout_children_vertically(c),
            CellKind::Strip(_) => self.strip_layout_children_vertically(c),
            _ => {}
        }
    }

    /// `instanceof ContainerCell`.
    pub fn is_container(&self, c: CellId) -> bool {
        matches!(self[c].kind, CellKind::Grid(_) | CellKind::Strip(_))
    }
}
