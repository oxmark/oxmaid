//! `InsidePortLabelCellCreator`.

use crate::elk::core::nodespacing::cellsystem::cell::CellId;
use crate::elk::core::nodespacing::cellsystem::ContainerArea;
use crate::elk::core::nodespacing::internal::node_context::NodeContext;
use crate::elk::layered::options::{PortLabelPlacement, PortSide};

/// `createInsidePortLabelCells(nodeContext)`.
pub(crate) fn create_inside_port_label_cells(nc: &mut NodeContext) {
    let (outer, middle) = (nc.node_container, nc.node_container_middle_row);
    create_inside_port_label_cell(nc, outer, ContainerArea::Begin, PortSide::North);
    create_inside_port_label_cell(nc, outer, ContainerArea::End, PortSide::South);
    create_inside_port_label_cell(nc, middle, ContainerArea::Begin, PortSide::West);
    create_inside_port_label_cell(nc, middle, ContainerArea::End, PortSide::East);

    setup_north_or_south_port_label_cell(nc, PortSide::North);
    setup_north_or_south_port_label_cell(nc, PortSide::South);
    setup_east_or_west_port_label_cell(nc, PortSide::East);
    setup_east_or_west_port_label_cell(nc, PortSide::West);
}

fn create_inside_port_label_cell(
    nc: &mut NodeContext,
    container: CellId,
    container_area: ContainerArea,
    port_side: PortSide,
) {
    let cell = nc.cells.new_atomic_cell();
    nc.cells.strip_set_cell(container, container_area, cell);
    nc.inside_port_label_cells[port_side as usize] = Some(cell);
}

fn setup_north_or_south_port_label_cell(nc: &mut NodeContext, port_side: PortSide) {
    let cell = nc.inside_port_label_cell(port_side);
    let spacing_vertical = nc.port_label_spacing_vertical;
    let margins = nc.surrounding_port_margins;
    let padding = &mut nc.cells[cell].padding;
    match port_side {
        PortSide::North => {
            if spacing_vertical >= 0.0 {
                padding.top = spacing_vertical;
            }
        }
        PortSide::South => {
            if spacing_vertical >= 0.0 {
                padding.bottom = spacing_vertical;
            }
        }
        _ => {}
    }
    padding.left = margins.left;
    padding.right = margins.right;
}

fn setup_east_or_west_port_label_cell(nc: &mut NodeContext, port_side: PortSide) {
    if nc
        .port_labels_placement
        .contains(PortLabelPlacement::Inside)
    {
        calculate_width_due_to_labels(nc, port_side);
    }
    setup_top_and_bottom_padding(nc, port_side);
}

fn calculate_width_due_to_labels(nc: &mut NodeContext, port_side: PortSide) {
    let the_appropriate_cell = nc.inside_port_label_cell(port_side);
    let mut min_x = nc
        .cells
        .atomic(the_appropriate_cell)
        .minimum_content_area_size
        .x;
    for i in nc.port_contexts_on(port_side) {
        if let Some(label_cell) = nc.port_contexts[i].port_label_cell {
            min_x = f64::max(min_x, nc.cells.minimum_width(label_cell));
        }
    }
    nc.cells
        .atomic_mut(the_appropriate_cell)
        .minimum_content_area_size
        .x = min_x;

    // If the cell has a minimum width by now, that means we actually have labels in there
    if min_x > 0.0 {
        match port_side {
            PortSide::East => {
                nc.cells[the_appropriate_cell].padding.right = nc.port_label_spacing_horizontal;
            }
            PortSide::West => {
                nc.cells[the_appropriate_cell].padding.left = nc.port_label_spacing_horizontal;
            }
            _ => {}
        }
    }
}

fn setup_top_and_bottom_padding(nc: &mut NodeContext, port_side: PortSide) {
    let cell = nc.inside_port_label_cell(port_side);
    nc.cells[cell].padding.top = nc.surrounding_port_margins.top;
    nc.cells[cell].padding.bottom = nc.surrounding_port_margins.bottom;
}
