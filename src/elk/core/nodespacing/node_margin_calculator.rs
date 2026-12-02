//! `NodeMarginCalculator`: computes node margins from the node's labels,
//! ports, port labels and edge head and tail labels.

use super::internal::node_context::get_cloneable;
use super::l_graph_adapters::{LGraphAdapter, LNodeAdapter, LPortAdapter};
use crate::elk::layered::graph::{Arena, EdgeId};
use crate::elk::layered::options::{EdgeLabelPlacement, PortLabelPlacement, PortSide};
use crate::elk::layered::props::{EdgeLabelsPlacement, PortLabelsPlacement, SpacingLabelNode};
use crate::elk::math::{ElkRectangle, KVector, Spacing};

/// `NodeMarginCalculator`.
pub(crate) struct NodeMarginCalculator {
    include_labels: bool,
    include_ports: bool,
    include_port_labels: bool,
    include_edge_head_tail_labels: bool,
    adapter: LGraphAdapter,
}

impl NodeMarginCalculator {
    pub(crate) fn new(adapter: LGraphAdapter) -> Self {
        NodeMarginCalculator {
            include_labels: true,
            include_ports: true,
            include_port_labels: true,
            include_edge_head_tail_labels: true,
            adapter,
        }
    }

    /// `excludeLabels()`.
    pub fn exclude_labels(mut self) -> Self {
        self.include_labels = false;
        self
    }

    /// `excludePorts()`.
    pub fn exclude_ports(mut self) -> Self {
        self.include_ports = false;
        self
    }

    /// `excludePortLabels()`.
    pub fn exclude_port_labels(mut self) -> Self {
        self.include_port_labels = false;
        self
    }

    /// `excludeEdgeHeadTailLabels()`.
    pub fn exclude_edge_head_tail_labels(mut self) -> Self {
        self.include_edge_head_tail_labels = false;
        self
    }

    /// `process()`: computes the margins of all nodes.
    pub fn process(&self, a: &mut Arena) {
        let spacing = self.adapter.get_property::<SpacingLabelNode>(a);
        for node in self.adapter.get_nodes(a) {
            self.process_node_with(a, node, spacing);
        }
    }

    /// `processNode(node)`.
    pub fn process_node(&self, a: &mut Arena, node: LNodeAdapter) {
        let spacing = self.adapter.get_property::<SpacingLabelNode>(a);
        self.process_node_with(a, node, spacing);
    }

    fn process_node_with(&self, a: &mut Arena, node: LNodeAdapter, label_spacing: f64) {
        let n = node.element;
        let node_pos = a[n].pos;
        let node_size = a[n].size;
        let mut bounding_box = ElkRectangle::new(node_pos.x, node_pos.y, node_size.x, node_size.y);
        let mut element_box = ElkRectangle::default();

        if self.include_labels {
            for label in node.get_labels(a) {
                let l = &a[label];
                element_box.x = l.pos.x + node_pos.x;
                element_box.y = l.pos.y + node_pos.y;
                element_box.width = l.size.x;
                element_box.height = l.size.y;
                bounding_box.union(&element_box);
            }
        }

        for port in node.get_ports(a) {
            let p = &a[port.element];
            let port_x = p.pos.x + node_pos.x;
            let port_y = p.pos.y + node_pos.y;

            if self.include_ports {
                element_box.x = port_x;
                element_box.y = port_y;
                element_box.width = p.size.x;
                element_box.height = p.size.y;
                bounding_box.union(&element_box);
            }

            if self.include_port_labels {
                for &label in &p.labels {
                    let l = &a[label];
                    element_box.x = l.pos.x + port_x;
                    element_box.y = l.pos.y + port_y;
                    element_box.width = l.size.x;
                    element_box.height = l.size.y;
                    bounding_box.union(&element_box);
                }
            }

            if self.include_edge_head_tail_labels {
                let mut required_port_label_space = KVector::new(-label_spacing, -label_spacing);

                if get_cloneable::<PortLabelsPlacement>(&mut a[n].props)
                    .contains(PortLabelPlacement::Outside)
                {
                    for &label in &a[port.element].labels {
                        required_port_label_space.x += a[label].size.x + label_spacing;
                        required_port_label_space.y += a[label].size.y + label_spacing;
                    }
                }

                required_port_label_space.x = f64::max(required_port_label_space.x, 0.0);
                required_port_label_space.y = f64::max(required_port_label_space.y, 0.0);

                self.process_edge_head_tail_labels(
                    a,
                    &mut bounding_box,
                    &port.get_outgoing_edges(a),
                    &port.get_incoming_edges(a),
                    node,
                    Some(port),
                    required_port_label_space,
                    label_spacing,
                );
            }
        }

        if self.include_edge_head_tail_labels {
            self.process_edge_head_tail_labels(
                a,
                &mut bounding_box,
                &node.get_outgoing_edges(a),
                &node.get_incoming_edges(a),
                node,
                None,
                KVector::default(),
                label_spacing,
            );
        }

        // Reset the margin (guard against very small negative values, see #616)
        let margin = Spacing {
            top: f64::max(0.0, node_pos.y - bounding_box.y),
            bottom: f64::max(
                0.0,
                bounding_box.y + bounding_box.height - (node_pos.y + node_size.y),
            ),
            left: f64::max(0.0, node_pos.x - bounding_box.x),
            right: f64::max(
                0.0,
                bounding_box.x + bounding_box.width - (node_pos.x + node_size.x),
            ),
        };
        a[n].margin = margin;
    }

    #[allow(clippy::too_many_arguments)]
    fn process_edge_head_tail_labels(
        &self,
        a: &Arena,
        bounding_box: &mut ElkRectangle,
        outgoing_edges: &[EdgeId],
        incoming_edges: &[EdgeId],
        node: LNodeAdapter,
        port: Option<LPortAdapter>,
        port_label_space: KVector,
        label_spacing: f64,
    ) {
        let mut label_box = ElkRectangle::default();

        for &edge in outgoing_edges {
            for &label in &a[edge].labels {
                if a[label].props.get::<EdgeLabelsPlacement>() == EdgeLabelPlacement::Tail {
                    compute_label_box(
                        a,
                        &mut label_box,
                        label,
                        false,
                        node,
                        port,
                        port_label_space,
                        label_spacing,
                    );
                    bounding_box.union(&label_box);
                }
            }
        }

        for &edge in incoming_edges {
            for &label in &a[edge].labels {
                if a[label].props.get::<EdgeLabelsPlacement>() == EdgeLabelPlacement::Head {
                    compute_label_box(
                        a,
                        &mut label_box,
                        label,
                        true,
                        node,
                        port,
                        port_label_space,
                        label_spacing,
                    );
                    bounding_box.union(&label_box);
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn compute_label_box(
    a: &Arena,
    label_box: &mut ElkRectangle,
    label: crate::elk::layered::graph::LabelId,
    incoming_edge: bool,
    node: LNodeAdapter,
    port: Option<LPortAdapter>,
    port_label_space: KVector,
    label_spacing: f64,
) {
    let n = &a[node.element];
    let label_size = a[label].size;
    label_box.x = n.pos.x;
    label_box.y = n.pos.y;
    if let Some(port) = port {
        label_box.x += a[port.element].pos.x;
        label_box.y += a[port.element].pos.y;
    }

    label_box.width = label_size.x;
    label_box.height = label_size.y;

    match port {
        None => {
            if incoming_edge {
                label_box.x -= label_spacing + label_size.x;
            } else {
                label_box.x += n.size.x + label_spacing;
            }
        }
        Some(port) => {
            let p = &a[port.element];
            match p.side {
                PortSide::Undefined | PortSide::East => {
                    label_box.x += p.size.x + label_spacing + port_label_space.x + label_spacing;
                }
                PortSide::West => {
                    label_box.x -=
                        label_spacing + port_label_space.x + label_spacing + label_size.x;
                }
                PortSide::North => {
                    label_box.x += p.size.x + label_spacing;
                    label_box.y -=
                        label_spacing + port_label_space.y + label_spacing + label_size.y;
                }
                PortSide::South => {
                    label_box.x += p.size.x + label_spacing;
                    label_box.y += p.size.y + label_spacing + port_label_space.y + label_spacing;
                }
            }
        }
    }
}
