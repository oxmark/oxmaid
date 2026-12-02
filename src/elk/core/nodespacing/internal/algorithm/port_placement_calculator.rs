//! `PortPlacementCalculator`: places the ports along the node sides.

use crate::elk::core::nodespacing::internal::node_context::NodeContext;
use crate::elk::core::nodespacing::internal::port_context::PortContext;
use crate::elk::layered::graph::Arena;
use crate::elk::layered::options::{PortAlignment, PortConstraints, PortSide, SizeOptions};
use crate::elk::layered::props::{PortBorderOffset, PortRatioOrPosition};

/// `placeHorizontalPorts(nodeContext)`.
pub(crate) fn place_horizontal_ports(a: &Arena, nc: &mut NodeContext) {
    match nc.port_constraints {
        PortConstraints::FixedPos => {
            place_horizontal_fixed_pos_ports(a, nc, PortSide::North);
            place_horizontal_fixed_pos_ports(a, nc, PortSide::South);
        }
        PortConstraints::FixedRatio => {
            place_horizontal_fixed_ratio_ports(a, nc, PortSide::North);
            place_horizontal_fixed_ratio_ports(a, nc, PortSide::South);
        }
        _ => {
            place_horizontal_free_ports(a, nc, PortSide::North);
            place_horizontal_free_ports(a, nc, PortSide::South);
        }
    }
}

fn place_horizontal_fixed_pos_ports(a: &Arena, nc: &mut NodeContext, port_side: PortSide) {
    for i in nc.port_contexts_on(port_side) {
        let y = calculate_horizontal_port_y_coordinate(a, &nc.port_contexts[i]);
        nc.port_contexts[i].port_position.y = y;
    }
}

fn place_horizontal_fixed_ratio_ports(a: &Arena, nc: &mut NodeContext, port_side: PortSide) {
    let node_width = nc.node_size.x;
    for i in nc.port_contexts_on(port_side) {
        let port = nc.port_contexts[i].port.element;
        nc.port_contexts[i].port_position.x =
            node_width * a[port].props.get::<PortRatioOrPosition>();
        let y = calculate_horizontal_port_y_coordinate(a, &nc.port_contexts[i]);
        nc.port_contexts[i].port_position.y = y;
    }
}

fn place_horizontal_free_ports(a: &Arena, nc: &mut NodeContext, port_side: PortSide) {
    let port_contexts = nc.port_contexts_on(port_side);
    if port_contexts.is_empty() {
        return;
    }
    let n = port_contexts.len() as f64;

    let inside_port_label_cell = nc.inside_port_label_cell(port_side);
    let rect = nc.cells[inside_port_label_cell].cell_rectangle;
    let padding = nc.cells[inside_port_label_cell].padding;

    let mut port_alignment = nc.get_port_alignment(a, port_side);
    let available_space = rect.width - padding.left - padding.right;
    let mut calculated_port_placement_width = nc
        .cells
        .atomic(inside_port_label_cell)
        .minimum_content_area_size
        .x;
    let mut current_x_pos = rect.x + padding.left;
    let mut space_between_ports = nc.port_port_spacing;

    if (port_alignment == PortAlignment::Distributed || port_alignment == PortAlignment::Justified)
        && port_contexts.len() == 1
    {
        calculated_port_placement_width =
            modified_port_placement_size(nc, port_alignment, calculated_port_placement_width);
        port_alignment = PortAlignment::Center;
    }

    if available_space < calculated_port_placement_width
        && !nc.size_options.contains(SizeOptions::PortsOverhang)
    {
        if port_alignment == PortAlignment::Distributed {
            space_between_ports += (available_space - calculated_port_placement_width) / (n + 1.0);
            current_x_pos += space_between_ports;
        } else {
            space_between_ports += (available_space - calculated_port_placement_width) / (n - 1.0);
        }
    } else {
        if available_space < calculated_port_placement_width {
            calculated_port_placement_width =
                modified_port_placement_size(nc, port_alignment, calculated_port_placement_width);
            port_alignment = PortAlignment::Center;
        }

        match port_alignment {
            PortAlignment::Begin => {}
            PortAlignment::Center => {
                current_x_pos += (available_space - calculated_port_placement_width) / 2.0;
            }
            PortAlignment::End => {
                current_x_pos += available_space - calculated_port_placement_width;
            }
            PortAlignment::Distributed => {
                let additional = (available_space - calculated_port_placement_width) / (n + 1.0);
                space_between_ports += f64::max(0.0, additional);
                current_x_pos += space_between_ports;
            }
            PortAlignment::Justified => {
                let additional = (available_space - calculated_port_placement_width) / (n - 1.0);
                space_between_ports += f64::max(0.0, additional);
            }
        }
    }

    for i in port_contexts {
        let port = nc.port_contexts[i].port.element;
        let margin = nc.port_contexts[i].port_margin;
        nc.port_contexts[i].port_position.x = current_x_pos + margin.left;
        let y = calculate_horizontal_port_y_coordinate(a, &nc.port_contexts[i]);
        nc.port_contexts[i].port_position.y = y;

        current_x_pos += margin.left + a[port].size.x + margin.right + space_between_ports;
    }
}

fn calculate_horizontal_port_y_coordinate(a: &Arena, pc: &PortContext) -> f64 {
    let port = &a[pc.port.element];
    if port.props.has::<PortBorderOffset>() {
        let offset = port.props.get::<PortBorderOffset>();
        if pc.side == PortSide::North {
            -port.size.y - offset
        } else {
            offset
        }
    } else if pc.side == PortSide::North {
        -port.size.y
    } else {
        0.0
    }
}

/// `placeVerticalPorts(nodeContext)`.
pub(crate) fn place_vertical_ports(a: &Arena, nc: &mut NodeContext) {
    match nc.port_constraints {
        PortConstraints::FixedPos => {
            place_vertical_fixed_pos_ports(a, nc, PortSide::East);
            place_vertical_fixed_pos_ports(a, nc, PortSide::West);
        }
        PortConstraints::FixedRatio => {
            place_vertical_fixed_ratio_ports(a, nc, PortSide::East);
            place_vertical_fixed_ratio_ports(a, nc, PortSide::West);
        }
        _ => {
            place_vertical_free_ports(a, nc, PortSide::East);
            place_vertical_free_ports(a, nc, PortSide::West);
        }
    }
}

fn place_vertical_fixed_pos_ports(a: &Arena, nc: &mut NodeContext, port_side: PortSide) {
    let node_width = nc.node_size.x;
    for i in nc.port_contexts_on(port_side) {
        let x = calculate_vertical_port_x_coordinate(a, &nc.port_contexts[i], node_width);
        nc.port_contexts[i].port_position.x = x;
    }
}

fn place_vertical_fixed_ratio_ports(a: &Arena, nc: &mut NodeContext, port_side: PortSide) {
    let node_size = nc.node_size;
    for i in nc.port_contexts_on(port_side) {
        let port = nc.port_contexts[i].port.element;
        let x = calculate_vertical_port_x_coordinate(a, &nc.port_contexts[i], node_size.x);
        nc.port_contexts[i].port_position.x = x;
        nc.port_contexts[i].port_position.y =
            node_size.y * a[port].props.get::<PortRatioOrPosition>();
    }
}

fn place_vertical_free_ports(a: &Arena, nc: &mut NodeContext, port_side: PortSide) {
    let port_contexts = nc.port_contexts_on(port_side);
    if port_contexts.is_empty() {
        return;
    }
    let n = port_contexts.len() as f64;

    let inside_port_label_cell = nc.inside_port_label_cell(port_side);
    let rect = nc.cells[inside_port_label_cell].cell_rectangle;
    let padding = nc.cells[inside_port_label_cell].padding;

    let mut port_alignment = nc.get_port_alignment(a, port_side);
    let available_space = rect.height - padding.top - padding.bottom;
    let mut calculated_port_placement_height = nc
        .cells
        .atomic(inside_port_label_cell)
        .minimum_content_area_size
        .y;
    let mut current_y_pos = rect.y + padding.top;
    let mut space_between_ports = nc.port_port_spacing;
    let node_width = nc.node_size.x;

    if (port_alignment == PortAlignment::Distributed || port_alignment == PortAlignment::Justified)
        && port_contexts.len() == 1
    {
        calculated_port_placement_height =
            modified_port_placement_size(nc, port_alignment, calculated_port_placement_height);
        port_alignment = PortAlignment::Center;
    }

    if available_space < calculated_port_placement_height
        && !nc.size_options.contains(SizeOptions::PortsOverhang)
    {
        if port_alignment == PortAlignment::Distributed {
            space_between_ports += (available_space - calculated_port_placement_height) / (n + 1.0);
            current_y_pos += space_between_ports;
        } else {
            space_between_ports += (available_space - calculated_port_placement_height) / (n - 1.0);
        }
    } else {
        if available_space < calculated_port_placement_height {
            calculated_port_placement_height =
                modified_port_placement_size(nc, port_alignment, calculated_port_placement_height);
            port_alignment = PortAlignment::Center;
        }

        match port_alignment {
            PortAlignment::Begin => {}
            PortAlignment::Center => {
                current_y_pos += (available_space - calculated_port_placement_height) / 2.0;
            }
            PortAlignment::End => {
                current_y_pos += available_space - calculated_port_placement_height;
            }
            PortAlignment::Distributed => {
                let additional = (available_space - calculated_port_placement_height) / (n + 1.0);
                space_between_ports += f64::max(0.0, additional);
                current_y_pos += space_between_ports;
            }
            PortAlignment::Justified => {
                let additional = (available_space - calculated_port_placement_height) / (n - 1.0);
                space_between_ports += f64::max(0.0, additional);
            }
        }
    }

    for i in port_contexts {
        let port = nc.port_contexts[i].port.element;
        let margin = nc.port_contexts[i].port_margin;
        let x = calculate_vertical_port_x_coordinate(a, &nc.port_contexts[i], node_width);
        nc.port_contexts[i].port_position.x = x;
        nc.port_contexts[i].port_position.y = current_y_pos + margin.top;

        current_y_pos += margin.top + a[port].size.y + margin.bottom + space_between_ports;
    }
}

fn calculate_vertical_port_x_coordinate(a: &Arena, pc: &PortContext, node_width: f64) -> f64 {
    let port = &a[pc.port.element];
    if port.props.has::<PortBorderOffset>() {
        let offset = port.props.get::<PortBorderOffset>();
        if pc.side == PortSide::West {
            -port.size.x - offset
        } else {
            node_width + offset
        }
    } else if pc.side == PortSide::West {
        -port.size.x
    } else {
        node_width
    }
}

fn modified_port_placement_size(
    nc: &NodeContext,
    old_port_alignment: PortAlignment,
    current_port_placement_size: f64,
) -> f64 {
    if old_port_alignment == PortAlignment::Distributed {
        current_port_placement_size - 2.0 * nc.port_port_spacing
    } else {
        current_port_placement_size
    }
}
