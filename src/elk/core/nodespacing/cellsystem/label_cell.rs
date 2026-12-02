//! `LabelCell`: a cell holding labels, stacked vertically (horizontal layout
//! mode) or horizontally (vertical layout mode).

use super::cell::{CellId, CellKind, CellSystem};
use super::{HorizontalLabelAlignment, VerticalLabelAlignment};
use crate::elk::core::nodespacing::internal::node_label_location::NodeLabelLocation;
use crate::elk::layered::graph::{Arena, LabelId};
use crate::elk::math::KVector;

/// `LabelCell`.
#[derive(Clone, Debug)]
pub(crate) struct LabelCell {
    pub horizontal_layout_mode: bool,
    pub horizontal_alignment: HorizontalLabelAlignment,
    pub vertical_alignment: VerticalLabelAlignment,
    pub gap: f64,
    pub labels: Vec<LabelId>,
    pub minimum_content_area_size: KVector,
}

impl CellSystem {
    /// `new LabelCell(gap, horizontalLayoutMode)`.
    pub fn new_label_cell(&mut self, gap: f64, horizontal_layout_mode: bool) -> CellId {
        self.add(CellKind::Label(LabelCell {
            horizontal_layout_mode,
            horizontal_alignment: HorizontalLabelAlignment::Center,
            vertical_alignment: VerticalLabelAlignment::Center,
            gap,
            labels: Vec::with_capacity(2),
            minimum_content_area_size: KVector::default(),
        }))
    }

    /// `new LabelCell(gap, nodeLabelLocation, horizontalLayoutMode)`.
    pub fn new_label_cell_at(
        &mut self,
        gap: f64,
        location: NodeLabelLocation,
        horizontal_layout_mode: bool,
    ) -> CellId {
        let c = self.new_label_cell(gap, horizontal_layout_mode);
        let cell = self.label_mut(c);
        cell.horizontal_alignment = location
            .horizontal_alignment()
            .expect("Horizontal alignment cannot be null");
        cell.vertical_alignment = location
            .vertical_alignment()
            .expect("Vertical alignment cannot be null");
        c
    }

    /// `LabelCell.addLabel(label)`: adds a label and updates the minimum size.
    pub fn add_label(&mut self, c: CellId, a: &Arena, label: LabelId) {
        let label_size = a[label].size;
        let cell = self.label_mut(c);
        cell.labels.push(label);
        if cell.horizontal_layout_mode {
            cell.minimum_content_area_size.x = cell.minimum_content_area_size.x.max(label_size.x);
            cell.minimum_content_area_size.y += label_size.y;
            if cell.labels.len() > 1 {
                cell.minimum_content_area_size.y += cell.gap;
            }
        } else {
            cell.minimum_content_area_size.x += label_size.x;
            cell.minimum_content_area_size.y = cell.minimum_content_area_size.y.max(label_size.y);
            if cell.labels.len() > 1 {
                cell.minimum_content_area_size.x += cell.gap;
            }
        }
    }

    /// `LabelCell.hasLabels()`.
    pub fn has_labels(&self, c: CellId) -> bool {
        !self.label(c).labels.is_empty()
    }

    /// `LabelCell.applyLabelLayout()`: positions the labels in the cell rectangle.
    pub fn apply_label_layout(&self, c: CellId, a: &mut Arena) {
        if self.label(c).horizontal_layout_mode {
            self.apply_horizontal_mode_label_layout(c, a);
        } else {
            self.apply_vertical_mode_label_layout(c, a);
        }
    }

    fn apply_horizontal_mode_label_layout(&self, c: CellId, a: &mut Arena) {
        let cell_rect = self[c].cell_rectangle;
        let cell_padding = self[c].padding;
        let lc = self.label(c);

        // Calculate our starting y coordinate
        let mut y_pos = cell_rect.y;
        if lc.vertical_alignment == VerticalLabelAlignment::Center {
            y_pos += (cell_rect.height - lc.minimum_content_area_size.y) / 2.0;
        } else if lc.vertical_alignment == VerticalLabelAlignment::Bottom {
            y_pos += cell_rect.height - lc.minimum_content_area_size.y;
        }

        for &label in &lc.labels {
            let label_size = a[label].size;
            let mut label_pos = KVector::default();

            label_pos.y = y_pos;
            y_pos += label_size.y + lc.gap;

            label_pos.x = match lc.horizontal_alignment {
                HorizontalLabelAlignment::Left => cell_rect.x + cell_padding.left,
                HorizontalLabelAlignment::Center => {
                    cell_rect.x + cell_padding.left + (cell_rect.width - label_size.x) / 2.0
                }
                HorizontalLabelAlignment::Right => {
                    cell_rect.x + cell_rect.width - cell_padding.right - label_size.x
                }
            };

            a[label].pos = label_pos;
        }
    }

    fn apply_vertical_mode_label_layout(&self, c: CellId, a: &mut Arena) {
        let cell_rect = self[c].cell_rectangle;
        let cell_padding = self[c].padding;
        let lc = self.label(c);

        let mut x_pos = cell_rect.x;
        if lc.horizontal_alignment == HorizontalLabelAlignment::Center {
            x_pos += (cell_rect.width - lc.minimum_content_area_size.x) / 2.0;
        } else if lc.horizontal_alignment == HorizontalLabelAlignment::Right {
            x_pos += cell_rect.width - lc.minimum_content_area_size.x;
        }

        for &label in &lc.labels {
            let label_size = a[label].size;
            let mut label_pos = KVector::default();

            label_pos.x = x_pos;
            x_pos += label_size.x + lc.gap;

            label_pos.y = match lc.vertical_alignment {
                VerticalLabelAlignment::Top => cell_rect.y + cell_padding.top,
                VerticalLabelAlignment::Center => {
                    cell_rect.y + cell_padding.top + (cell_rect.height - label_size.y) / 2.0
                }
                VerticalLabelAlignment::Bottom => {
                    cell_rect.y + cell_rect.height - cell_padding.bottom - label_size.y
                }
            };

            a[label].pos = label_pos;
        }
    }
}
