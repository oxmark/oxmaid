//! `VerticalPortPlacementSizeCalculator`: the height required by the
//! eastern and western ports.

use super::horizontal_port_placement_size_calculator::min_size_required_to_respect_spacing;
use super::node_label_and_size_utilities::get_labels_bounds;
use crate::elk::core::nodespacing::internal::node_context::{
    port_label_placement_is_fixed, NodeContext,
};
use crate::elk::layered::graph::Arena;
use crate::elk::layered::options::{
    PortAlignment, PortConstraints, PortLabelPlacement, PortSide, SizeConstraint, SizeOptions,
};
use crate::elk::layered::props::PortRatioOrPosition;

/// `calculateVerticalPortPlacementSize(nodeContext)`.
pub(crate) fn calculate_vertical_port_placement_size(a: &Arena, nc: &mut NodeContext) {
    match nc.port_constraints {
        PortConstraints::FixedPos => {
            calculate_vertical_node_size_required_by_fixed_pos_ports(a, nc, PortSide::East);
            calculate_vertical_node_size_required_by_fixed_pos_ports(a, nc, PortSide::West);
        }
        PortConstraints::FixedRatio => {
            calculate_vertical_node_size_required_by_fixed_ratio_ports(a, nc, PortSide::East);
            calculate_vertical_node_size_required_by_fixed_ratio_ports(a, nc, PortSide::West);
        }
        _ => {
            calculate_vertical_node_size_required_by_free_ports(a, nc, PortSide::East);
            calculate_vertical_node_size_required_by_free_ports(a, nc, PortSide::West);
        }
    }
}

fn calculate_vertical_node_size_required_by_fixed_pos_ports(
    a: &Arena,
    nc: &mut NodeContext,
    port_side: PortSide,
) {
    let mut bottommost_port_border: f64 = 0.0;
    for i in nc.port_contexts_on(port_side) {
        let pc = &nc.port_contexts[i];
        bottommost_port_border =
            bottommost_port_border.max(pc.port_position.y + a[pc.port.element].size.y);
    }

    let cell = nc.inside_port_label_cell(port_side);
    nc.cells[cell].padding.top = 0.0;
    nc.cells.atomic_mut(cell).minimum_content_area_size.y = bottommost_port_border;
}

fn calculate_vertical_node_size_required_by_fixed_ratio_ports(
    a: &Arena,
    nc: &mut NodeContext,
    port_side: PortSide,
) {
    let cell = nc.inside_port_label_cell(port_side);

    let port_contexts = nc.port_contexts_on(port_side);
    if port_contexts.is_empty() {
        nc.cells[cell].padding.top = 0.0;
        nc.cells[cell].padding.bottom = 0.0;
        return;
    }

    let port_labels_inside = nc
        .port_labels_placement
        .contains(PortLabelPlacement::Inside);
    let mut min_height: f64 = 0.0;

    if nc.size_constraints.contains(SizeConstraint::PortLabels) {
        setup_port_margins(a, nc, port_side);
    }

    let mut previous_port_context: Option<usize> = None;
    let mut previous_port_ratio = 0.0;
    let mut previous_port_height = 0.0;

    for &current in &port_contexts {
        let current_port = nc.port_contexts[current].port.element;
        let current_port_ratio = a[current_port].props.get::<PortRatioOrPosition>();
        let current_port_height = a[current_port].size.y;

        match previous_port_context {
            None => {
                if nc.surrounding_port_margins.top > 0.0 {
                    min_height = min_height.max(min_size_required_to_respect_spacing(
                        nc.surrounding_port_margins.top + nc.port_contexts[current].port_margin.top,
                        0.0,
                        current_port_ratio,
                    ));
                }
            }
            Some(previous) => {
                let required_space = previous_port_height
                    + nc.port_contexts[previous].port_margin.bottom
                    + nc.port_port_spacing
                    + nc.port_contexts[current].port_margin.top;
                min_height = min_height.max(min_size_required_to_respect_spacing(
                    required_space,
                    previous_port_ratio,
                    current_port_ratio,
                ));
            }
        }

        previous_port_context = Some(current);
        previous_port_ratio = current_port_ratio;
        previous_port_height = current_port_height;
    }

    if nc.surrounding_port_margins.bottom > 0.0 {
        let mut required_space = previous_port_height + nc.surrounding_port_margins.bottom;
        if port_labels_inside {
            required_space += nc.port_contexts[previous_port_context.unwrap()]
                .port_margin
                .bottom;
        }
        min_height = min_height.max(min_size_required_to_respect_spacing(
            required_space,
            previous_port_ratio,
            1.0,
        ));
    }

    nc.cells[cell].padding.top = 0.0;
    nc.cells.atomic_mut(cell).minimum_content_area_size.y = min_height;
}

fn calculate_vertical_node_size_required_by_free_ports(
    a: &Arena,
    nc: &mut NodeContext,
    port_side: PortSide,
) {
    let cell = nc.inside_port_label_cell(port_side);

    if nc.port_contexts_on(port_side).is_empty() {
        nc.cells[cell].padding.top = 0.0;
        nc.cells[cell].padding.bottom = 0.0;
        return;
    }

    nc.cells[cell].padding.top = nc.surrounding_port_margins.top;
    nc.cells[cell].padding.bottom = nc.surrounding_port_margins.bottom;

    if nc.size_constraints.contains(SizeConstraint::PortLabels) {
        setup_port_margins(a, nc, port_side);
    }

    let mut height = port_height_plus_port_port_spacing(a, nc, port_side);

    if nc.get_port_alignment(a, port_side) == PortAlignment::Distributed {
        height += 2.0 * nc.port_port_spacing;
    }

    nc.cells.atomic_mut(cell).minimum_content_area_size.y = height;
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

    compute_vertical_port_margins(a, nc, port_side, port_labels_outside);

    let mut topmost = None;
    let mut bottommost = None;

    if port_labels_outside {
        let t = port_contexts[0];
        let b = *port_contexts.last().unwrap();
        topmost = Some(t);
        bottommost = Some(b);

        nc.port_contexts[t].port_margin.top = 0.0;
        nc.port_contexts[b].port_margin.bottom = 0.0;

        if space_efficient_port_labels && !nc.port_contexts[t].labels_next_to_port {
            nc.port_contexts[t].port_margin.bottom = 0.0;
        }
    }

    if uniform_port_spacing {
        unify_port_margins(nc, &port_contexts);
        if port_labels_outside {
            nc.port_contexts[topmost.unwrap()].port_margin.top = 0.0;
            nc.port_contexts[bottommost.unwrap()].port_margin.bottom = 0.0;
        }
    }
}

fn compute_vertical_port_margins(
    a: &Arena,
    nc: &mut NodeContext,
    port_side: PortSide,
    _port_labels_outside: bool,
) {
    for i in nc.port_contexts_on(port_side) {
        let label_cell = nc.port_contexts[i].port_label_cell;
        let label_height = match label_cell {
            Some(cell) => nc.cells.minimum_height(cell),
            None => 0.0,
        };
        let port = nc.port_contexts[i].port.element;
        let label_spacing = nc.port_label_spacing_vertical;
        let treat_as_group = nc.port_labels_treat_as_group;
        let fixed = port_label_placement_is_fixed(nc.port_labels_placement);
        let cell_labels = label_cell
            .map(|c| nc.cells.label(c).labels.clone())
            .unwrap_or_default();
        let pc = &mut nc.port_contexts[i];

        if label_height > 0.0 {
            if pc.labels_next_to_port {
                let port_height = a[port].size.y;
                if label_height > port_height {
                    if treat_as_group || cell_labels.len() == 1 {
                        let overhang = (label_height - port_height) / 2.0;
                        pc.port_margin.top = overhang;
                        pc.port_margin.bottom = overhang;
                    } else {
                        let first_label_height = a[cell_labels[0]].size.y;
                        let first_label_overhang = (first_label_height - port_height) / 2.0;
                        pc.port_margin.top = f64::max(0.0, first_label_overhang);
                        pc.port_margin.bottom = label_height - first_label_overhang - port_height;
                    }
                }
            } else {
                pc.port_margin.bottom = label_spacing + label_height;
            }
        } else if fixed {
            let labels_bounds = get_labels_bounds(a, port);
            if labels_bounds.y < 0.0 {
                pc.port_margin.top = -labels_bounds.y;
            }
            if labels_bounds.y + labels_bounds.height > a[port].size.y {
                pc.port_margin.bottom = labels_bounds.y + labels_bounds.height - a[port].size.y;
            }
        }
    }
}

fn unify_port_margins(nc: &mut NodeContext, port_contexts: &[usize]) {
    let mut max_top: f64 = 0.0;
    let mut max_bottom: f64 = 0.0;
    for &i in port_contexts {
        max_top = max_top.max(nc.port_contexts[i].port_margin.top);
        max_bottom = max_bottom.max(nc.port_contexts[i].port_margin.bottom);
    }
    for &i in port_contexts {
        nc.port_contexts[i].port_margin.top = max_top;
        nc.port_contexts[i].port_margin.bottom = max_bottom;
    }
}

fn port_height_plus_port_port_spacing(a: &Arena, nc: &NodeContext, port_side: PortSide) -> f64 {
    let mut result = 0.0;
    let port_contexts = nc.port_contexts_on(port_side);
    for (k, &i) in port_contexts.iter().enumerate() {
        let pc = &nc.port_contexts[i];
        result += pc.port_margin.top + a[pc.port.element].size.y + pc.port_margin.bottom;
        if k + 1 < port_contexts.len() {
            result += nc.port_port_spacing;
        }
    }
    result
}
