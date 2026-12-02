//! `HorizontalPortPlacementSizeCalculator`: the width required by the
//! northern and southern ports.

use super::node_label_and_size_utilities::get_labels_bounds;
use crate::elk::core::nodespacing::internal::node_context::{
    port_label_placement_is_fixed, NodeContext,
};
use crate::elk::layered::graph::Arena;
use crate::elk::layered::options::{
    PortAlignment, PortConstraints, PortLabelPlacement, PortSide, SizeConstraint, SizeOptions,
};
use crate::elk::layered::props::PortRatioOrPosition;

/// `calculateHorizontalPortPlacementSize(nodeContext)`.
pub(crate) fn calculate_horizontal_port_placement_size(a: &Arena, nc: &mut NodeContext) {
    match nc.port_constraints {
        PortConstraints::FixedPos => {
            calculate_horizontal_node_size_required_by_fixed_pos_ports(a, nc, PortSide::North);
            calculate_horizontal_node_size_required_by_fixed_pos_ports(a, nc, PortSide::South);
        }
        PortConstraints::FixedRatio => {
            calculate_horizontal_node_size_required_by_fixed_ratio_ports(a, nc, PortSide::North);
            calculate_horizontal_node_size_required_by_fixed_ratio_ports(a, nc, PortSide::South);
        }
        _ => {
            calculate_horizontal_node_size_required_by_free_ports(a, nc, PortSide::North);
            calculate_horizontal_node_size_required_by_free_ports(a, nc, PortSide::South);
        }
    }
}

fn calculate_horizontal_node_size_required_by_fixed_pos_ports(
    a: &Arena,
    nc: &mut NodeContext,
    port_side: PortSide,
) {
    let mut rightmost_port_border: f64 = 0.0;
    for i in nc.port_contexts_on(port_side) {
        let pc = &nc.port_contexts[i];
        rightmost_port_border =
            rightmost_port_border.max(pc.port_position.x + a[pc.port.element].size.x);
    }

    let cell = nc.inside_port_label_cell(port_side);
    nc.cells[cell].padding.left = 0.0;
    nc.cells.atomic_mut(cell).minimum_content_area_size.x = rightmost_port_border;
}

fn calculate_horizontal_node_size_required_by_fixed_ratio_ports(
    a: &Arena,
    nc: &mut NodeContext,
    port_side: PortSide,
) {
    let cell = nc.inside_port_label_cell(port_side);

    let port_contexts = nc.port_contexts_on(port_side);
    if port_contexts.is_empty() {
        nc.cells[cell].padding.left = 0.0;
        nc.cells[cell].padding.right = 0.0;
        return;
    }

    let port_labels_inside = nc
        .port_labels_placement
        .contains(PortLabelPlacement::Inside);
    let mut min_width: f64 = 0.0;

    let mut previous_port_context: Option<usize> = None;
    let mut previous_port_ratio = 0.0;
    let mut previous_port_width = 0.0;

    for &current in &port_contexts {
        let current_port = nc.port_contexts[current].port.element;
        let current_port_ratio = a[current_port].props.get::<PortRatioOrPosition>();
        let current_port_width = a[current_port].size.x;

        if nc.size_constraints.contains(SizeConstraint::PortLabels) {
            setup_port_margins(a, nc, port_side);
        }

        match previous_port_context {
            None => {
                if nc.surrounding_port_margins.left > 0.0 {
                    min_width = min_width.max(min_size_required_to_respect_spacing(
                        nc.surrounding_port_margins.left
                            + nc.port_contexts[current].port_margin.left,
                        0.0,
                        current_port_ratio,
                    ));
                }
            }
            Some(previous) => {
                let required_space = previous_port_width
                    + nc.port_contexts[previous].port_margin.right
                    + nc.port_port_spacing
                    + nc.port_contexts[current].port_margin.left;
                min_width = min_width.max(min_size_required_to_respect_spacing(
                    required_space,
                    previous_port_ratio,
                    current_port_ratio,
                ));
            }
        }

        previous_port_context = Some(current);
        previous_port_ratio = current_port_ratio;
        previous_port_width = current_port_width;
    }

    if nc.surrounding_port_margins.right > 0.0 {
        let mut required_space = previous_port_width + nc.surrounding_port_margins.right;
        if port_labels_inside {
            required_space += nc.port_contexts[previous_port_context.unwrap()]
                .port_margin
                .right;
        }
        min_width = min_width.max(min_size_required_to_respect_spacing(
            required_space,
            previous_port_ratio,
            1.0,
        ));
    }

    nc.cells[cell].padding.left = 0.0;
    nc.cells.atomic_mut(cell).minimum_content_area_size.x = min_width;
}

const EQUALITY_TOLERANCE: f64 = 0.01;

/// `minSizeRequiredToRespectSpacing(spacing, firstRatio, secondRatio)`.
pub(crate) fn min_size_required_to_respect_spacing(
    spacing: f64,
    first_ratio: f64,
    second_ratio: f64,
) -> f64 {
    // DoubleMath.fuzzyEquals
    if (first_ratio - second_ratio).abs() <= EQUALITY_TOLERANCE || first_ratio == second_ratio {
        0.0
    } else {
        spacing / (second_ratio - first_ratio)
    }
}

fn calculate_horizontal_node_size_required_by_free_ports(
    a: &Arena,
    nc: &mut NodeContext,
    port_side: PortSide,
) {
    let cell = nc.inside_port_label_cell(port_side);

    if nc.port_contexts_on(port_side).is_empty() {
        nc.cells[cell].padding.left = 0.0;
        nc.cells[cell].padding.right = 0.0;
        return;
    }

    nc.cells[cell].padding.left = nc.surrounding_port_margins.left;
    nc.cells[cell].padding.right = nc.surrounding_port_margins.right;

    if nc.size_constraints.contains(SizeConstraint::PortLabels) {
        setup_port_margins(a, nc, port_side);
    }

    let mut width = port_width_plus_port_port_spacing(a, nc, port_side);

    if nc.get_port_alignment(a, port_side) == PortAlignment::Distributed {
        width += 2.0 * nc.port_port_spacing;
    }

    nc.cells.atomic_mut(cell).minimum_content_area_size.x = width;
}

fn setup_port_margins(a: &Arena, nc: &mut NodeContext, port_side: PortSide) {
    let port_contexts = nc.port_contexts_on(port_side);
    let placement = nc.port_labels_placement;
    let port_labels_outside = placement.contains(PortLabelPlacement::Outside);
    let always_same_side = placement.contains(PortLabelPlacement::AlwaysSameSide);
    let always_same_side_above = placement.contains(PortLabelPlacement::AlwaysOtherSameSide);
    let space_efficient = placement.contains(PortLabelPlacement::SpaceEfficient);
    let uniform_port_spacing = nc.size_options.contains(SizeOptions::UniformPortSpacing);

    let space_efficient_port_labels = !always_same_side
        && !always_same_side_above
        && (space_efficient || port_contexts.len() == 2);

    compute_horizontal_port_margins(a, nc, port_side, port_labels_outside);

    let mut leftmost = None;
    let mut rightmost = None;

    if port_labels_outside {
        let l = port_contexts[0];
        let r = *port_contexts.last().unwrap();
        leftmost = Some(l);
        rightmost = Some(r);

        nc.port_contexts[l].port_margin.left = 0.0;
        nc.port_contexts[r].port_margin.right = 0.0;

        if space_efficient_port_labels && !nc.port_contexts[l].labels_next_to_port {
            nc.port_contexts[l].port_margin.right = 0.0;
        }
    }

    if uniform_port_spacing {
        unify_port_margins(nc, &port_contexts);
        if port_labels_outside {
            nc.port_contexts[leftmost.unwrap()].port_margin.left = 0.0;
            nc.port_contexts[rightmost.unwrap()].port_margin.right = 0.0;
        }
    }
}

fn compute_horizontal_port_margins(
    a: &Arena,
    nc: &mut NodeContext,
    port_side: PortSide,
    _port_labels_outside: bool,
) {
    for i in nc.port_contexts_on(port_side) {
        let label_width = match nc.port_contexts[i].port_label_cell {
            Some(cell) => nc.cells.minimum_width(cell),
            None => 0.0,
        };
        let port = nc.port_contexts[i].port.element;
        let label_spacing = nc.port_label_spacing_horizontal;
        let fixed = port_label_placement_is_fixed(nc.port_labels_placement);
        let pc = &mut nc.port_contexts[i];

        if label_width > 0.0 {
            if pc.labels_next_to_port {
                let port_width = a[port].size.x;
                if label_width > port_width {
                    let overhang = (label_width - port_width) / 2.0;
                    pc.port_margin.left = overhang;
                    pc.port_margin.right = overhang;
                }
            } else {
                pc.port_margin.right = label_spacing + label_width;
            }
        } else if fixed {
            let labels_bounds = get_labels_bounds(a, port);
            if labels_bounds.x < 0.0 {
                pc.port_margin.left = -labels_bounds.x;
            }
            if labels_bounds.x + labels_bounds.width > a[port].size.x {
                pc.port_margin.right = labels_bounds.x + labels_bounds.width - a[port].size.x;
            }
        }
    }
}

fn unify_port_margins(nc: &mut NodeContext, port_contexts: &[usize]) {
    let mut max_left: f64 = 0.0;
    let mut max_right: f64 = 0.0;
    for &i in port_contexts {
        max_left = max_left.max(nc.port_contexts[i].port_margin.left);
        max_right = max_right.max(nc.port_contexts[i].port_margin.right);
    }
    for &i in port_contexts {
        nc.port_contexts[i].port_margin.left = max_left;
        nc.port_contexts[i].port_margin.right = max_right;
    }
}

fn port_width_plus_port_port_spacing(a: &Arena, nc: &NodeContext, port_side: PortSide) -> f64 {
    let mut result = 0.0;
    let port_contexts = nc.port_contexts_on(port_side);
    for (k, &i) in port_contexts.iter().enumerate() {
        let pc = &nc.port_contexts[i];
        result += pc.port_margin.left + a[pc.port.element].size.x + pc.port_margin.right;
        if k + 1 < port_contexts.len() {
            result += nc.port_port_spacing;
        }
    }
    result
}
