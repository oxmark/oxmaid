//! `GridContainerCell`: a 3x3 grid of cells, used for inside node labels.

use super::cell::{CellId, CellKind, CellSystem};
use super::ContainerArea;
use crate::elk::math::{ElkRectangle, KVector};

const ROWS: usize = 3;
const COLUMNS: usize = ROWS;

/// `GridContainerCell`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct GridContainerCell {
    pub gap: f64,
    pub tabular: bool,
    pub symmetrical: bool,
    /// The cells, by row and column.
    pub cells: [[Option<CellId>; COLUMNS]; ROWS],
    pub center_cell_minimum_size: Option<KVector>,
    pub only_center_cell_contributes_to_minimum_size: bool,
    pub center_cell_rect: ElkRectangle,
}

impl CellSystem {
    /// `new GridContainerCell(tabular, symmetrical, gap)`.
    pub fn new_grid_container_cell(
        &mut self,
        tabular: bool,
        symmetrical: bool,
        gap: f64,
    ) -> CellId {
        self.add(CellKind::Grid(GridContainerCell {
            gap,
            tabular,
            symmetrical,
            cells: [[None; COLUMNS]; ROWS],
            center_cell_minimum_size: None,
            only_center_cell_contributes_to_minimum_size: false,
            center_cell_rect: ElkRectangle::default(),
        }))
    }

    /// `GridContainerCell.getCell(row, col)`.
    pub fn grid_get_cell(
        &self,
        c: CellId,
        row: ContainerArea,
        col: ContainerArea,
    ) -> Option<CellId> {
        self.grid(c).cells[row as usize][col as usize]
    }

    /// `GridContainerCell.setCell(row, col, cell)`.
    pub fn grid_set_cell(
        &mut self,
        c: CellId,
        row: ContainerArea,
        col: ContainerArea,
        cell: CellId,
    ) {
        self.grid_mut(c).cells[row as usize][col as usize] = Some(cell);
    }

    /// `GridContainerCell.getMinimumWidth()`.
    pub(super) fn grid_minimum_width(&self, c: CellId) -> f64 {
        let g = self.grid(c);
        let mut width = 0.0;

        if g.only_center_cell_contributes_to_minimum_size {
            if let Some(min) = g.center_cell_minimum_size {
                width = min.x;
            } else if let Some(center) = g.cells[1][1] {
                width = self.minimum_width(center);
            }
        } else if g.tabular {
            width = self.grid_sum_with_gaps(c, self.grid_min_column_widths(c, None, true));
        } else {
            for area in ContainerArea::VALUES {
                width = f64::max(
                    width,
                    self.grid_sum_with_gaps(c, self.grid_min_column_widths(c, Some(area), true)),
                );
            }
        }

        let padding = self[c].padding;
        if width > 0.0 {
            width + padding.left + padding.right
        } else {
            0.0
        }
    }

    /// `GridContainerCell.getMinimumHeight()`.
    pub(super) fn grid_minimum_height(&self, c: CellId) -> f64 {
        let g = self.grid(c);
        let mut height = 0.0;

        if g.only_center_cell_contributes_to_minimum_size {
            if let Some(min) = g.center_cell_minimum_size {
                height = min.y;
            } else if let Some(center) = g.cells[1][1] {
                height = self.minimum_height(center);
            }
        } else {
            height = self.grid_sum_with_gaps(c, self.grid_min_row_heights(c, true));
        }

        let padding = self[c].padding;
        if height > 0.0 {
            height + padding.top + padding.bottom
        } else {
            0.0
        }
    }

    /// `GridContainerCell.layoutChildrenHorizontally()`.
    pub(super) fn grid_layout_children_horizontally(&mut self, c: CellId) {
        if self.grid(c).tabular {
            let col_widths = self.grid_min_column_widths(c, None, false);
            for row in ContainerArea::VALUES {
                self.grid_apply_widths_to_row(c, row, col_widths);
            }
        } else {
            for row in ContainerArea::VALUES {
                let col_widths = self.grid_min_column_widths(c, Some(row), false);
                self.grid_apply_widths_to_row(c, row, col_widths);
            }
        }
    }

    /// `GridContainerCell.layoutChildrenVertically()`.
    pub(super) fn grid_layout_children_vertically(&mut self, c: CellId) {
        let cell_rectangle = self[c].cell_rectangle;
        let cell_padding = self[c].padding;
        let gap = self.grid(c).gap;
        let mut row_heights = self.grid_min_row_heights(c, false);

        // Top row is top-aligned with our content area, bottom row is bottom-aligned
        self.grid_apply_height_to_row(
            c,
            ContainerArea::Begin,
            cell_rectangle.y + cell_padding.top,
            &row_heights,
        );
        self.grid_apply_height_to_row(
            c,
            ContainerArea::End,
            cell_rectangle.y + cell_rectangle.height - cell_padding.bottom - row_heights[2],
            &row_heights,
        );

        // Size of the content area and size of the available space in the content area
        let mut free_content_area_height =
            cell_rectangle.height - cell_padding.top - cell_padding.bottom;
        if row_heights[0] > 0.0 {
            row_heights[0] += gap;
            free_content_area_height -= row_heights[0];
        }
        if row_heights[2] > 0.0 {
            row_heights[2] += gap;
            free_content_area_height -= row_heights[2];
        }

        // Compute the center cell rectangle
        {
            let g = self.grid_mut(c);
            g.center_cell_rect.height = f64::max(0.0, free_content_area_height);
            g.center_cell_rect.y = cell_rectangle.y
                + cell_padding.top
                + (g.center_cell_rect.height - free_content_area_height) / 2.0;
        }

        // If the available space is larger than the current size of the center cell, enlarge that thing
        row_heights[1] = f64::max(row_heights[1], free_content_area_height);

        // Place the center cell, possibly enlarging it in the process
        self.grid_apply_height_to_row(
            c,
            ContainerArea::Center,
            cell_rectangle.y + cell_padding.top + row_heights[0]
                - (row_heights[1] - free_content_area_height) / 2.0,
            &row_heights,
        );
    }

    fn grid_min_column_widths(
        &self,
        c: CellId,
        row: Option<ContainerArea>,
        respect_contribution_flag: bool,
    ) -> [f64; 3] {
        let mut col_widths = [
            self.grid_min_width_of_column(c, ContainerArea::Begin, row, respect_contribution_flag),
            self.grid_min_width_of_column(c, ContainerArea::Center, row, respect_contribution_flag),
            self.grid_min_width_of_column(c, ContainerArea::End, row, respect_contribution_flag),
        ];

        if self.grid(c).symmetrical {
            col_widths[0] = f64::max(col_widths[0], col_widths[2]);
            col_widths[2] = col_widths[0];
        }

        col_widths
    }

    fn grid_min_width_of_column(
        &self,
        c: CellId,
        column: ContainerArea,
        row: Option<ContainerArea>,
        respect_contribution_flag: bool,
    ) -> f64 {
        let g = self.grid(c);
        let mut max_min_width: f64 = 0.0;

        match row {
            None => {
                for row_index in 0..ROWS {
                    max_min_width = f64::max(
                        max_min_width,
                        self.min_width_of_cell(
                            g.cells[row_index][column as usize],
                            respect_contribution_flag,
                        ),
                    );
                }
            }
            Some(row) => {
                max_min_width = self.min_width_of_cell(
                    g.cells[row as usize][column as usize],
                    respect_contribution_flag,
                );
            }
        }

        // If this is the center column, we might have an explicit minimal width for that
        if column == ContainerArea::Center {
            if let Some(min) = g.center_cell_minimum_size {
                max_min_width = f64::max(max_min_width, min.x);
            }
        }

        max_min_width
    }

    fn grid_min_row_heights(&self, c: CellId, respect_contribution_flag: bool) -> [f64; 3] {
        let mut row_heights = [
            self.grid_min_height_of_row(c, ContainerArea::Begin, respect_contribution_flag),
            self.grid_min_height_of_row(c, ContainerArea::Center, respect_contribution_flag),
            self.grid_min_height_of_row(c, ContainerArea::End, respect_contribution_flag),
        ];

        if self.grid(c).symmetrical {
            row_heights[0] = f64::max(row_heights[0], row_heights[2]);
            row_heights[2] = row_heights[0];
        }

        row_heights
    }

    fn grid_min_height_of_row(
        &self,
        c: CellId,
        row: ContainerArea,
        respect_contribution_flag: bool,
    ) -> f64 {
        let g = self.grid(c);
        let mut max_min_height: f64 = 0.0;

        for column in 0..COLUMNS {
            max_min_height = f64::max(
                max_min_height,
                self.min_height_of_cell(g.cells[row as usize][column], respect_contribution_flag),
            );
        }

        // If this is the center row, we might have an explicit minimal height for that
        if row == ContainerArea::Center {
            if let Some(min) = g.center_cell_minimum_size {
                max_min_height = f64::max(max_min_height, min.y);
            }
        }

        max_min_height
    }

    fn grid_sum_with_gaps(&self, c: CellId, values: [f64; 3]) -> f64 {
        let mut sum = 0.0;
        let mut active_components = 0;
        for val in values {
            if val > 0.0 {
                sum += val;
                active_components += 1;
            }
        }

        if active_components > 1 {
            sum += self.grid(c).gap * (active_components - 1) as f64;
        }

        sum
    }

    fn grid_apply_widths_to_row(
        &mut self,
        c: CellId,
        row: ContainerArea,
        mut col_widths: [f64; 3],
    ) {
        let cell_rectangle = self[c].cell_rectangle;
        let cell_padding = self[c].padding;
        let gap = self.grid(c).gap;

        // Left column is left-aligned with our content area, right column is right-aligned
        self.grid_apply_width_to_column(
            c,
            ContainerArea::Begin,
            cell_rectangle.x + cell_padding.left,
            &col_widths,
        );
        self.grid_apply_width_to_column(
            c,
            ContainerArea::End,
            cell_rectangle.x + cell_rectangle.width - cell_padding.right - col_widths[2],
            &col_widths,
        );

        // Size of the content area and size of the available space in the content area
        let mut free_content_area_width =
            cell_rectangle.width - cell_padding.left - cell_padding.right;
        if col_widths[0] > 0.0 {
            col_widths[0] += gap;
            free_content_area_width -= col_widths[0];
        }
        if col_widths[2] > 0.0 {
            col_widths[2] += gap;
            free_content_area_width -= col_widths[2];
        }

        // Compute how wide the center cell can be
        let center_width = f64::max(0.0, free_content_area_width);

        // If the available space is larger than the current size of the center cell, enlarge that thing
        col_widths[1] = f64::max(col_widths[1], free_content_area_width);

        // Place the center cell, possibly enlarging it in the process
        self.grid_apply_width_to_column(
            c,
            ContainerArea::Center,
            cell_rectangle.x + cell_padding.left + col_widths[0]
                - (col_widths[1] - free_content_area_width) / 2.0,
            &col_widths,
        );

        // If this is the center row, remember the center cell's data for the center cell rectangle
        if row == ContainerArea::Center {
            let g = self.grid_mut(c);
            g.center_cell_rect.width = center_width;
            g.center_cell_rect.x = cell_rectangle.x
                + cell_padding.left
                + (center_width - free_content_area_width) / 2.0;
        }
    }

    fn grid_apply_width_to_column(
        &mut self,
        c: CellId,
        column: ContainerArea,
        x: f64,
        col_widths: &[f64; 3],
    ) {
        for row in 0..ROWS {
            let cell = self.grid(c).cells[row][column as usize];
            self.apply_horizontal_layout(cell, x, col_widths[column as usize]);
        }
    }

    fn grid_apply_height_to_row(
        &mut self,
        c: CellId,
        row: ContainerArea,
        y: f64,
        row_heights: &[f64; 3],
    ) {
        for column in 0..COLUMNS {
            let cell = self.grid(c).cells[row as usize][column];
            self.apply_vertical_layout(cell, y, row_heights[row as usize]);
        }
    }
}
