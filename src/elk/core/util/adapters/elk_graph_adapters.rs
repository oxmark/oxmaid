//! `ElkGraphAdapters`: the node spacing code (`nodespacing`) on an
//! [`ElkGraph`].
//!
//! The node spacing port works on the layered graph through
//! [`LGraphAdapter`]s. An [`ElkGraphAdapter`] mirrors a parent node and its
//! children (with their ports and labels) into a small layered graph with the
//! same properties, runs the node spacing code on it, and writes the results
//! back (`write_back`). The mirror reproduces what the Java adapters expose:
//! - `getNodes()`: all children, in order;
//! - `isCompoundNode()`: the node has children or inside self loops;
//! - port sides come from `PORT_SIDE`, `hasCompoundConnections()` and the
//!   presence of incident edges are kept (edges are placeholders without
//!   labels, so edge head and tail labels do not enter the computed margins);
//! - `setPadding`/`setMargin` store `PADDING`/`MARGINS` on the ElkNode.

use crate::elk::core::nodespacing::l_graph_adapters::{self, LGraphAdapter, LNodeAdapter};
use crate::elk::graph::{Connectable, ElkGraph, ElkIndex};
use crate::elk::layered::graph::{Arena, GraphId, LabelId, NodeId, PortId};
use crate::elk::layered::options::SizeOptions;
use crate::elk::layered::props::*;
use crate::elk::layered::transform::elk_util::{
    incoming_edges, is_descendant, outgoing_edges, shape_node,
};
use crate::elk::math::KVector;

/// `ElkGraphAdapter`: a parent node and its children, mirrored into a
/// layered graph.
pub(crate) struct ElkGraphAdapter {
    pub arena: Arena,
    pub graph: GraphId,
    nodes: Vec<(ElkIndex, NodeId)>,
    ports: Vec<(ElkIndex, PortId)>,
    labels: Vec<(ElkIndex, LabelId)>,
}

/// `ElkGraphAdapters.adapt(graph)`.
pub(crate) fn adapt(g: &ElkGraph, graph: ElkIndex) -> ElkGraphAdapter {
    let mut a = Arena::default();
    let lgraph = a.new_graph();
    a[lgraph].props = g.nodes[graph as usize].props.clone();
    let layer = a.new_layer(lgraph);
    a[lgraph].layers.push(layer);
    let mut adapter = ElkGraphAdapter {
        arena: a,
        graph: lgraph,
        nodes: Vec::new(),
        ports: Vec::new(),
        labels: Vec::new(),
    };
    for &child in &g.nodes[graph as usize].children {
        adapter.mirror_node(g, child, layer);
    }
    adapter
}

impl ElkGraphAdapter {
    fn mirror_node(
        &mut self,
        g: &ElkGraph,
        n: ElkIndex,
        layer: crate::elk::layered::graph::LayerId,
    ) {
        let a = &mut self.arena;
        let elk = &g.nodes[n as usize];
        let ln = a.new_node(self.graph);
        a[ln].props = elk.props.clone();
        // ElkNodeAdapter.isCompoundNode()
        let compound = !elk.children.is_empty() || elk.props.get::<InsideSelfLoopsActivate>();
        a[ln].props.set::<CompoundNode>(compound);
        a[ln].pos = KVector::new(elk.x, elk.y);
        a[ln].size = KVector::new(elk.width, elk.height);
        a.set_layer(ln, Some(layer));
        for &l in &elk.labels {
            let label = &g.labels[l as usize];
            let ll = a.new_label(&label.text);
            a[ll].props = label.props.clone();
            a[ll].pos = KVector::new(label.x, label.y);
            a[ll].size = KVector::new(label.width, label.height);
            a[ln].labels.push(ll);
            self.labels.push((l, ll));
        }
        for &p in &elk.ports {
            let port = &g.ports[p as usize];
            let lp = a.new_port();
            a[lp].props = port.props.clone();
            a[lp].pos = KVector::new(port.x, port.y);
            a[lp].size = KVector::new(port.width, port.height);
            a[lp].side = port.props.get::<PortSideProp>();
            a.set_node(lp, Some(ln));
            for &l in &port.labels {
                let label = &g.labels[l as usize];
                let ll = a.new_label(&label.text);
                a[ll].props = label.props.clone();
                a[ll].pos = KVector::new(label.x, label.y);
                a[ll].size = KVector::new(label.width, label.height);
                a[lp].labels.push(ll);
                self.labels.push((l, ll));
            }
            // ElkPortAdapter.hasCompoundConnections()
            a[lp]
                .props
                .set::<InsideConnections>(has_compound_connections(g, p));
            // Placeholder edges so that the port's edge lists have the right size.
            for _ in incoming_edges(g, Connectable::Port(p)) {
                let e = a.new_edge();
                a[e].target = Some(lp);
                a[lp].incoming.push(e);
            }
            for _ in outgoing_edges(g, Connectable::Port(p)) {
                let e = a.new_edge();
                a[e].source = Some(lp);
                a[lp].outgoing.push(e);
            }
            self.ports.push((p, lp));
        }
        self.nodes.push((n, ln));
    }

    /// The layered graph adapter of the mirrored parent.
    pub fn graph_adapter(&self) -> LGraphAdapter {
        l_graph_adapters::adapt(self.graph, false)
    }

    /// The node adapter of a mirrored child (`adaptSingleNode(node)` when the
    /// adapter was made for the node's parent).
    pub fn node_adapter(&self, n: ElkIndex) -> LNodeAdapter {
        let ln = self.lnode(n);
        self.graph_adapter()
            .get_nodes(&self.arena)
            .into_iter()
            .find(|na| na.element == ln)
            .expect("mirrored node")
    }

    fn lnode(&self, n: ElkIndex) -> NodeId {
        self.nodes
            .iter()
            .find(|&&(e, _)| e == n)
            .map(|&(_, ln)| ln)
            .expect("mirrored node")
    }

    /// Writes node sizes, paddings and margins, port order and positions and
    /// label positions back into the ElkGraph (nothing else changes).
    pub fn write_back(&self, g: &mut ElkGraph, margins: bool) {
        let a = &self.arena;
        for &(n, ln) in &self.nodes {
            let node = &mut g.nodes[n as usize];
            node.width = a[ln].size.x;
            node.height = a[ln].size.y;
            if a[ln]
                .props
                .get::<NodeSizeOptions>()
                .contains(SizeOptions::ComputePadding)
            {
                node.props.set::<Padding>(a[ln].padding);
            }
            if margins {
                node.props.set::<Margins>(a[ln].margin);
            }
            // The port list may have been sorted.
            node.ports = a[ln]
                .ports
                .iter()
                .map(|&lp| {
                    self.ports
                        .iter()
                        .find(|&&(_, x)| x == lp)
                        .map(|&(p, _)| p)
                        .expect("mirrored port")
                })
                .collect();
        }
        for &(p, lp) in &self.ports {
            let port = &mut g.ports[p as usize];
            port.x = a[lp].pos.x;
            port.y = a[lp].pos.y;
        }
        for &(l, ll) in &self.labels {
            let label = &mut g.labels[l as usize];
            label.x = a[ll].pos.x;
            label.y = a[ll].pos.y;
        }
    }
}

/// `ElkPortAdapter.hasCompoundConnections()`.
fn has_compound_connections(g: &ElkGraph, p: ElkIndex) -> bool {
    let node = g.ports[p as usize].parent;
    for e in outgoing_edges(g, Connectable::Port(p)) {
        for &target in &g.edges[e as usize].targets {
            let target_node = shape_node(g, target);
            if is_descendant(g, target_node, node) {
                return true;
            } else if target_node == node && g.edges[e as usize].props.get::<InsideSelfLoopsYo>() {
                // Inside self loops are treated as compound connections, too
                return true;
            }
        }
    }
    for e in incoming_edges(g, Connectable::Port(p)) {
        for &source in &g.edges[e as usize].sources {
            if is_descendant(g, shape_node(g, source), node) {
                return true;
            }
        }
    }
    false
}
