//! `PortLabelPlacementCalculator`: places port label cells relative to
//! their ports.

use super::node_label_and_size_utilities::is_first_outside_port_label_placed_differently;
use crate::elk::core::nodespacing::cellsystem::{HorizontalLabelAlignment, VerticalLabelAlignment};
use crate::elk::core::nodespacing::internal::node_context::NodeContext;
use crate::elk::core::overlaps::rectangle_strip_overlap_remover::{
    OverlapRemovalDirection, RectangleStripOverlapRemover,
};
use crate::elk::layered::graph::Arena;
use crate::elk::layered::options::{PortConstraints, PortLabelPlacement, PortSide, SizeConstraint};
use crate::elk::layered::props::PortBorderOffset;
use crate::elk::math::{ElkRectangle, KVector};

/// `placeHorizontalPortLabels(nodeContext)`.
pub(crate) fn place_horizontal_port_labels(a: &Arena, nc: &mut NodeContext) {
    place_port_labels(a, nc, PortSide::North);
    place_port_labels(a, nc, PortSide::South);
}

/// `placeVerticalPortLabels(nodeContext)`.
pub(crate) fn place_vertical_port_labels(a: &Arena, nc: &mut NodeContext) {
    place_port_labels(a, nc, PortSide::East);
    place_port_labels(a, nc, PortSide::West);
}

fn place_port_labels(a: &Arena, nc: &mut NodeContext, port_side: PortSide) {
    let constrained_placement = !nc.size_constraints.contains(SizeConstraint::PortLabels)
        || nc.port_constraints == PortConstraints::FixedPos;

    if nc
        .port_labels_placement
        .contains(PortLabelPlacement::Inside)
    {
        if constrained_placement {
            constrained_inside_port_label_placement(a, nc, port_side);
        } else {
            simple_inside_port_label_placement(a, nc, port_side);
        }
    } else if nc
        .port_labels_placement
        .contains(PortLabelPlacement::Outside)
    {
        if constrained_placement {
            constrained_outside_port_label_placement(a, nc, port_side);
        } else {
            simple_outside_port_label_placement(a, nc, port_side);
        }
    }
}

/// The label cell of port context `i`, if it has labels.
fn label_cell_with_labels(nc: &NodeContext, i: usize) -> Option<usize> {
    nc.port_contexts[i]
        .port_label_cell
        .filter(|&c| nc.cells.has_labels(c))
}

fn simple_inside_port_label_placement(a: &Arena, nc: &mut NodeContext, port_side: PortSide) {
    let mut inside_north_or_south_port_label_area_height: f64 = 0.0;

    let label_border_offset = port_label_border_offset_for_port_side(nc, port_side);
    let port_label_spacing_horizontal = nc.port_label_spacing_horizontal;
    let port_label_spacing_vertical = nc.port_label_spacing_vertical;

    for i in nc.port_contexts_on(port_side) {
        let Some(cell) = label_cell_with_labels(nc, i) else {
            continue;
        };
        let port = nc.port_contexts[i].port.element;
        let labels_next_to_port = nc.port_contexts[i].labels_next_to_port;

        let port_size = a[port].size;
        let port_border_offset = if a[port].props.has::<PortBorderOffset>() {
            a[port].props.get::<PortBorderOffset>()
        } else {
            0.0
        };

        let min_width = nc.cells.minimum_width(cell);
        let min_height = nc.cells.minimum_height(cell);
        let first_label_height = a[nc.cells.label(cell).labels[0]].size.y;
        let treat_as_group = nc.port_labels_treat_as_group;

        let mut r = nc.cells[cell].cell_rectangle;
        r.width = min_width;
        r.height = min_height;

        let (h, v);
        match port_side {
            PortSide::North => {
                r.x = if labels_next_to_port {
                    (port_size.x - r.width) / 2.0
                } else {
                    port_size.x + port_label_spacing_horizontal
                };
                r.y = port_size.y + port_border_offset + label_border_offset;
                h = HorizontalLabelAlignment::Center;
                v = VerticalLabelAlignment::Top;
            }
            PortSide::South => {
                r.x = if labels_next_to_port {
                    (port_size.x - r.width) / 2.0
                } else {
                    port_size.x + port_label_spacing_horizontal
                };
                r.y = -port_border_offset - label_border_offset - r.height;
                h = HorizontalLabelAlignment::Center;
                v = VerticalLabelAlignment::Bottom;
            }
            PortSide::East => {
                r.x = -port_border_offset - label_border_offset - r.width;
                if labels_next_to_port {
                    let label_height = if treat_as_group {
                        r.height
                    } else {
                        first_label_height
                    };
                    r.y = (port_size.y - label_height) / 2.0;
                } else {
                    r.y = port_size.y + port_label_spacing_vertical;
                }
                h = HorizontalLabelAlignment::Right;
                v = VerticalLabelAlignment::Center;
            }
            PortSide::West => {
                r.x = port_size.x + port_border_offset + label_border_offset;
                if labels_next_to_port {
                    let label_height = if treat_as_group {
                        r.height
                    } else {
                        first_label_height
                    };
                    r.y = (port_size.y - label_height) / 2.0;
                } else {
                    r.y = port_size.y + port_label_spacing_vertical;
                }
                h = HorizontalLabelAlignment::Left;
                v = VerticalLabelAlignment::Center;
            }
            PortSide::Undefined => unreachable!(),
        }
        nc.cells[cell].cell_rectangle = r;
        nc.cells.label_mut(cell).horizontal_alignment = h;
        nc.cells.label_mut(cell).vertical_alignment = v;

        if port_side == PortSide::North || port_side == PortSide::South {
            inside_north_or_south_port_label_area_height =
                inside_north_or_south_port_label_area_height.max(r.height);
        }
    }

    if inside_north_or_south_port_label_area_height > 0.0 {
        let cell = nc.inside_port_label_cell(port_side);
        nc.cells.atomic_mut(cell).minimum_content_area_size.y =
            inside_north_or_south_port_label_area_height;
    }
}

fn port_label_border_offset_for_port_side(nc: &NodeContext, port_side: PortSide) -> f64 {
    let padding = nc.cells[nc.node_container].padding;
    match port_side {
        PortSide::North => padding.top + nc.port_label_spacing_vertical,
        PortSide::South => padding.bottom + nc.port_label_spacing_vertical,
        PortSide::East => padding.right + nc.port_label_spacing_horizontal,
        PortSide::West => padding.left + nc.port_label_spacing_horizontal,
        PortSide::Undefined => 0.0,
    }
}

fn constrained_inside_port_label_placement(a: &Arena, nc: &mut NodeContext, port_side: PortSide) {
    if port_side == PortSide::East || port_side == PortSide::West {
        simple_inside_port_label_placement(a, nc, port_side);
        return;
    }
    let port_contexts = nc.port_contexts_on(port_side);

    let overlap_removal_direction = if port_side == PortSide::North {
        OverlapRemovalDirection::Down
    } else {
        OverlapRemovalDirection::Up
    };
    let vertical_label_alignment = if port_side == PortSide::North {
        VerticalLabelAlignment::Top
    } else {
        VerticalLabelAlignment::Bottom
    };

    let inside_port_label_container = nc.inside_port_label_cell(port_side);
    let label_container_rect = nc.cells[inside_port_label_container].cell_rectangle;
    let container_padding = nc.cells[inside_port_label_container].padding;
    let left_border = label_container_rect.x
        + container_padding
            .left
            .max(nc.surrounding_port_margins.left)
            .max(nc.node_label_spacing);
    let right_border = label_container_rect.x + label_container_rect.width
        - container_padding
            .right
            .max(nc.surrounding_port_margins.right)
            .max(nc.node_label_spacing);

    let mut overlap_remover =
        RectangleStripOverlapRemover::create_for_direction(overlap_removal_direction).with_gap(
            nc.port_label_spacing_horizontal,
            nc.port_label_spacing_vertical,
        );

    let mut start_coordinate = if port_side == PortSide::North {
        f64::NEG_INFINITY
    } else {
        f64::INFINITY
    };

    let mut added = Vec::new();
    for &i in &port_contexts {
        let Some(cell) = label_cell_with_labels(nc, i) else {
            continue;
        };
        let port = nc.port_contexts[i].port.element;
        let port_size = a[port].size;
        let port_position = nc.port_contexts[i].port_position;

        let mut r = nc.cells[cell].cell_rectangle;
        r.width = nc.cells.minimum_width(cell);
        r.height = nc.cells.minimum_height(cell);
        nc.cells.label_mut(cell).vertical_alignment = vertical_label_alignment;
        nc.cells.label_mut(cell).horizontal_alignment = HorizontalLabelAlignment::Right;

        center_port_label(&mut r, port_position, port_size, left_border, right_border);
        nc.cells[cell].cell_rectangle = r;

        overlap_remover.add_rectangle(r);
        added.push(cell);

        start_coordinate = if port_side == PortSide::North {
            start_coordinate.max(port_position.y + port_size.y)
        } else {
            start_coordinate.min(port_position.y)
        };
    }

    start_coordinate += if port_side == PortSide::North {
        nc.port_label_spacing_vertical
    } else {
        -nc.port_label_spacing_vertical
    };

    let mut overlap_remover = overlap_remover.with_start_coordinate(start_coordinate);
    let strip_height = overlap_remover.remove_overlaps();
    for (cell, r) in added.into_iter().zip(overlap_remover.rectangles()) {
        nc.cells[cell].cell_rectangle = r;
    }

    if strip_height > 0.0 {
        let cell = nc.inside_port_label_cell(port_side);
        nc.cells.atomic_mut(cell).minimum_content_area_size.y = strip_height;
    }

    // Make the label cell coordinates relative to the ports
    for &i in &port_contexts {
        let Some(cell) = label_cell_with_labels(nc, i) else {
            continue;
        };
        let port_position = nc.port_contexts[i].port_position;
        let r = &mut nc.cells[cell].cell_rectangle;
        r.x -= port_position.x;
        r.y -= port_position.y;
    }
}

fn center_port_label(
    port_label_cell_rect: &mut ElkRectangle,
    port_position: KVector,
    port_size: KVector,
    min_x: f64,
    max_x: f64,
) {
    port_label_cell_rect.x = port_position.x - (port_label_cell_rect.width - port_size.x) / 2.0;

    let actual_min_x = f64::min(min_x, port_position.x);
    let actual_max_x = f64::max(max_x, port_position.x + port_size.x);

    if port_label_cell_rect.x < actual_min_x {
        port_label_cell_rect.x = actual_min_x;
    } else if port_label_cell_rect.x + port_label_cell_rect.width > actual_max_x {
        port_label_cell_rect.x = actual_max_x - port_label_cell_rect.width;
    }
}

fn simple_outside_port_label_placement(a: &Arena, nc: &mut NodeContext, port_side: PortSide) {
    let mut place_first_port_differently =
        is_first_outside_port_label_placed_differently(nc, port_side);
    let always_above = nc
        .port_labels_placement
        .contains(PortLabelPlacement::AlwaysOtherSameSide);
    let spacing_h = nc.port_label_spacing_horizontal;
    let spacing_v = nc.port_label_spacing_vertical;
    let treat_as_group = nc.port_labels_treat_as_group;

    for i in nc.port_contexts_on(port_side) {
        let Some(cell) = label_cell_with_labels(nc, i) else {
            continue;
        };
        let port = nc.port_contexts[i].port.element;
        let labels_next_to_port = nc.port_contexts[i].labels_next_to_port;
        let port_size = a[port].size;
        let first_label_height = a[nc.cells.label(cell).labels[0]].size.y;

        let mut r = nc.cells[cell].cell_rectangle;
        r.width = nc.cells.minimum_width(cell);
        r.height = nc.cells.minimum_height(cell);

        let (h, v);
        match port_side {
            PortSide::North | PortSide::South => {
                if labels_next_to_port {
                    r.x = (port_size.x - r.width) / 2.0;
                    h = HorizontalLabelAlignment::Center;
                } else if place_first_port_differently || always_above {
                    r.x = -r.width - spacing_h;
                    h = HorizontalLabelAlignment::Right;
                } else {
                    r.x = port_size.x + spacing_h;
                    h = HorizontalLabelAlignment::Left;
                }
                if port_side == PortSide::North {
                    r.y = -r.height - spacing_v;
                    v = VerticalLabelAlignment::Bottom;
                } else {
                    r.y = port_size.y + spacing_v;
                    v = VerticalLabelAlignment::Top;
                }
            }
            PortSide::East | PortSide::West => {
                if labels_next_to_port {
                    let label_height = if treat_as_group {
                        r.height
                    } else {
                        first_label_height
                    };
                    r.y = (port_size.y - label_height) / 2.0;
                    v = VerticalLabelAlignment::Center;
                } else if place_first_port_differently || always_above {
                    r.y = -r.height - spacing_v;
                    v = VerticalLabelAlignment::Bottom;
                } else {
                    r.y = port_size.y + spacing_v;
                    v = VerticalLabelAlignment::Top;
                }
                if port_side == PortSide::East {
                    r.x = port_size.x + spacing_h;
                    h = HorizontalLabelAlignment::Left;
                } else {
                    r.x = -r.width - spacing_h;
                    h = HorizontalLabelAlignment::Right;
                }
            }
            PortSide::Undefined => unreachable!(),
        }
        nc.cells[cell].cell_rectangle = r;
        nc.cells.label_mut(cell).horizontal_alignment = h;
        nc.cells.label_mut(cell).vertical_alignment = v;

        // The next port definitely doesn't have special needs anymore
        place_first_port_differently = false;
    }
}

fn constrained_outside_port_label_placement(a: &Arena, nc: &mut NodeContext, port_side: PortSide) {
    let port_contexts = nc.port_contexts_on(port_side);

    if port_contexts.len() <= 2 || port_side == PortSide::East || port_side == PortSide::West {
        simple_outside_port_label_placement(a, nc, port_side);
        return;
    }

    let mut port_with_special_needs = nc
        .port_labels_placement
        .contains(PortLabelPlacement::SpaceEfficient);

    let overlap_removal_direction = if port_side == PortSide::North {
        OverlapRemovalDirection::Up
    } else {
        OverlapRemovalDirection::Down
    };
    let vertical_label_alignment = if port_side == PortSide::North {
        VerticalLabelAlignment::Bottom
    } else {
        VerticalLabelAlignment::Top
    };

    let mut overlap_remover =
        RectangleStripOverlapRemover::create_for_direction(overlap_removal_direction).with_gap(
            nc.port_label_spacing_vertical,
            nc.port_label_spacing_horizontal,
        );

    let mut start_coordinate = if port_side == PortSide::North {
        f64::INFINITY
    } else {
        f64::NEG_INFINITY
    };

    let mut added = Vec::new();
    for &i in &port_contexts {
        let Some(cell) = label_cell_with_labels(nc, i) else {
            continue;
        };
        let port = nc.port_contexts[i].port.element;
        let port_size = a[port].size;
        let port_position = nc.port_contexts[i].port_position;

        let min_width = nc.cells.minimum_width(cell);
        let mut r = nc.cells[cell].cell_rectangle;
        r.width = min_width;
        r.height = nc.cells.minimum_height(cell);

        if port_with_special_needs {
            r.x = port_position.x - min_width - nc.port_label_spacing_horizontal;
            port_with_special_needs = false;
        } else {
            r.x = port_position.x + port_size.x + nc.port_label_spacing_horizontal;
        }

        nc.cells.label_mut(cell).vertical_alignment = vertical_label_alignment;
        nc.cells.label_mut(cell).horizontal_alignment = HorizontalLabelAlignment::Right;
        nc.cells[cell].cell_rectangle = r;

        overlap_remover.add_rectangle(r);
        added.push(cell);

        start_coordinate = if port_side == PortSide::North {
            start_coordinate.min(port_position.y)
        } else {
            start_coordinate.max(port_position.y + port_size.y)
        };
    }

    start_coordinate += if port_side == PortSide::North {
        -nc.port_label_spacing_vertical
    } else {
        nc.port_label_spacing_vertical
    };

    let mut overlap_remover = overlap_remover.with_start_coordinate(start_coordinate);
    overlap_remover.remove_overlaps();
    for (cell, r) in added.into_iter().zip(overlap_remover.rectangles()) {
        nc.cells[cell].cell_rectangle = r;
    }

    for &i in &port_contexts {
        let Some(cell) = label_cell_with_labels(nc, i) else {
            continue;
        };
        let port_position = nc.port_contexts[i].port_position;
        let r = &mut nc.cells[cell].cell_rectangle;
        r.x -= port_position.x;
        r.y -= port_position.y;
    }
}
