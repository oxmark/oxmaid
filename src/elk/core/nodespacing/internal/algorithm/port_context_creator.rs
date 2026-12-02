//! `PortContextCreator`.

use crate::elk::core::nodespacing::internal::node_context::{
    port_label_placement_is_fixed, NodeContext,
};
use crate::elk::core::nodespacing::internal::port_context::PortContext;
use crate::elk::core::nodespacing::l_graph_adapters::LPortAdapter;
use crate::elk::layered::graph::Arena;
use crate::elk::layered::options::{PortLabelPlacement, PortSide};

/// `createPortContexts(nodeContext, ignoreInsidePortLabels)`: also assigns
/// the ports' volatile ids.
pub(crate) fn create_port_contexts(
    a: &mut Arena,
    nc: &mut NodeContext,
    ignore_inside_port_labels: bool,
) {
    let im_port_labels = !ignore_inside_port_labels
        || !nc
            .port_labels_placement
            .contains(PortLabelPlacement::Inside);

    let mut volatile_id = 0;
    for port in nc.node.get_ports(a) {
        if port.get_side(a) == PortSide::Undefined {
            panic!(
                "Label and node size calculator can only be used with ports that have port sides assigned."
            );
        }
        a[port.element].id = volatile_id;
        volatile_id += 1;
        create_port_context(a, nc, port, im_port_labels);
    }
}

fn create_port_context(a: &Arena, nc: &mut NodeContext, port: LPortAdapter, im_port_labels: bool) {
    let mut port_context = PortContext::new(a, nc, port);

    if im_port_labels && !port_label_placement_is_fixed(nc.port_labels_placement) {
        let cell = nc.cells.new_label_cell(nc.label_label_spacing, true);
        for &label in &a[port.element].labels {
            nc.cells.add_label(cell, a, label);
        }
        port_context.port_label_cell = Some(cell);
    }

    nc.put_port_context(port_context);
}
