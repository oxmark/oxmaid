//! The layered graph of ELK Layered (`org.eclipse.elk.alg.layered.graph`):
//! `LGraph`, `Layer`, `LNode`, `LPort`, `LEdge` and `LLabel`, kept in one
//! [`Arena`] and addressed by ids.
//!
//! Java keeps object references in lists (a layer's nodes, a port's edges);
//! here the lists hold ids, and the arena methods named after the Java setters
//! (`set_layer`, `set_source`, ...) keep both sides in sync like Java does.
//! Elements are never freed: an element removed from the graph simply stops
//! being referenced, as in Java.

use std::ops::{Index, IndexMut};

use super::options::{NodeType, PortSide, PortType};
use super::props::Props;
use crate::elk::math::{KVector, KVectorChain, Spacing};

macro_rules! id_type {
    ($(#[$m:meta])* $name:ident) => {
        $(#[$m])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub(crate) struct $name(pub u32);
        impl $name {
            pub fn index(self) -> usize {
                self.0 as usize
            }
        }
    };
}

id_type!(
    /// An [`LGraph`] in the arena.
    GraphId
);
id_type!(
    /// A [`Layer`] in the arena.
    LayerId
);
id_type!(
    /// An [`LNode`] in the arena.
    NodeId
);
id_type!(
    /// An [`LPort`] in the arena.
    PortId
);
id_type!(
    /// An [`LEdge`] in the arena.
    EdgeId
);
id_type!(
    /// An [`LLabel`] in the arena.
    LabelId
);

/// `LGraph`: a graph or the content of a compound node.
#[derive(Clone, Debug, Default)]
pub(crate) struct LGraph {
    pub props: Props,
    /// `LGraphElement.id`, free for algorithms to use.
    pub id: i32,
    /// The size of the content area (without padding).
    pub size: KVector,
    pub padding: Spacing,
    pub offset: KVector,
    pub layerless: Vec<NodeId>,
    pub layers: Vec<LayerId>,
    /// The compound node this graph is the content of.
    pub parent: Option<NodeId>,
}

/// `Layer`.
#[derive(Clone, Debug)]
pub(crate) struct Layer {
    pub props: Props,
    pub id: i32,
    pub graph: GraphId,
    pub size: KVector,
    pub nodes: Vec<NodeId>,
}

/// `LNode`.
#[derive(Clone, Debug)]
pub(crate) struct LNode {
    pub props: Props,
    pub id: i32,
    /// The owning graph; use [`Arena::node_graph`], which falls back to the
    /// layer's graph like `LNode.getGraph()`.
    pub graph: Option<GraphId>,
    pub layer: Option<LayerId>,
    pub ty: NodeType,
    pub ports: Vec<PortId>,
    pub labels: Vec<LabelId>,
    pub nested: Option<GraphId>,
    pub pos: KVector,
    pub size: KVector,
    pub margin: Spacing,
    pub padding: Spacing,
    /// `portSideIndices`, by [`PortSide`] ordinal, when cached.
    pub port_side_indices: Option<[Option<(usize, usize)>; 5]>,
    pub port_sides_cached: bool,
}

/// `LPort`.
#[derive(Clone, Debug)]
pub(crate) struct LPort {
    pub props: Props,
    pub id: i32,
    pub node: Option<NodeId>,
    pub side: PortSide,
    pub anchor: KVector,
    pub explicit_anchor: bool,
    pub margin: Spacing,
    pub labels: Vec<LabelId>,
    pub incoming: Vec<EdgeId>,
    pub outgoing: Vec<EdgeId>,
    pub connected_to_external_nodes: bool,
    pub pos: KVector,
    pub size: KVector,
}

/// `LEdge`.
#[derive(Clone, Debug, Default)]
pub(crate) struct LEdge {
    pub props: Props,
    pub id: i32,
    pub bends: KVectorChain,
    pub source: Option<PortId>,
    pub target: Option<PortId>,
    pub labels: Vec<LabelId>,
}

/// `LLabel`.
#[derive(Clone, Debug, Default)]
pub(crate) struct LLabel {
    pub props: Props,
    pub id: i32,
    pub text: String,
    pub pos: KVector,
    pub size: KVector,
}

/// All elements of a layered graph hierarchy.
#[derive(Clone, Debug, Default)]
pub(crate) struct Arena {
    pub graphs: Vec<LGraph>,
    pub layers: Vec<Layer>,
    pub nodes: Vec<LNode>,
    pub ports: Vec<LPort>,
    pub edges: Vec<LEdge>,
    pub labels: Vec<LLabel>,
}

macro_rules! index_impl {
    ($id:ty, $t:ty, $field:ident) => {
        impl Index<$id> for Arena {
            type Output = $t;
            fn index(&self, i: $id) -> &$t {
                &self.$field[i.index()]
            }
        }
        impl IndexMut<$id> for Arena {
            fn index_mut(&mut self, i: $id) -> &mut $t {
                &mut self.$field[i.index()]
            }
        }
    };
}
index_impl!(GraphId, LGraph, graphs);
index_impl!(LayerId, Layer, layers);
index_impl!(NodeId, LNode, nodes);
index_impl!(PortId, LPort, ports);
index_impl!(EdgeId, LEdge, edges);
index_impl!(LabelId, LLabel, labels);

fn remove_item<T: PartialEq>(v: &mut Vec<T>, x: &T) {
    if let Some(i) = v.iter().position(|y| y == x) {
        v.remove(i);
    }
}

impl Arena {
    // ----- creation ------------------------------------------------------

    /// `new LGraph()`.
    pub fn new_graph(&mut self) -> GraphId {
        self.graphs.push(LGraph::default());
        GraphId(self.graphs.len() as u32 - 1)
    }

    /// `new Layer(graph)`: not yet added to the graph's layer list.
    pub fn new_layer(&mut self, graph: GraphId) -> LayerId {
        self.layers.push(Layer {
            props: Props::default(),
            id: 0,
            graph,
            size: KVector::default(),
            nodes: Vec::new(),
        });
        LayerId(self.layers.len() as u32 - 1)
    }

    /// `new LNode(graph)`: not yet added to any node list.
    pub fn new_node(&mut self, graph: GraphId) -> NodeId {
        self.nodes.push(LNode {
            props: Props::default(),
            id: 0,
            graph: Some(graph),
            layer: None,
            ty: NodeType::Normal,
            ports: Vec::new(),
            labels: Vec::new(),
            nested: None,
            pos: KVector::default(),
            size: KVector::default(),
            margin: Spacing::default(),
            padding: Spacing::default(),
            port_side_indices: None,
            port_sides_cached: false,
        });
        NodeId(self.nodes.len() as u32 - 1)
    }

    /// `new LPort()`: not attached to a node.
    pub fn new_port(&mut self) -> PortId {
        self.ports.push(LPort {
            props: Props::default(),
            id: 0,
            node: None,
            side: PortSide::Undefined,
            anchor: KVector::default(),
            explicit_anchor: false,
            margin: Spacing::default(),
            labels: Vec::new(),
            incoming: Vec::new(),
            outgoing: Vec::new(),
            connected_to_external_nodes: true,
            pos: KVector::default(),
            size: KVector::default(),
        });
        PortId(self.ports.len() as u32 - 1)
    }

    /// `new LEdge()`: not connected.
    pub fn new_edge(&mut self) -> EdgeId {
        self.edges.push(LEdge::default());
        EdgeId(self.edges.len() as u32 - 1)
    }

    /// `new LLabel(text)`.
    pub fn new_label(&mut self, text: &str) -> LabelId {
        self.labels.push(LLabel {
            text: text.to_string(),
            ..LLabel::default()
        });
        LabelId(self.labels.len() as u32 - 1)
    }

    // ----- LGraph ----------------------------------------------------------

    /// `LGraph.getActualSize()`: size plus padding.
    pub fn graph_actual_size(&self, g: GraphId) -> KVector {
        let g = &self[g];
        KVector::new(
            g.size.x + g.padding.left + g.padding.right,
            g.size.y + g.padding.top + g.padding.bottom,
        )
    }

    /// The nodes of all layers of `g`, layer by layer.
    pub fn layered_nodes(&self, g: GraphId) -> Vec<NodeId> {
        self[g]
            .layers
            .iter()
            .flat_map(|&l| self[l].nodes.iter().copied())
            .collect()
    }

    // ----- Layer -----------------------------------------------------------

    /// `Layer.getIndex()`.
    pub fn layer_index(&self, l: LayerId) -> i32 {
        let g = self[l].graph;
        self[g]
            .layers
            .iter()
            .position(|&x| x == l)
            .map_or(-1, |i| i as i32)
    }

    // ----- LNode -----------------------------------------------------------

    /// `LNode.getGraph()`.
    pub fn node_graph(&self, n: NodeId) -> Option<GraphId> {
        let node = &self[n];
        match (node.graph, node.layer) {
            (None, Some(l)) => Some(self[l].graph),
            (g, _) => g,
        }
    }

    /// `LNode.setLayer(layer)`: moves the node to the end of `layer`.
    pub fn set_layer(&mut self, n: NodeId, layer: Option<LayerId>) {
        if let Some(old) = self[n].layer {
            remove_item(&mut self[old].nodes, &n);
        }
        self[n].layer = layer;
        if let Some(l) = layer {
            self[l].nodes.push(n);
        }
    }

    /// `LNode.setLayer(index, layer)`.
    pub fn set_layer_at(&mut self, n: NodeId, index: usize, layer: Option<LayerId>) {
        if let Some(old) = self[n].layer {
            remove_item(&mut self[old].nodes, &n);
        }
        self[n].layer = layer;
        if let Some(l) = layer {
            assert!(
                index <= self[l].nodes.len(),
                "index must be >= 0 and <= layer node count"
            );
            self[l].nodes.insert(index, n);
        }
    }

    /// `LNode.getIndex()`: the position in the layer, or -1.
    pub fn node_index(&self, n: NodeId) -> i32 {
        match self[n].layer {
            None => -1,
            Some(l) => self[l]
                .nodes
                .iter()
                .position(|&x| x == n)
                .map_or(-1, |i| i as i32),
        }
    }

    /// `LNode.setType`.
    pub fn set_type(&mut self, n: NodeType, node: NodeId) {
        self[node].ty = n;
    }

    /// `LNode.getPorts(PortType)`.
    pub fn ports_of_type(&self, n: NodeId, ty: PortType) -> Vec<PortId> {
        self[n]
            .ports
            .iter()
            .copied()
            .filter(|&p| match ty {
                PortType::Input => !self[p].incoming.is_empty(),
                PortType::Output => !self[p].outgoing.is_empty(),
                PortType::Undefined => false,
            })
            .collect()
    }

    /// `LNode.getPorts(PortSide)`.
    pub fn ports_on_side(&self, n: NodeId, side: PortSide) -> Vec<PortId> {
        if side == PortSide::Undefined {
            return Vec::new();
        }
        self[n]
            .ports
            .iter()
            .copied()
            .filter(|&p| self[p].side == side)
            .collect()
    }

    /// `LNode.getPorts(PortType, PortSide)`.
    pub fn ports_of_type_on_side(&self, n: NodeId, ty: PortType, side: PortSide) -> Vec<PortId> {
        if side == PortSide::Undefined || ty == PortType::Undefined {
            return Vec::new();
        }
        self.ports_of_type(n, ty)
            .into_iter()
            .filter(|&p| self[p].side == side)
            .collect()
    }

    /// `LNode.cachePortSides()`.
    pub fn cache_port_sides(&mut self, n: NodeId) {
        self[n].port_sides_cached = true;
        self.find_port_indices(n);
    }

    fn find_port_indices(&mut self, n: NodeId) {
        let mut idx: [Option<(usize, usize)>; 5] = [None; 5];
        let ports = &self[n].ports;
        let mut first = 0;
        let mut current = PortSide::North;
        let mut i = 0;
        while i < ports.len() {
            let side = self.ports[ports[i].index()].side;
            if side != current {
                if first != i {
                    idx[current as usize] = Some((first, i));
                }
                current = side;
                first = i;
            }
            i += 1;
        }
        idx[current as usize] = Some((first, i));
        self[n].port_side_indices = Some(idx);
    }

    /// `LNode.getPortSideView(side)`: the ports of `side`, assuming the port
    /// list is sorted by side. Returns the index range into `ports`.
    pub fn port_side_view(&mut self, n: NodeId, side: PortSide) -> std::ops::Range<usize> {
        if !self[n].port_sides_cached {
            self.find_port_indices(n);
        }
        match self[n].port_side_indices.and_then(|idx| idx[side as usize]) {
            Some((a, b)) => a..b,
            None => 0..0,
        }
    }

    /// `LNode.getIncomingEdges()`.
    pub fn incoming_edges(&self, n: NodeId) -> Vec<EdgeId> {
        self[n]
            .ports
            .iter()
            .flat_map(|&p| self[p].incoming.iter().copied())
            .collect()
    }

    /// `LNode.getOutgoingEdges()`.
    pub fn outgoing_edges(&self, n: NodeId) -> Vec<EdgeId> {
        self[n]
            .ports
            .iter()
            .flat_map(|&p| self[p].outgoing.iter().copied())
            .collect()
    }

    /// `LNode.getConnectedEdges()`: per port, incoming then outgoing.
    pub fn connected_edges(&self, n: NodeId) -> Vec<EdgeId> {
        self[n]
            .ports
            .iter()
            .flat_map(|&p| {
                self[p]
                    .incoming
                    .iter()
                    .chain(self[p].outgoing.iter())
                    .copied()
            })
            .collect()
    }

    /// `LNode.borderToContentAreaCoordinates`.
    pub fn border_to_content_area(&mut self, n: NodeId, horizontal: bool, vertical: bool) {
        let g = self.node_graph(n).expect("node graph");
        let (pad, off) = (self[g].padding, self[g].offset);
        let pos = &mut self[n].pos;
        if horizontal {
            pos.x = pos.x - pad.left - off.x;
        }
        if vertical {
            pos.y = pos.y - pad.top - off.y;
        }
    }

    // ----- LPort -----------------------------------------------------------

    /// `LPort.setNode(node)`: appends the port to `node`'s port list.
    pub fn set_node(&mut self, p: PortId, node: Option<NodeId>) {
        if let Some(old) = self[p].node {
            remove_item(&mut self[old].ports, &p);
        }
        self[p].node = node;
        if let Some(n) = node {
            self[n].ports.push(p);
        }
    }

    /// The node owning `p` (panics for a detached port).
    pub fn port_node(&self, p: PortId) -> NodeId {
        self[p].node.expect("port without node")
    }

    /// `LPort.setSide(side)`: also moves the anchor unless it was given explicitly.
    pub fn set_side(&mut self, p: PortId, side: PortSide) {
        let port = &mut self[p];
        port.side = side;
        if !port.explicit_anchor {
            let size = port.size;
            match side {
                PortSide::North => port.anchor = KVector::new(size.x / 2.0, 0.0),
                PortSide::East => port.anchor = KVector::new(size.x, size.y / 2.0),
                PortSide::South => port.anchor = KVector::new(size.x / 2.0, size.y),
                PortSide::West => port.anchor = KVector::new(0.0, size.y / 2.0),
                PortSide::Undefined => {}
            }
        }
    }

    /// `LPort.getAbsoluteAnchor()`.
    pub fn absolute_anchor(&self, p: PortId) -> KVector {
        let n = self.port_node(p);
        self[n].pos + self[p].pos + self[p].anchor
    }

    /// `LPort.getDegree()`.
    pub fn port_degree(&self, p: PortId) -> usize {
        self[p].incoming.len() + self[p].outgoing.len()
    }

    /// `LPort.getNetFlow()`.
    pub fn port_net_flow(&self, p: PortId) -> i32 {
        self[p].incoming.len() as i32 - self[p].outgoing.len() as i32
    }

    /// `LPort.getConnectedEdges()`: incoming, then outgoing.
    pub fn port_connected_edges(&self, p: PortId) -> Vec<EdgeId> {
        self[p]
            .incoming
            .iter()
            .chain(self[p].outgoing.iter())
            .copied()
            .collect()
    }

    /// `LPort.getPredecessorPorts()`.
    pub fn predecessor_ports(&self, p: PortId) -> Vec<PortId> {
        self[p].incoming.iter().map(|&e| self.source(e)).collect()
    }

    /// `LPort.getSuccessorPorts()`.
    pub fn successor_ports(&self, p: PortId) -> Vec<PortId> {
        self[p].outgoing.iter().map(|&e| self.target(e)).collect()
    }

    /// `LPort.getConnectedPorts()`: predecessors, then successors.
    pub fn connected_ports(&self, p: PortId) -> Vec<PortId> {
        let mut v = self.predecessor_ports(p);
        v.extend(self.successor_ports(p));
        v
    }

    /// `LPort.getIndex()`: the position in the owner's port list.
    pub fn port_index(&self, p: PortId) -> i32 {
        let n = self.port_node(p);
        self[n]
            .ports
            .iter()
            .position(|&x| x == p)
            .map_or(-1, |i| i as i32)
    }

    // ----- LEdge -----------------------------------------------------------

    /// The source port (panics for an unconnected edge).
    pub fn source(&self, e: EdgeId) -> PortId {
        self[e].source.expect("edge without source")
    }

    /// The target port (panics for an unconnected edge).
    pub fn target(&self, e: EdgeId) -> PortId {
        self[e].target.expect("edge without target")
    }

    /// The source port's node.
    pub fn source_node(&self, e: EdgeId) -> NodeId {
        self.port_node(self.source(e))
    }

    /// The target port's node.
    pub fn target_node(&self, e: EdgeId) -> NodeId {
        self.port_node(self.target(e))
    }

    /// `LEdge.setSource(port)`: appends the edge to the port's outgoing edges.
    pub fn set_source(&mut self, e: EdgeId, port: Option<PortId>) {
        if let Some(old) = self[e].source {
            remove_item(&mut self[old].outgoing, &e);
        }
        self[e].source = port;
        if let Some(p) = port {
            self[p].outgoing.push(e);
        }
    }

    /// `LEdge.setTarget(port)`: appends the edge to the port's incoming edges.
    pub fn set_target(&mut self, e: EdgeId, port: Option<PortId>) {
        if let Some(old) = self[e].target {
            remove_item(&mut self[old].incoming, &e);
        }
        self[e].target = port;
        if let Some(p) = port {
            self[p].incoming.push(e);
        }
    }

    /// `LEdge.setTargetAndInsertAtIndex(port, index)`.
    pub fn set_target_at(&mut self, e: EdgeId, port: Option<PortId>, index: usize) {
        if let Some(old) = self[e].target {
            remove_item(&mut self[old].incoming, &e);
        }
        self[e].target = port;
        if let Some(p) = port {
            self[p].incoming.insert(index, e);
        }
    }

    /// `LEdge.isSelfLoop()`.
    pub fn is_self_loop(&self, e: EdgeId) -> bool {
        match (self[e].source, self[e].target) {
            (Some(s), Some(t)) => self[s].node.is_some() && self[s].node == self[t].node,
            _ => false,
        }
    }

    /// `LEdge.isInLayerEdge()`.
    pub fn is_in_layer_edge(&self, e: EdgeId) -> bool {
        !self.is_self_loop(e) && self[self.source_node(e)].layer == self[self.target_node(e)].layer
    }

    /// `LEdge.getOther(port)`.
    pub fn other_port(&self, e: EdgeId, p: PortId) -> PortId {
        if Some(p) == self[e].source {
            self.target(e)
        } else if Some(p) == self[e].target {
            self.source(e)
        } else {
            panic!("'port' must be either the source port or target port of the edge.")
        }
    }

    /// `LEdge.getOther(node)`.
    pub fn other_node(&self, e: EdgeId, n: NodeId) -> NodeId {
        if n == self.source_node(e) {
            self.target_node(e)
        } else if n == self.target_node(e) {
            self.source_node(e)
        } else {
            panic!("'node' must either be the source node or target node of the edge.")
        }
    }
}
