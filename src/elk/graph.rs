//! The input and output graph of a layout (`org.eclipse.elk.graph`): the
//! `ElkNode`/`ElkPort`/`ElkEdge`/`ElkLabel` tree that elkjs builds from its
//! JSON input and writes positions back into.

use super::layered::props::Props;
use super::math::KVector;

/// A node, port, edge or label index in an [`ElkGraph`].
pub(crate) type ElkIndex = u32;

/// Something an edge can connect to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Connectable {
    Node(ElkIndex),
    Port(ElkIndex),
}

/// What a label belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LabelOwner {
    Node(ElkIndex),
    Port(ElkIndex),
    Edge(ElkIndex),
    Label(ElkIndex),
}

/// `ElkNode`. The root graph is a node without parent.
#[derive(Clone, Debug, Default)]
pub(crate) struct ElkNode {
    pub id: String,
    pub parent: Option<ElkIndex>,
    pub children: Vec<ElkIndex>,
    pub ports: Vec<ElkIndex>,
    pub labels: Vec<ElkIndex>,
    /// Edges contained in this node (`getContainedEdges`).
    pub edges: Vec<ElkIndex>,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub props: Props,
}

/// `ElkPort`.
#[derive(Clone, Debug, Default)]
pub(crate) struct ElkPort {
    pub id: String,
    pub parent: ElkIndex,
    pub labels: Vec<ElkIndex>,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub props: Props,
}

/// `ElkEdgeSection`.
#[derive(Clone, Debug, Default)]
pub(crate) struct ElkEdgeSection {
    pub id: String,
    pub start: KVector,
    pub end: KVector,
    pub bends: Vec<KVector>,
    pub incoming_shape: Option<Connectable>,
    pub outgoing_shape: Option<Connectable>,
    /// Indices of the sections before and after this one in the edge.
    pub incoming_sections: Vec<usize>,
    pub outgoing_sections: Vec<usize>,
}

/// `ElkEdge`.
#[derive(Clone, Debug, Default)]
pub(crate) struct ElkEdge {
    pub id: String,
    /// The node that contains the edge.
    pub container: Option<ElkIndex>,
    pub sources: Vec<Connectable>,
    pub targets: Vec<Connectable>,
    pub labels: Vec<ElkIndex>,
    pub sections: Vec<ElkEdgeSection>,
    pub props: Props,
}

/// `ElkLabel`.
#[derive(Clone, Debug)]
pub(crate) struct ElkLabel {
    pub id: String,
    pub owner: LabelOwner,
    pub text: String,
    pub labels: Vec<ElkIndex>,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub props: Props,
}

/// A graph hierarchy; node 0 is the root.
#[derive(Clone, Debug, Default)]
pub(crate) struct ElkGraph {
    pub nodes: Vec<ElkNode>,
    pub ports: Vec<ElkPort>,
    pub edges: Vec<ElkEdge>,
    pub labels: Vec<ElkLabel>,
}

impl ElkGraph {
    /// The index of the node, port or edge with this identifier.
    pub fn find_node(&self, id: &str) -> Option<ElkIndex> {
        self.nodes
            .iter()
            .position(|n| n.id == id)
            .map(|i| i as ElkIndex)
    }
    pub fn find_port(&self, id: &str) -> Option<ElkIndex> {
        self.ports
            .iter()
            .position(|n| n.id == id)
            .map(|i| i as ElkIndex)
    }
    pub fn find_edge(&self, id: &str) -> Option<ElkIndex> {
        self.edges
            .iter()
            .position(|n| n.id == id)
            .map(|i| i as ElkIndex)
    }

    /// The labels of a label owner.
    pub fn labels_of(&self, owner: LabelOwner) -> &[ElkIndex] {
        match owner {
            LabelOwner::Node(i) => &self.nodes[i as usize].labels,
            LabelOwner::Port(i) => &self.ports[i as usize].labels,
            LabelOwner::Edge(i) => &self.edges[i as usize].labels,
            LabelOwner::Label(i) => &self.labels[i as usize].labels,
        }
    }

    /// The identifier of a label owner.
    pub fn owner_id(&self, owner: LabelOwner) -> &str {
        match owner {
            LabelOwner::Node(i) => &self.nodes[i as usize].id,
            LabelOwner::Port(i) => &self.ports[i as usize].id,
            LabelOwner::Edge(i) => &self.edges[i as usize].id,
            LabelOwner::Label(i) => &self.labels[i as usize].id,
        }
    }
}
