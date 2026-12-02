//! `NodeLabelAndSizeUtilities`.

use crate::elk::core::nodespacing::internal::node_context::{
    get_cloneable, port_label_placement_is_fixed, NodeContext,
};
use crate::elk::layered::graph::{Arena, PortId};
use crate::elk::layered::options::{
    EnumSet, PortLabelPlacement, PortSide, SizeConstraint, SizeOptions,
};
use crate::elk::layered::props::{NodeSizeMinimum, NodeSizeOptions, PortBorderOffset};
use crate::elk::math::{ElkRectangle, KVector, Spacing};

/// `ElkUtil.DEFAULT_MIN_WIDTH`.
pub(crate) const DEFAULT_MIN_WIDTH: f64 = 20.0;
/// `ElkUtil.DEFAULT_MIN_HEIGHT`.
pub(crate) const DEFAULT_MIN_HEIGHT: f64 = 20.0;

/// `setupMinimumClientAreaSize(nodeContext)`.
pub(crate) fn setup_minimum_client_area_size(a: &mut Arena, nc: &mut NodeContext) {
    if let Some(min_size) = get_minimum_client_area_size(a, nc) {
        let container = nc.inside_node_label_container();
        nc.cells.grid_mut(container).center_cell_minimum_size = Some(min_size);
    }
}

/// `setupNodePaddingForPortsWithOffset(nodeContext)`.
pub(crate) fn setup_node_padding_for_ports_with_offset(a: &mut Arena, nc: &mut NodeContext) {
    let mut node_cell_padding = nc.cells[nc.node_container].padding;

    for pc in &nc.port_contexts {
        let port = pc.port.element;
        // If the port extends into the node, ensure the inside port space is enough
        let mut port_border_offset = 0.0;
        if a[port].props.has::<PortBorderOffset>() {
            port_border_offset = a[port].props.get::<PortBorderOffset>();
            if port_border_offset < 0.0 {
                match pc.side {
                    PortSide::North => {
                        node_cell_padding.top = f64::max(node_cell_padding.top, -port_border_offset)
                    }
                    PortSide::South => {
                        node_cell_padding.bottom =
                            f64::max(node_cell_padding.bottom, -port_border_offset)
                    }
                    PortSide::East => {
                        node_cell_padding.right =
                            f64::max(node_cell_padding.right, -port_border_offset)
                    }
                    PortSide::West => {
                        node_cell_padding.left =
                            f64::max(node_cell_padding.left, -port_border_offset)
                    }
                    PortSide::Undefined => {}
                }
            }
        }

        if port_label_placement_is_fixed(nc.port_labels_placement) {
            // Ensure that the part of the fixed label, that is inside the node, has enough space.
            let inside_part = compute_inside_part(a, port, port_border_offset);
            let symmetry = !get_cloneable::<NodeSizeOptions>(&mut a[nc.node.element].props)
                .contains(SizeOptions::Asymmetrical);
            let p = &mut node_cell_padding;
            match pc.side {
                PortSide::North => {
                    let inside_part_is_bigger = inside_part > p.top;
                    p.top = f64::max(p.top, inside_part);
                    if symmetry && inside_part_is_bigger {
                        p.top = f64::max(p.top, p.bottom);
                        p.bottom = p.top + port_border_offset;
                    }
                }
                PortSide::South => {
                    let inside_part_is_bigger = inside_part > p.bottom;
                    p.bottom = f64::max(p.bottom, inside_part);
                    if symmetry && inside_part_is_bigger {
                        p.bottom = f64::max(p.bottom, p.top);
                        p.top = p.bottom + port_border_offset;
                    }
                }
                PortSide::East => {
                    let inside_part_is_bigger = inside_part > p.right;
                    p.right = f64::max(p.right, inside_part);
                    if symmetry && inside_part_is_bigger {
                        p.right = f64::max(p.left, p.right);
                        p.left = p.right + port_border_offset;
                    }
                }
                PortSide::West => {
                    let inside_part_is_bigger = inside_part > p.left;
                    p.left = f64::max(p.left, inside_part);
                    if symmetry && inside_part_is_bigger {
                        p.left = f64::max(p.left, p.right);
                        p.right = p.left + port_border_offset;
                    }
                }
                PortSide::Undefined => {}
            }
        }
    }

    nc.cells[nc.node_container].padding = node_cell_padding;
}

/// `offsetSouthernPortsByNodeSize(nodeContext)`.
pub(crate) fn offset_southern_ports_by_node_size(nc: &mut NodeContext) {
    let node_height = nc.node_size.y;
    for i in nc.port_contexts_on(PortSide::South) {
        nc.port_contexts[i].port_position.y += node_height;
    }
}

/// `setNodePadding(nodeContext)`.
pub(crate) fn set_node_padding(a: &mut Arena, nc: &NodeContext) {
    if !nc.size_options.contains(SizeOptions::ComputePadding) {
        return;
    }

    let node_rect = nc.cells[nc.node_container].cell_rectangle;
    let client_area = nc
        .cells
        .grid(nc.inside_node_label_container())
        .center_cell_rect;
    let node_padding = Spacing {
        left: client_area.x - node_rect.x,
        top: client_area.y - node_rect.y,
        right: (node_rect.x + node_rect.width) - (client_area.x + client_area.width),
        bottom: (node_rect.y + node_rect.height) - (client_area.y + client_area.height),
    };
    a[nc.node.element].padding = node_padding;
}

/// `applyStuff(nodeContext)`: applies the node size and port positions.
pub(crate) fn apply_stuff(a: &mut Arena, nc: &NodeContext) {
    nc.apply_node_size(a);
    for pc in &nc.port_contexts {
        pc.apply_port_position(a);
    }
}

/// `getMinimumClientAreaSize(nodeContext)`.
pub(crate) fn get_minimum_client_area_size(a: &mut Arena, nc: &NodeContext) -> Option<KVector> {
    if nc.size_constraints.contains(SizeConstraint::MinimumSize)
        && nc
            .size_options
            .contains(SizeOptions::MinimumSizeAccountsForPadding)
    {
        Some(get_minimum_node_or_client_area_size(a, nc))
    } else {
        None
    }
}

/// `getMinimumNodeSize(nodeContext)`.
pub(crate) fn get_minimum_node_size(a: &mut Arena, nc: &NodeContext) -> Option<KVector> {
    if nc.size_constraints.contains(SizeConstraint::MinimumSize)
        && !nc
            .size_options
            .contains(SizeOptions::MinimumSizeAccountsForPadding)
    {
        return Some(get_minimum_node_or_client_area_size(a, nc));
    }
    None
}

/// `getMinimumNodeOrClientAreaSize(nodeContext)`.
pub(crate) fn get_minimum_node_or_client_area_size(a: &mut Arena, nc: &NodeContext) -> KVector {
    let mut min_size = get_cloneable::<NodeSizeMinimum>(&mut a[nc.node.element].props);

    if nc.size_options.contains(SizeOptions::DefaultMinimumSize) {
        if min_size.x <= 0.0 {
            min_size.x = DEFAULT_MIN_WIDTH;
        }
        if min_size.y <= 0.0 {
            min_size.y = DEFAULT_MIN_HEIGHT;
        }
    }

    min_size
}

/// `areSizeConstraintsFixed(nodeContext)`.
pub(crate) fn are_size_constraints_fixed(nc: &NodeContext) -> bool {
    nc.size_constraints.is_empty()
        || nc.size_constraints == EnumSet::of(&[SizeConstraint::PortLabels])
}

/// `isFirstOutsidePortLabelPlacedDifferently(nodeContext, portSide)`.
pub(crate) fn is_first_outside_port_label_placed_differently(
    nc: &NodeContext,
    port_side: PortSide,
) -> bool {
    let port_contexts = nc.port_contexts_on(port_side);
    if port_contexts.len() >= 2 {
        let first_port = &nc.port_contexts[port_contexts[0]];
        let always_same_side = nc
            .port_labels_placement
            .contains(PortLabelPlacement::AlwaysSameSide);
        let space_efficient = nc
            .port_labels_placement
            .contains(PortLabelPlacement::SpaceEfficient);
        !first_port.labels_next_to_port
            && !always_same_side
            && (port_contexts.len() == 2 || space_efficient)
    } else {
        false
    }
}

/// `ElkUtil.getLabelsBounds(port)`.
pub(crate) fn get_labels_bounds(a: &Arena, port: PortId) -> ElkRectangle {
    let mut bounds: Option<ElkRectangle> = None;
    for &label in &a[port].labels {
        let l = &a[label];
        let current = ElkRectangle::new(l.pos.x, l.pos.y, l.size.x, l.size.y);
        match &mut bounds {
            None => bounds = Some(current),
            Some(b) => b.union(&current),
        }
    }
    bounds.unwrap_or_default()
}

/// `ElkUtil.computeInsidePart(port, portBorderOffset)`.
pub(crate) fn compute_inside_part(a: &Arena, port: PortId, port_border_offset: f64) -> f64 {
    let label_bounds = get_labels_bounds(a, port);
    let label_position = KVector::new(label_bounds.x, label_bounds.y);
    let label_size = KVector::new(label_bounds.width, label_bounds.height);
    let port_size = a[port].size;
    match a[port].side {
        PortSide::North => f64::max(
            0.0,
            label_size.y + label_position.y - (port_size.y + port_border_offset),
        ),
        PortSide::South => f64::max(0.0, -label_position.y - port_border_offset),
        PortSide::East => f64::max(0.0, -label_position.x - port_border_offset),
        PortSide::West => f64::max(
            0.0,
            label_size.x + label_position.x - (port_size.x + port_border_offset),
        ),
        PortSide::Undefined => 0.0,
    }
}
