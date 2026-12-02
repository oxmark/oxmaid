//! `StripContainerCell`: three cells next to (horizontal strip) or above
//! each other (vertical strip).

use super::cell::{CellId, CellKind, CellSystem};
use super::ContainerArea;

/// `StripContainerCell.Strip`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Strip {
    Vertical,
    Horizontal,
}

/// `StripContainerCell`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct StripContainerCell {
    pub container_mode: Strip,
    pub symmetrical: bool,
    pub gap: f64,
    pub cells: [Option<CellId>; 3],
}

impl CellSystem {
    /// `new StripContainerCell(mode, symmetrical, gap)`.
    pub fn new_strip_container_cell(&mut self, mode: Strip, symmetrical: bool, gap: f64) -> CellId {
        self.add(CellKind::Strip(StripContainerCell {
            container_mode: mode,
            symmetrical,
            gap,
            cells: [None; 3],
        }))
    }

    /// `StripContainerCell.getCell(area)`.
    pub fn strip_get_cell(&self, c: CellId, area: ContainerArea) -> Option<CellId> {
        self.strip(c).cells[area as usize]
    }

    /// `StripContainerCell.setCell(area, cell)`.
    pub fn strip_set_cell(&mut self, c: CellId, area: ContainerArea, cell: CellId) {
        self.strip_mut(c).cells[area as usize] = Some(cell);
    }

    /// `StripContainerCell.getMinimumWidth()`.
    pub(super) fn strip_minimum_width(&self, c: CellId) -> f64 {
        let s = *self.strip(c);
        let mut width = 0.0;

        if s.container_mode == Strip::Vertical {
            // Take the maximum of the child cells
            let mut max: Option<f64> = None;
            for cell in s.cells.into_iter().flatten() {
                if self[cell].contributes_to_minimum_width {
                    let w = self.minimum_width(cell);
                    max = Some(max.map_or(w, |m| f64::max(m, w)));
                }
            }
            width = max.unwrap_or(0.0);
        } else {
            let cell_widths = self.strip_min_cell_widths(c, true);
            let mut active_cells = 0;
            for cell_width in cell_widths {
                if cell_width > 0.0 {
                    width += cell_width;
                    active_cells += 1;
                }
            }
            if active_cells > 1 {
                width += s.gap * (active_cells - 1) as f64;
            }
        }

        let padding = self[c].padding;
        if width > 0.0 {
            width + padding.left + padding.right
        } else {
            0.0
        }
    }

    /// `StripContainerCell.getMinimumHeight()`.
    pub(super) fn strip_minimum_height(&self, c: CellId) -> f64 {
        let s = *self.strip(c);
        let mut height = 0.0;

        if s.container_mode == Strip::Vertical {
            let cell_heights = self.strip_min_cell_heights(c, true);
            let mut active_cells = 0;
            for cell_height in cell_heights {
                if cell_height > 0.0 {
                    height += cell_height;
                    active_cells += 1;
                }
            }
            if active_cells > 1 {
                height += s.gap * (active_cells - 1) as f64;
            }
        } else {
            // Take the maximum of the child cells
            let mut max: Option<f64> = None;
            for cell in s.cells.into_iter().flatten() {
                if self[cell].contributes_to_minimum_height {
                    let h = self.minimum_height(cell);
                    max = Some(max.map_or(h, |m| f64::max(m, h)));
                }
            }
            height = max.unwrap_or(0.0);
        }

        let padding = self[c].padding;
        if height > 0.0 {
            height + padding.top + padding.bottom
        } else {
            0.0
        }
    }

    /// `StripContainerCell.layoutChildrenHorizontally()`.
    pub(super) fn strip_layout_children_horizontally(&mut self, c: CellId) {
        let cell_rectangle = self[c].cell_rectangle;
        let cell_padding = self[c].padding;
        let s = *self.strip(c);

        if s.container_mode == Strip::Vertical {
            // Each child cell begins at our left border (plus padding) and is as large as our content area
            let x_pos = cell_rectangle.x + cell_padding.left;
            let width = cell_rectangle.width - cell_padding.left - cell_padding.right;
            for child_cell in s.cells {
                self.apply_horizontal_layout(child_cell, x_pos, width);
            }
        } else {
            let mut cell_widths = self.strip_min_cell_widths(c, false);

            // Left cell is left-aligned with our content area, right cell is right-aligned
            self.apply_horizontal_layout(
                s.cells[0],
                cell_rectangle.x + cell_padding.left,
                cell_widths[0],
            );
            self.apply_horizontal_layout(
                s.cells[2],
                cell_rectangle.x + cell_rectangle.width - cell_padding.right - cell_widths[2],
                cell_widths[2],
            );

            // Size of the content area and size of the available space in the content area
            let mut free_content_area_width =
                cell_rectangle.width - cell_padding.left - cell_padding.right;
            if cell_widths[0] > 0.0 {
                free_content_area_width -= cell_widths[0] + s.gap;
                cell_widths[0] += s.gap;
            }
            if cell_widths[2] > 0.0 {
                free_content_area_width -= cell_widths[2] + s.gap;
            }

            // If the available space is larger than the current size of the center cell, enlarge that thing
            cell_widths[1] = f64::max(cell_widths[1], free_content_area_width);

            // Place the center cell, possibly enlarging it in the process
            self.apply_horizontal_layout(
                s.cells[1],
                cell_rectangle.x + cell_padding.left + cell_widths[0]
                    - (cell_widths[1] - free_content_area_width) / 2.0,
                cell_widths[1],
            );
        }

        // Layout container cells recursively
        for child_cell in s.cells.into_iter().flatten() {
            if self.is_container(child_cell) {
                self.layout_children_horizontally(child_cell);
            }
        }
    }

    /// `StripContainerCell.layoutChildrenVertically()`.
    pub(super) fn strip_layout_children_vertically(&mut self, c: CellId) {
        let cell_rectangle = self[c].cell_rectangle;
        let cell_padding = self[c].padding;
        let s = *self.strip(c);

        if s.container_mode == Strip::Vertical {
            let mut cell_heights = self.strip_min_cell_heights(c, false);

            // Top cell is top-aligned with our content area, bottom cell is bottom-aligned
            self.apply_vertical_layout(
                s.cells[0],
                cell_rectangle.y + cell_padding.top,
                cell_heights[0],
            );
            self.apply_vertical_layout(
                s.cells[2],
                cell_rectangle.y + cell_rectangle.height - cell_padding.bottom - cell_heights[2],
                cell_heights[2],
            );

            // Size of the content area and size of the available space in the content area
            let content_area_height =
                cell_rectangle.height - cell_padding.top - cell_padding.bottom;
            let mut content_area_free_height = content_area_height;
            if cell_heights[0] > 0.0 {
                cell_heights[0] += s.gap;
                content_area_free_height -= cell_heights[0];
            }
            if cell_heights[2] > 0.0 {
                content_area_free_height -= cell_heights[2] + s.gap;
            }

            // If the available space is larger than the current size of the center cell, enlarge that thing
            cell_heights[1] = f64::max(cell_heights[1], content_area_free_height);

            // Place the center cell, possibly enlarging it in the process
            self.apply_vertical_layout(
                s.cells[1],
                cell_rectangle.y + cell_padding.top + cell_heights[0]
                    - (cell_heights[1] - content_area_free_height) / 2.0,
                cell_heights[1],
            );
        } else {
            // Each child cell begins at our top border (plus padding) and is as large as our content area
            let y_pos = cell_rectangle.y + cell_padding.top;
            let height = cell_rectangle.height - cell_padding.top - cell_padding.bottom;
            for child_cell in s.cells {
                self.apply_vertical_layout(child_cell, y_pos, height);
            }
        }

        // Layout container cells recursively
        for child_cell in s.cells.into_iter().flatten() {
            if self.is_container(child_cell) {
                self.layout_children_vertically(child_cell);
            }
        }
    }

    fn strip_min_cell_widths(&self, c: CellId, respect_contribution_flag: bool) -> [f64; 3] {
        let s = self.strip(c);
        let mut cell_widths = [
            self.min_width_of_cell(s.cells[0], respect_contribution_flag),
            self.min_width_of_cell(s.cells[1], respect_contribution_flag),
            self.min_width_of_cell(s.cells[2], respect_contribution_flag),
        ];
        if s.symmetrical {
            cell_widths[0] = f64::max(cell_widths[0], cell_widths[2]);
            cell_widths[2] = cell_widths[0];
        }
        cell_widths
    }

    fn strip_min_cell_heights(&self, c: CellId, respect_contribution_flag: bool) -> [f64; 3] {
        let s = self.strip(c);
        let mut cell_heights = [
            self.min_height_of_cell(s.cells[0], respect_contribution_flag),
            self.min_height_of_cell(s.cells[1], respect_contribution_flag),
            self.min_height_of_cell(s.cells[2], respect_contribution_flag),
        ];
        if s.symmetrical {
            cell_heights[0] = f64::max(cell_heights[0], cell_heights[2]);
            cell_heights[2] = cell_heights[0];
        }
        cell_heights
    }
}
