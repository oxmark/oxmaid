//! `LabelPlacer`: places the outer node label containers and applies the
//! label positions of all label cells.

use crate::elk::core::nodespacing::internal::node_context::NodeContext;
use crate::elk::layered::graph::Arena;
use crate::elk::layered::options::{PortSide, SizeOptions};

/// `placeLabels(nodeContext)`.
pub(crate) fn place_labels(a: &mut Arena, nc: &mut NodeContext) {
    place_outer_node_label_containers(nc);

    // Tell all node label cells to place their labels (EnumMap order)
    for cell in nc.node_label_cells.iter().flatten() {
        nc.cells.apply_label_layout(*cell, a);
    }

    // Tell all port label cells to place their labels
    for pc in &nc.port_contexts {
        if let Some(cell) = pc.port_label_cell {
            nc.cells.apply_label_layout(cell, a);
        }
    }
}

fn place_outer_node_label_containers(nc: &mut NodeContext) {
    let overhang = nc
        .size_options
        .contains(SizeOptions::OutsideNodeLabelsOverhang);
    place_horizontal_outer_node_label_container(nc, overhang, PortSide::North);
    place_horizontal_outer_node_label_container(nc, overhang, PortSide::South);
    place_vertical_outer_node_label_container(nc, overhang, PortSide::East);
    place_vertical_outer_node_label_container(nc, overhang, PortSide::West);
}

fn place_horizontal_outer_node_label_container(
    nc: &mut NodeContext,
    overhang: bool,
    port_side: PortSide,
) {
    let node_size = nc.node_size;
    let container = nc.outside_node_label_container(port_side);

    let mut r = nc.cells[container].cell_rectangle;
    r.width = nc.cells.minimum_width(container);
    r.height = nc.cells.minimum_height(container);

    r.width = f64::max(r.width, node_size.x);

    if r.width > node_size.x && !overhang {
        r.width = node_size.x;
    }

    r.x = -(r.width - node_size.x) / 2.0;

    match port_side {
        PortSide::North => r.y = -r.height,
        PortSide::South => r.y = node_size.y,
        _ => {}
    }
    nc.cells[container].cell_rectangle = r;

    nc.cells.layout_children_horizontally(container);
    nc.cells.layout_children_vertically(container);
}

fn place_vertical_outer_node_label_container(
    nc: &mut NodeContext,
    overhang: bool,
    port_side: PortSide,
) {
    let node_size = nc.node_size;
    let container = nc.outside_node_label_container(port_side);

    let mut r = nc.cells[container].cell_rectangle;
    r.width = nc.cells.minimum_width(container);
    r.height = nc.cells.minimum_height(container);

    r.height = f64::max(r.height, node_size.y);

    if r.height > node_size.y && !overhang {
        r.height = node_size.y;
    }

    r.y = -(r.height - node_size.y) / 2.0;

    match port_side {
        PortSide::West => r.x = -r.width,
        PortSide::East => r.x = node_size.x,
        _ => {}
    }
    nc.cells[container].cell_rectangle = r;

    nc.cells.layout_children_horizontally(container);
    nc.cells.layout_children_vertically(container);
}
