//! `CellSystemConfigurator`.

use crate::elk::core::nodespacing::internal::node_context::NodeContext;
use crate::elk::core::nodespacing::internal::node_label_location::NodeLabelLocation;
use crate::elk::layered::options::{PortConstraints, PortSide, SizeConstraint, SizeOptions};

/// `configureCellSystemSizeContributions(nodeContext)`.
pub(crate) fn configure_cell_system_size_contributions(nc: &mut NodeContext) {
    if nc.size_constraints.is_empty() {
        return;
    }

    let north = nc.inside_port_label_cell(PortSide::North);
    let south = nc.inside_port_label_cell(PortSide::South);
    let east = nc.inside_port_label_cell(PortSide::East);
    let west = nc.inside_port_label_cell(PortSide::West);
    let middle_row = nc.node_container_middle_row;
    let inside = nc.inside_node_label_container();

    if nc.size_constraints.contains(SizeConstraint::Ports) {
        nc.cells[north].contributes_to_minimum_width = true;
        nc.cells[south].contributes_to_minimum_width = true;

        let free_port_placement = nc.port_constraints != PortConstraints::FixedRatio
            && nc.port_constraints != PortConstraints::FixedPos;
        nc.cells[east].contributes_to_minimum_height = free_port_placement;
        nc.cells[west].contributes_to_minimum_height = free_port_placement;

        nc.cells[middle_row].contributes_to_minimum_height = free_port_placement;

        if nc.size_constraints.contains(SizeConstraint::PortLabels) {
            nc.cells[north].contributes_to_minimum_height = true;
            nc.cells[south].contributes_to_minimum_height = true;
            nc.cells[east].contributes_to_minimum_width = true;
            nc.cells[west].contributes_to_minimum_width = true;

            nc.cells[middle_row].contributes_to_minimum_width = true;
        }
    }

    if nc.size_constraints.contains(SizeConstraint::NodeLabels) {
        nc.cells[inside].contributes_to_minimum_height = true;
        nc.cells[inside].contributes_to_minimum_width = true;
        nc.cells[middle_row].contributes_to_minimum_height = true;
        nc.cells[middle_row].contributes_to_minimum_width = true;

        let overhang = nc
            .size_options
            .contains(SizeOptions::OutsideNodeLabelsOverhang);
        for location in NodeLabelLocation::VALUES {
            if let Some(label_cell) = nc.node_label_cell(location) {
                if location.is_inside_location() {
                    nc.cells[label_cell].contributes_to_minimum_height = true;
                    nc.cells[label_cell].contributes_to_minimum_width = true;
                } else {
                    nc.cells[label_cell].contributes_to_minimum_height = !overhang;
                    nc.cells[label_cell].contributes_to_minimum_width = !overhang;
                }
            }
        }
    }

    if nc.size_constraints.contains(SizeConstraint::MinimumSize)
        && nc
            .size_options
            .contains(SizeOptions::MinimumSizeAccountsForPadding)
    {
        // (Java sets the height flag twice here.)
        nc.cells[middle_row].contributes_to_minimum_height = true;
        nc.cells[middle_row].contributes_to_minimum_height = true;

        if !nc.cells[inside].contributes_to_minimum_height {
            nc.cells[inside].contributes_to_minimum_height = true;
            nc.cells[inside].contributes_to_minimum_width = true;
            nc.cells
                .grid_mut(inside)
                .only_center_cell_contributes_to_minimum_size = true;
        }
    }
}

/// `updateVerticalInsidePortLabelCellPadding(nodeContext)`.
pub(crate) fn update_vertical_inside_port_label_cell_padding(nc: &mut NodeContext) {
    if nc.port_constraints == PortConstraints::FixedRatio
        || nc.port_constraints == PortConstraints::FixedPos
    {
        return;
    }

    let node_padding = nc.cells[nc.node_container].padding;
    let top_border_offset = node_padding.top
        + nc.cells
            .minimum_height(nc.inside_port_label_cell(PortSide::North))
        + nc.label_cell_spacing;
    let bottom_border_offset = node_padding.bottom
        + nc.cells
            .minimum_height(nc.inside_port_label_cell(PortSide::South))
        + nc.label_cell_spacing;

    let east_cell = nc.inside_port_label_cell(PortSide::East);
    let west_cell = nc.inside_port_label_cell(PortSide::West);
    let (east_padding, west_padding) = (nc.cells[east_cell].padding, nc.cells[west_cell].padding);

    let mut top_padding = f64::max(0.0, east_padding.top - top_border_offset);
    top_padding = f64::max(top_padding, west_padding.top - top_border_offset);

    let mut bottom_padding = f64::max(0.0, east_padding.bottom - bottom_border_offset);
    bottom_padding = f64::max(bottom_padding, west_padding.bottom - bottom_border_offset);

    nc.cells[east_cell].padding.top = top_padding;
    nc.cells[west_cell].padding.top = top_padding;
    nc.cells[east_cell].padding.bottom = bottom_padding;
    nc.cells[west_cell].padding.bottom = bottom_padding;
}
