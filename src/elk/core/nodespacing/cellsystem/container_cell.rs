//! `ContainerCell`: utilities shared by the container cells.

use super::cell::{CellId, CellKind, CellSystem};

impl CellSystem {
    /// `ContainerCell.minWidthOfCell(cell, respectContributionFlag)`.
    pub fn min_width_of_cell(&self, cell: Option<CellId>, respect_contribution_flag: bool) -> f64 {
        let Some(c) = cell else {
            return 0.0;
        };
        if respect_contribution_flag && !self[c].contributes_to_minimum_width {
            return 0.0;
        }
        if let CellKind::Atomic(x) = &self[c].kind {
            if x.minimum_content_area_size.x == 0.0 {
                return 0.0;
            }
        }
        self.minimum_width(c)
    }

    /// `ContainerCell.minHeightOfCell(cell, respectContributionFlag)`.
    pub fn min_height_of_cell(&self, cell: Option<CellId>, respect_contribution_flag: bool) -> f64 {
        let Some(c) = cell else {
            return 0.0;
        };
        if respect_contribution_flag && !self[c].contributes_to_minimum_height {
            return 0.0;
        }
        if let CellKind::Atomic(x) = &self[c].kind {
            if x.minimum_content_area_size.y == 0.0 {
                return 0.0;
            }
        }
        self.minimum_height(c)
    }

    /// `ContainerCell.applyHorizontalLayout(cell, x, width)`.
    pub fn apply_horizontal_layout(&mut self, cell: Option<CellId>, x: f64, width: f64) {
        if let Some(c) = cell {
            let r = &mut self[c].cell_rectangle;
            r.x = x;
            r.width = width;
        }
    }

    /// `ContainerCell.applyVerticalLayout(cell, y, height)`.
    pub fn apply_vertical_layout(&mut self, cell: Option<CellId>, y: f64, height: f64) {
        if let Some(c) = cell {
            let r = &mut self[c].cell_rectangle;
            r.y = y;
            r.height = height;
        }
    }
}
