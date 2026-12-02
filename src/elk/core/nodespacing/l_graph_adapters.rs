//! `LGraphAdapters`: views of the layered graph for the node spacing code.
//!
//! Java's `GraphAdapter` interfaces also cover the ElkGraph; only the layered
//! graph is needed here, so the adapters are small handles over the arena.

use crate::elk::layered::graph::{Arena, EdgeId, GraphId, LabelId, NodeId, PortId};
use crate::elk::layered::options::{NodeType, PortSide};
use crate::elk::layered::props::{
    BottomComments, CompoundNode, InsideConnections, PortConstraintsProp, PortDummy, PortIndex,
    Prop, TopComments,
};

/// `LGraphAdapter`: the nodes of a layered graph, layer by layer.
#[derive(Clone, Copy)]
pub(crate) struct LGraphAdapter {
    pub element: GraphId,
    transparent_north_south_edges: bool,
    transparent_comment_nodes: bool,
    node_filter: fn(&Arena, NodeId) -> bool,
}

/// `LGraphAdapters.adapt(graph, transparentNorthSouthEdges)`.
pub(crate) fn adapt(graph: GraphId, transparent_north_south_edges: bool) -> LGraphAdapter {
    adapt_filtered(graph, transparent_north_south_edges, false, |_, _| true)
}

/// `LGraphAdapters.adapt(graph, transparentNorthSouthEdges, transparentCommentNodes, nodeFilter)`.
pub(crate) fn adapt_filtered(
    graph: GraphId,
    transparent_north_south_edges: bool,
    transparent_comment_nodes: bool,
    node_filter: fn(&Arena, NodeId) -> bool,
) -> LGraphAdapter {
    LGraphAdapter {
        element: graph,
        transparent_north_south_edges,
        transparent_comment_nodes,
        node_filter,
    }
}

/// `LGraphAdapters.adapt(node, transparentNorthSouthEdges)`: a node without
/// parent graph adapter.
pub(crate) fn adapt_node(node: NodeId, transparent_north_south_edges: bool) -> LNodeAdapter {
    LNodeAdapter {
        graph: None,
        element: node,
        transparent_north_south_edges,
    }
}

impl LGraphAdapter {
    /// `getProperty` on the graph.
    pub fn get_property<P: Prop>(&self, a: &Arena) -> P::T {
        a[self.element].props.get::<P>()
    }

    /// `getNodes()`: layerless nodes are ignored.
    pub fn get_nodes(&self, a: &Arena) -> Vec<LNodeAdapter> {
        let mut node_adapters = Vec::new();
        for &l in &a[self.element].layers {
            for &n in &a[l].nodes {
                if (self.node_filter)(a, n) {
                    node_adapters.push(LNodeAdapter {
                        graph: Some(self.element),
                        element: n,
                        transparent_north_south_edges: self.transparent_north_south_edges,
                    });

                    if self.transparent_comment_nodes {
                        if let Some(comments) = a[n].props.get_ref::<TopComments>() {
                            for &comment in comments.iter().flatten() {
                                node_adapters.push(LNodeAdapter {
                                    graph: Some(self.element),
                                    element: comment,
                                    transparent_north_south_edges: false,
                                });
                            }
                        }
                        if let Some(comments) = a[n].props.get_ref::<BottomComments>() {
                            for &comment in comments.iter().flatten() {
                                node_adapters.push(LNodeAdapter {
                                    graph: Some(self.element),
                                    element: comment,
                                    transparent_north_south_edges: false,
                                });
                            }
                        }
                    }
                }
            }
        }
        node_adapters
    }
}

/// `LNodeAdapter`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct LNodeAdapter {
    /// The parent graph adapter's graph (`getGraph()`), if any.
    pub graph: Option<GraphId>,
    pub element: NodeId,
    transparent_north_south_edges: bool,
}

impl LNodeAdapter {
    /// `getLabels()`.
    pub fn get_labels(&self, a: &Arena) -> Vec<LabelId> {
        a[self.element].labels.clone()
    }

    /// `getPorts()`.
    pub fn get_ports(&self, a: &Arena) -> Vec<LPortAdapter> {
        a[self.element]
            .ports
            .iter()
            .map(|&p| LPortAdapter {
                element: p,
                transparent_north_south_edges: self.transparent_north_south_edges,
            })
            .collect()
    }

    /// `getIncomingEdges()`: nodes have no directly connected edges.
    pub fn get_incoming_edges(&self, _a: &Arena) -> Vec<EdgeId> {
        Vec::new()
    }

    /// `getOutgoingEdges()`: nodes have no directly connected edges.
    pub fn get_outgoing_edges(&self, _a: &Arena) -> Vec<EdgeId> {
        Vec::new()
    }

    /// `sortPortList()` with the default port comparator.
    pub fn sort_port_list(&self, a: &mut Arena) {
        if a[self.element]
            .props
            .get::<PortConstraintsProp>()
            .is_order_fixed()
        {
            let mut ports = std::mem::take(&mut a[self.element].ports);
            ports.sort_by(|&p1, &p2| compare_ports(a, p1, p2));
            a[self.element].ports = ports;
        }
    }

    /// `isCompoundNode()`.
    pub fn is_compound_node(&self, a: &Arena) -> bool {
        a[self.element].props.get::<CompoundNode>()
    }

    /// `getProperty(prop)` on the parent graph adapter, if there is one.
    pub fn graph_property<P: Prop>(&self, a: &Arena) -> Option<P::T> {
        self.graph.map(|g| a[g].props.get::<P>())
    }
}

/// `LPortAdapter`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct LPortAdapter {
    pub element: PortId,
    transparent_north_south_edges: bool,
}

impl LPortAdapter {
    /// `getSide()`.
    pub fn get_side(&self, a: &Arena) -> PortSide {
        a[self.element].side
    }

    /// `getIncomingEdges()`.
    ///
    /// Java also adds the incoming edges of the port's `SelfLoopPort` when the
    /// node holds a `SELF_LOOP_HOLDER`; that structure is not ported here.
    pub fn get_incoming_edges(&self, a: &Arena) -> Vec<EdgeId> {
        let node = a.port_node(self.element);
        if self.transparent_north_south_edges && a[node].ty == NodeType::NorthSouthPort {
            return Vec::new();
        }
        let mut edges = a[self.element].incoming.clone();
        if self.transparent_north_south_edges {
            if let Some(Some(port_dummy)) = a[self.element].props.get_ref::<PortDummy>() {
                edges.extend(a.incoming_edges(*port_dummy));
            }
        }
        edges
    }

    /// `getOutgoingEdges()`; see [`get_incoming_edges`](Self::get_incoming_edges).
    pub fn get_outgoing_edges(&self, a: &Arena) -> Vec<EdgeId> {
        let node = a.port_node(self.element);
        if self.transparent_north_south_edges && a[node].ty == NodeType::NorthSouthPort {
            return Vec::new();
        }
        let mut edges = a[self.element].outgoing.clone();
        if self.transparent_north_south_edges {
            if let Some(Some(port_dummy)) = a[self.element].props.get_ref::<PortDummy>() {
                edges.extend(a.outgoing_edges(*port_dummy));
            }
        }
        edges
    }

    /// `hasCompoundConnections()`.
    pub fn has_compound_connections(&self, a: &Arena) -> bool {
        a[self.element].props.get::<InsideConnections>()
    }
}

/// `LGraphAdapters.PortComparator`: by side, then by port index, then by
/// position (clockwise).
pub(crate) fn compare_ports(a: &Arena, port1: PortId, port2: PortId) -> std::cmp::Ordering {
    let (p1, p2) = (&a[port1], &a[port2]);
    let ordinal_difference = p1.side as i32 - p2.side as i32;
    if ordinal_difference != 0 {
        return ordinal_difference.cmp(&0);
    }

    let index1 = p1.props.get::<PortIndex>();
    let index2 = p2.props.get::<PortIndex>();
    if let (Some(i1), Some(i2)) = (index1, index2) {
        let index_difference = i1.wrapping_sub(i2);
        if index_difference != 0 {
            return index_difference.cmp(&0);
        }
    }

    let cmp = |x: f64, y: f64| x.total_cmp(&y);
    match p1.side {
        PortSide::North => cmp(p1.pos.x, p2.pos.x),
        PortSide::East => cmp(p1.pos.y, p2.pos.y),
        PortSide::South => cmp(p2.pos.x, p1.pos.x),
        PortSide::West => cmp(p2.pos.y, p1.pos.y),
        PortSide::Undefined => panic!("Port side is undefined"),
    }
}
