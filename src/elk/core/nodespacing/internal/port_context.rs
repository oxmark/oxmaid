//! `PortContext`: what the node size calculation knows about a port.

use super::node_context::NodeContext;
use crate::elk::core::nodespacing::cellsystem::cell::CellId;
use crate::elk::core::nodespacing::l_graph_adapters::LPortAdapter;
use crate::elk::layered::graph::Arena;
use crate::elk::layered::options::{PortLabelPlacement, PortSide};
use crate::elk::math::{KVector, Spacing};

/// `PortContext`.
#[derive(Clone, Debug)]
pub(crate) struct PortContext {
    pub port: LPortAdapter,
    /// `port.getSide()` (constant while the context lives).
    pub side: PortSide,
    /// The port's volatile id (`port.getVolatileId()`).
    pub volatile_id: i32,
    pub port_position: KVector,
    pub labels_next_to_port: bool,
    pub port_margin: Spacing,
    pub port_label_cell: Option<CellId>,
}

impl PortContext {
    /// `new PortContext(parentNodeContext, port)`.
    pub fn new(a: &Arena, parent_node_context: &NodeContext, port: LPortAdapter) -> PortContext {
        let placement = parent_node_context.port_labels_placement;
        let port_labels_next_to_port = placement.contains(PortLabelPlacement::NextToPortIfPossible);

        let labels_next_to_port = if placement.contains(PortLabelPlacement::Inside) {
            if parent_node_context.treat_as_compound_node {
                port_labels_next_to_port && !port.has_compound_connections(a)
            } else {
                true
            }
        } else if placement.contains(PortLabelPlacement::Outside) {
            if port_labels_next_to_port {
                !(!port.get_incoming_edges(a).is_empty() || !port.get_outgoing_edges(a).is_empty())
            } else {
                false
            }
        } else {
            false
        };

        PortContext {
            port,
            side: port.get_side(a),
            volatile_id: a[port.element].id,
            port_position: a[port.element].pos,
            labels_next_to_port,
            port_margin: Spacing::default(),
            port_label_cell: None,
        }
    }

    /// `applyPortPosition()`.
    pub fn apply_port_position(&self, a: &mut Arena) {
        a[self.port.element].pos = self.port_position;
    }
}
