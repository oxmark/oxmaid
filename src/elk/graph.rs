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

/// `ElkGraphUtil.updateContainment` and its helpers, for graphs built outside
/// the JSON importer.
impl ElkGraph {
    fn shape_node(&self, c: Connectable) -> ElkIndex {
        match c {
            Connectable::Node(n) => n,
            Connectable::Port(p) => self.ports[p as usize].parent,
        }
    }

    fn is_descendant(&self, child: ElkIndex, ancestor: ElkIndex) -> bool {
        let mut current = child;
        while let Some(p) = self.nodes[current as usize].parent {
            current = p;
            if current == ancestor {
                return true;
            }
        }
        false
    }

    fn lowest_common_ancestor(&self, a: ElkIndex, b: ElkIndex) -> Option<ElkIndex> {
        let chain = |mut n: ElkIndex| {
            let mut v = vec![n];
            while let Some(p) = self.nodes[n as usize].parent {
                v.push(p);
                n = p;
            }
            v
        };
        let (ca, cb) = (chain(a), chain(b));
        let mut common = None;
        for (x, y) in ca.iter().rev().zip(cb.iter().rev()) {
            if x == y {
                common = Some(*x);
            } else {
                break;
            }
        }
        common
    }

    /// `ElkGraphUtil.findBestEdgeContainment`.
    pub fn find_best_edge_containment(&self, e: ElkIndex) -> Option<ElkIndex> {
        let edge = &self.edges[e as usize];
        let parent = |n: ElkIndex| self.nodes[n as usize].parent;
        if edge.sources.len() + edge.targets.len() == 1 {
            let c = edge.sources.first().or(edge.targets.first()).copied()?;
            return parent(self.shape_node(c));
        }
        if edge.sources.len() == 1 && edge.targets.len() == 1 {
            let s = self.shape_node(edge.sources[0]);
            let t = self.shape_node(edge.targets[0]);
            if parent(s) == parent(t) {
                return parent(s);
            } else if Some(s) == parent(t) {
                return Some(s);
            } else if Some(t) == parent(s) {
                return Some(t);
            }
        }
        let mut shapes = edge.sources.iter().chain(edge.targets.iter());
        let mut common = self.shape_node(*shapes.next()?);
        for &c in shapes {
            let n = self.shape_node(c);
            if n != common && !self.is_descendant(n, common) {
                if parent(n) == parent(common) {
                    common = parent(n)?;
                } else {
                    common = self.lowest_common_ancestor(common, n)?;
                }
            }
        }
        Some(common)
    }

    /// `ElkGraphUtil.updateContainment`: moves the edge into its best containment.
    pub fn update_containment(&mut self, e: ElkIndex) {
        let best = self.find_best_edge_containment(e);
        let old = self.edges[e as usize].container;
        if best == old {
            return;
        }
        if let Some(o) = old {
            self.nodes[o as usize].edges.retain(|&x| x != e);
        }
        self.edges[e as usize].container = best;
        if let Some(b) = best {
            self.nodes[b as usize].edges.push(e);
        }
    }
}
