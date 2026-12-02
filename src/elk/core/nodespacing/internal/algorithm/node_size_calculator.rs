//! `NodeSizeCalculator`.

use super::node_label_and_size_utilities::{are_size_constraints_fixed, get_minimum_node_size};
use crate::elk::core::nodespacing::internal::node_context::NodeContext;
use crate::elk::layered::graph::Arena;
use crate::elk::layered::options::{PortConstraints, PortSide, SizeConstraint, SizeOptions};
use crate::elk::layered::props::NodeSizeFixedGraphSize;

/// `node.getGraph().getProperty(NODE_SIZE_FIXED_GRAPH_SIZE)`.
fn fixed_graph_size(a: &Arena, nc: &NodeContext) -> bool {
    nc.node
        .graph_property::<NodeSizeFixedGraphSize>(a)
        .expect("node without parent graph")
}

/// `setNodeWidth(nodeContext)`.
pub(crate) fn set_node_width(a: &mut Arena, nc: &mut NodeContext) {
    let width;

    if are_size_constraints_fixed(nc) {
        width = nc.node_size.x;
    } else {
        let mut w = if nc.topdown_layout {
            f64::max(nc.node_size.x, nc.cells.minimum_width(nc.node_container))
        } else {
            nc.cells.minimum_width(nc.node_container)
        };

        if nc.size_constraints.contains(SizeConstraint::NodeLabels)
            && !nc
                .size_options
                .contains(SizeOptions::OutsideNodeLabelsOverhang)
        {
            w = f64::max(
                w,
                nc.cells
                    .minimum_width(nc.outside_node_label_container(PortSide::North)),
            );
            w = f64::max(
                w,
                nc.cells
                    .minimum_width(nc.outside_node_label_container(PortSide::South)),
            );
        }

        if let Some(min_node_size) = get_minimum_node_size(a, nc) {
            w = f64::max(w, min_node_size.x);
        }
        width = w;
    }

    if fixed_graph_size(a, nc) {
        nc.node_size.x = f64::max(nc.node_size.x, width);
    } else {
        nc.node_size.x = width;
    }

    let container = nc.node_container;
    let rect = &mut nc.cells[container].cell_rectangle;
    rect.x = 0.0;
    rect.width = width;
    nc.cells.layout_children_horizontally(container);
}

/// `setNodeHeight(nodeContext)`.
pub(crate) fn set_node_height(a: &mut Arena, nc: &mut NodeContext) {
    let height;

    if are_size_constraints_fixed(nc) {
        height = nc.node_size.y;
    } else {
        let mut h = if nc.topdown_layout {
            f64::max(nc.node_size.y, nc.cells.minimum_height(nc.node_container))
        } else {
            nc.cells.minimum_height(nc.node_container)
        };

        if nc.size_constraints.contains(SizeConstraint::NodeLabels)
            && !nc
                .size_options
                .contains(SizeOptions::OutsideNodeLabelsOverhang)
        {
            h = f64::max(
                h,
                nc.cells
                    .minimum_height(nc.outside_node_label_container(PortSide::East)),
            );
            h = f64::max(
                h,
                nc.cells
                    .minimum_height(nc.outside_node_label_container(PortSide::West)),
            );
        }

        if let Some(min_node_size) = get_minimum_node_size(a, nc) {
            h = f64::max(h, min_node_size.y);
        }

        if nc.size_constraints.contains(SizeConstraint::Ports)
            && (nc.port_constraints == PortConstraints::FixedRatio
                || nc.port_constraints == PortConstraints::FixedPos)
        {
            h = f64::max(
                h,
                nc.cells
                    .minimum_height(nc.inside_port_label_cell(PortSide::East)),
            );
            h = f64::max(
                h,
                nc.cells
                    .minimum_height(nc.inside_port_label_cell(PortSide::West)),
            );
        }
        height = h;
    }

    if fixed_graph_size(a, nc) {
        nc.node_size.y = f64::max(nc.node_size.y, height);
    } else {
        nc.node_size.y = height;
    }

    let container = nc.node_container;
    let rect = &mut nc.cells[container].cell_rectangle;
    rect.y = 0.0;
    rect.height = height;
    nc.cells.layout_children_vertically(container);
}
