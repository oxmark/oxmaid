//! `NodeLabelCellCreator`.

use crate::elk::core::nodespacing::cellsystem::cell::CellId;
use crate::elk::core::nodespacing::cellsystem::strip_container_cell::Strip;
use crate::elk::core::nodespacing::cellsystem::ContainerArea;
use crate::elk::core::nodespacing::internal::node_context::NodeContext;
use crate::elk::core::nodespacing::internal::node_label_location::NodeLabelLocation;
use crate::elk::layered::graph::{Arena, LabelId};
use crate::elk::layered::options::{PortSide, SizeOptions};
use crate::elk::layered::props::NodeLabelsPlacement;

/// `createNodeLabelCells(nodeContext, onlyInside, horizontalLayoutMode)`.
pub(crate) fn create_node_label_cells(
    a: &Arena,
    nc: &mut NodeContext,
    only_inside: bool,
    horizontal_layout_mode: bool,
) {
    create_node_label_cell_containers(nc, only_inside);

    for label in nc.node.get_labels(a) {
        handle_node_label(a, nc, label, only_inside, horizontal_layout_mode);
    }
}

fn handle_node_label(
    a: &Arena,
    nc: &mut NodeContext,
    label: LabelId,
    only_inside: bool,
    horizontal_layout_mode: bool,
) {
    let label_placement = match a[label].props.get_ref::<NodeLabelsPlacement>() {
        Some(p) => *p,
        None => nc.node_label_placement,
    };
    let label_location = NodeLabelLocation::from_node_label_placement(label_placement);

    // If the label has its location fixed, we will ignore it
    if label_location == NodeLabelLocation::Undefined {
        return;
    }

    // If the label's location is on the node's outside but we only want inside node labels, we will ignore it
    if only_inside && !label_location.is_inside_location() {
        return;
    }

    let cell = retrieve_node_label_cell(nc, label_location, horizontal_layout_mode);
    nc.cells.add_label(cell, a, label);
}

fn create_node_label_cell_containers(nc: &mut NodeContext, only_inside: bool) {
    let symmetry = !nc.size_options.contains(SizeOptions::Asymmetrical);
    let tabular_node_labels = nc
        .size_options
        .contains(SizeOptions::ForceTabularNodeLabels);

    // Inside container
    let inside =
        nc.cells
            .new_grid_container_cell(tabular_node_labels, symmetry, nc.label_cell_spacing);
    nc.cells[inside].padding = nc.node_labels_padding;
    nc.inside_node_label_container = Some(inside);
    nc.cells
        .strip_set_cell(nc.node_container_middle_row, ContainerArea::Center, inside);

    // Outside containers, if requested
    if !only_inside {
        let north =
            nc.cells
                .new_strip_container_cell(Strip::Horizontal, symmetry, nc.label_cell_spacing);
        nc.cells[north].padding.bottom = nc.node_label_spacing;
        nc.outside_node_label_containers[PortSide::North as usize] = Some(north);

        let south =
            nc.cells
                .new_strip_container_cell(Strip::Horizontal, symmetry, nc.label_cell_spacing);
        nc.cells[south].padding.top = nc.node_label_spacing;
        nc.outside_node_label_containers[PortSide::South as usize] = Some(south);

        let west =
            nc.cells
                .new_strip_container_cell(Strip::Vertical, symmetry, nc.label_cell_spacing);
        nc.cells[west].padding.right = nc.node_label_spacing;
        nc.outside_node_label_containers[PortSide::West as usize] = Some(west);

        let east =
            nc.cells
                .new_strip_container_cell(Strip::Vertical, symmetry, nc.label_cell_spacing);
        nc.cells[east].padding.left = nc.node_label_spacing;
        nc.outside_node_label_containers[PortSide::East as usize] = Some(east);
    }
}

fn retrieve_node_label_cell(
    nc: &mut NodeContext,
    location: NodeLabelLocation,
    horizontal_layout_mode: bool,
) -> CellId {
    if let Some(cell) = nc.node_label_cell(location) {
        return cell;
    }

    // The node label cell doesn't exist yet, so create one and add it to the relevant container
    let cell = nc
        .cells
        .new_label_cell_at(nc.label_label_spacing, location, horizontal_layout_mode);
    nc.node_label_cells[location as usize] = Some(cell);

    if location.is_inside_location() {
        let container = nc.inside_node_label_container();
        nc.cells.grid_set_cell(
            container,
            location.container_row().unwrap(),
            location.container_column().unwrap(),
            cell,
        );
    } else {
        let outside_side = location.get_outside_side();
        let container = nc.outside_node_label_container(outside_side);
        match outside_side {
            PortSide::North | PortSide::South => {
                nc.cells[cell].contributes_to_minimum_height = true;
                nc.cells
                    .strip_set_cell(container, location.container_column().unwrap(), cell);
            }
            PortSide::West | PortSide::East => {
                nc.cells[cell].contributes_to_minimum_width = true;
                nc.cells
                    .strip_set_cell(container, location.container_row().unwrap(), cell);
            }
            PortSide::Undefined => {}
        }
    }

    cell
}
