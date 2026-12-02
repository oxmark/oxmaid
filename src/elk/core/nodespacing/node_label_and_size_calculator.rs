//! `NodeLabelAndSizeCalculator`: computes node sizes and places ports and
//! labels, through a grid-like cell system.

use super::cellsystem::ContainerArea;
use super::internal::algorithm::{
    cell_system_configurator, horizontal_port_placement_size_calculator,
    inside_port_label_cell_creator, label_placer, node_label_and_size_utilities,
    node_label_cell_creator, node_size_calculator, port_context_creator,
    port_label_placement_calculator, port_placement_calculator,
    vertical_port_placement_size_calculator,
};
use super::internal::node_context::NodeContext;
use super::l_graph_adapters::{LGraphAdapter, LNodeAdapter};
use crate::elk::layered::graph::Arena;
use crate::elk::layered::options::Direction;
use crate::elk::layered::props::DirectionProp;
use crate::elk::math::{KVector, Spacing};

/// `process(graph)`: processes all direct children of the graph.
pub(crate) fn process_graph(a: &mut Arena, graph: &LGraphAdapter) {
    for node in graph.get_nodes(a) {
        process(a, Some(graph), node, true, false);
    }
}

/// `process(graph, node, applyStuff, ignoreInsidePortLabels)`: returns the
/// node size that was or would be applied.
pub(crate) fn process(
    a: &mut Arena,
    graph: Option<&LGraphAdapter>,
    node: LNodeAdapter,
    apply_stuff: bool,
    ignore_inside_port_labels: bool,
) -> KVector {
    // PREPARATORY PREPARATIONS
    let mut nc = NodeContext::new(a, node);
    port_context_creator::create_port_contexts(a, &mut nc, ignore_inside_port_labels);

    // PHASE 1: WONDEROUS WATERFOWL (setup all cells)
    let mut horizontal_layout_mode = true;
    if let Some(graph) = graph {
        if a[graph.element].props.has::<DirectionProp>() {
            let layout_direction = graph.get_property::<DirectionProp>(a);
            horizontal_layout_mode =
                layout_direction == Direction::Undefined || layout_direction.is_horizontal();
        }
    }
    node_label_cell_creator::create_node_label_cells(a, &mut nc, false, horizontal_layout_mode);
    inside_port_label_cell_creator::create_inside_port_label_cells(&mut nc);

    // PHASE 2: DEFECTIVE DUCK (client area space and node cell padding)
    node_label_and_size_utilities::setup_minimum_client_area_size(a, &mut nc);
    node_label_and_size_utilities::setup_node_padding_for_ports_with_offset(a, &mut nc);

    // PHASE 3: SALVAGEABLE SWAN (minimum space required to place ports)
    horizontal_port_placement_size_calculator::calculate_horizontal_port_placement_size(a, &mut nc);
    vertical_port_placement_size_calculator::calculate_vertical_port_placement_size(a, &mut nc);

    // PHASE 4: DAMNABLE DUCKLING (cell system size contribution flags)
    cell_system_configurator::configure_cell_system_size_contributions(&mut nc);

    // PHASE 5: DUCK AND COVER (node width and horizontal ports)
    node_size_calculator::set_node_width(a, &mut nc);

    port_placement_calculator::place_horizontal_ports(a, &mut nc);
    port_label_placement_calculator::place_horizontal_port_labels(a, &mut nc);

    // PHASE 6: GIGANTIC GOOSE (node height and vertical ports)
    cell_system_configurator::update_vertical_inside_port_label_cell_padding(&mut nc);
    node_size_calculator::set_node_height(a, &mut nc);

    if !apply_stuff {
        return nc.node_size;
    }

    node_label_and_size_utilities::offset_southern_ports_by_node_size(&mut nc);

    port_placement_calculator::place_vertical_ports(a, &mut nc);
    port_label_placement_calculator::place_vertical_port_labels(a, &mut nc);

    // PHASE 7: THANKSGIVING (place labels and apply stuff)
    label_placer::place_labels(a, &mut nc);
    node_label_and_size_utilities::set_node_padding(a, &nc);
    node_label_and_size_utilities::apply_stuff(a, &nc);

    nc.node_size
}

/// `computeInsideNodeLabelPadding(graph, node, layoutDirection)`: the padding
/// required to place inside non-center node labels.
pub(crate) fn compute_inside_node_label_padding(
    a: &mut Arena,
    node: LNodeAdapter,
    layout_direction: Direction,
) -> Spacing {
    // Create a node context (without parent graph) and fill it with all the inside node labels
    let mut node = node;
    node.graph = None;
    let mut nc = NodeContext::new(a, node);
    node_label_cell_creator::create_node_label_cells(
        a,
        &mut nc,
        true,
        !layout_direction.is_vertical(),
    );

    let container = nc.inside_node_label_container();
    let cells = &nc.cells;
    let mut padding = Spacing::default();

    // Top
    for col in ContainerArea::VALUES {
        if let Some(label_cell) = cells.grid_get_cell(container, ContainerArea::Begin, col) {
            padding.top = f64::max(padding.top, cells.minimum_height(label_cell));
        }
    }

    // Bottom
    for col in ContainerArea::VALUES {
        if let Some(label_cell) = cells.grid_get_cell(container, ContainerArea::End, col) {
            padding.bottom = f64::max(padding.bottom, cells.minimum_height(label_cell));
        }
    }

    // Left
    for row in ContainerArea::VALUES {
        if let Some(label_cell) = cells.grid_get_cell(container, row, ContainerArea::Begin) {
            padding.left = f64::max(padding.left, cells.minimum_width(label_cell));
        }
    }

    // Right
    for row in ContainerArea::VALUES {
        if let Some(label_cell) = cells.grid_get_cell(container, row, ContainerArea::End) {
            padding.right = f64::max(padding.right, cells.minimum_width(label_cell));
        }
    }

    // Apply insets and gap where necessary
    let container_padding = cells[container].padding;
    let gap = cells.grid(container).gap;
    if padding.top > 0.0 {
        padding.top += container_padding.top;
        padding.top += gap;
    }
    if padding.bottom > 0.0 {
        padding.bottom += container_padding.bottom;
        padding.bottom += gap;
    }
    if padding.left > 0.0 {
        padding.left += container_padding.left;
        padding.left += gap;
    }
    if padding.right > 0.0 {
        padding.right += container_padding.right;
        padding.right += gap;
    }

    padding
}
