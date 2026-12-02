//! `org.eclipse.elk.alg.layered.options.Spacings`: the spacing values between
//! pairs of node types, read from the graph's options.
//!
//! Java stores an instance in `InternalProperties.SPACINGS`; it only holds the
//! graph and the tables below, so it is rebuilt where needed.

use crate::elk::layered::graph::{Arena, NodeId};
use crate::elk::layered::options::{JavaEnum, NodeType};
use crate::elk::layered::props::{self, Props};

/// A spacing option (`IProperty<Double>`), read from a property holder.
type SpacingOption = fn(&Props) -> f64;

const N: usize = 8;

/// `Spacings`.
pub(crate) struct Spacings {
    node_type_spacing_options_horizontal: [[Option<SpacingOption>; N]; N],
    node_type_spacing_options_vertical: [[Option<SpacingOption>; N]; N],
}

fn node_node(p: &Props) -> f64 {
    p.get::<props::SpacingNodeNode>()
}
fn node_node_between_layers(p: &Props) -> f64 {
    p.get::<props::SpacingNodeNodeBetweenLayers>()
}
fn edge_node(p: &Props) -> f64 {
    p.get::<props::SpacingEdgeNode>()
}
fn edge_node_between_layers(p: &Props) -> f64 {
    p.get::<props::SpacingEdgeNodeBetweenLayers>()
}
fn edge_edge(p: &Props) -> f64 {
    p.get::<props::SpacingEdgeEdge>()
}
fn edge_edge_between_layers(p: &Props) -> f64 {
    p.get::<props::SpacingEdgeEdgeBetweenLayers>()
}
fn label_node(p: &Props) -> f64 {
    p.get::<props::SpacingLabelNode>()
}
fn port_port(p: &Props) -> f64 {
    p.get::<props::SpacingPortPort>()
}
fn label_port_vertical(p: &Props) -> f64 {
    p.get::<props::SpacingLabelPortVertical>()
}
fn label_port_horizontal(p: &Props) -> f64 {
    p.get::<props::SpacingLabelPortHorizontal>()
}

impl Spacings {
    /// `new Spacings(graph)`.
    pub fn new() -> Self {
        let mut s = Spacings {
            node_type_spacing_options_horizontal: [[None; N]; N],
            node_type_spacing_options_vertical: [[None; N]; N],
        };
        s.precalculate_node_type_spacings();
        s
    }

    fn precalculate_node_type_spacings(&mut self) {
        use NodeType::*;
        // normal
        self.same2(Normal, node_node, node_node_between_layers);
        self.pair2(Normal, LongEdge, edge_node, edge_node_between_layers);
        self.pair1(Normal, NorthSouthPort, edge_node);
        self.pair1(Normal, ExternalPort, edge_node);
        self.pair2(Normal, Label, node_node, node_node_between_layers);
        // longedge
        self.same2(LongEdge, edge_edge, edge_edge_between_layers);
        self.pair1(LongEdge, NorthSouthPort, edge_edge);
        self.pair1(LongEdge, ExternalPort, edge_edge);
        self.pair2(LongEdge, Label, edge_node, edge_node_between_layers);
        // northsouth
        self.same1(NorthSouthPort, edge_edge);
        self.pair1(NorthSouthPort, ExternalPort, edge_edge);
        self.pair1(NorthSouthPort, Label, label_node);
        // external
        self.same1(ExternalPort, port_port);
        self.pair2(
            ExternalPort,
            Label,
            label_port_vertical,
            label_port_horizontal,
        );
        // label
        self.same2(Label, edge_edge, edge_edge);
        // breaking points
        self.same2(BreakingPoint, edge_edge, edge_edge_between_layers);
        self.pair2(BreakingPoint, Normal, edge_node, edge_node_between_layers);
        self.pair2(BreakingPoint, Label, edge_node, edge_node_between_layers);
        self.pair2(BreakingPoint, LongEdge, edge_node, edge_node_between_layers);
    }

    fn same1(&mut self, nt: NodeType, spacing: SpacingOption) {
        let i = nt.ordinal();
        self.node_type_spacing_options_vertical[i][i] = Some(spacing);
    }

    fn same2(&mut self, nt: NodeType, vert: SpacingOption, horz: SpacingOption) {
        let i = nt.ordinal();
        self.node_type_spacing_options_vertical[i][i] = Some(vert);
        self.node_type_spacing_options_horizontal[i][i] = Some(horz);
    }

    fn pair1(&mut self, n1: NodeType, n2: NodeType, spacing: SpacingOption) {
        let (i, j) = (n1.ordinal(), n2.ordinal());
        self.node_type_spacing_options_vertical[i][j] = Some(spacing);
        self.node_type_spacing_options_vertical[j][i] = Some(spacing);
    }

    fn pair2(&mut self, n1: NodeType, n2: NodeType, vert: SpacingOption, horz: SpacingOption) {
        let (i, j) = (n1.ordinal(), n2.ordinal());
        self.node_type_spacing_options_vertical[i][j] = Some(vert);
        self.node_type_spacing_options_vertical[j][i] = Some(vert);
        self.node_type_spacing_options_horizontal[i][j] = Some(horz);
        self.node_type_spacing_options_horizontal[j][i] = Some(horz);
    }

    /// `getHorizontalSpacing(LNode, LNode)`.
    pub fn get_horizontal_spacing(&self, a: &Arena, n1: NodeId, n2: NodeId) -> f64 {
        Self::get_local_spacing(a, n1, n2, &self.node_type_spacing_options_horizontal)
    }

    /// `getVerticalSpacing(LNode, LNode)`.
    pub fn get_vertical_spacing(&self, a: &Arena, n1: NodeId, n2: NodeId) -> f64 {
        Self::get_local_spacing(a, n1, n2, &self.node_type_spacing_options_vertical)
    }

    fn get_local_spacing(
        a: &Arena,
        n1: NodeId,
        n2: NodeId,
        mapping: &[[Option<SpacingOption>; N]; N],
    ) -> f64 {
        let option = mapping[a[n1].ty.ordinal()][a[n2].ty.ordinal()]
            .expect("no spacing option for this pair of node types");
        let s1 = Self::get_individual_or_default(a, n1, option);
        let s2 = Self::get_individual_or_default(a, n2, option);
        s1.max(s2)
    }

    /// `getIndividualOrDefault`. `SPACING_INDIVIDUAL` overrides are not
    /// supported (no Rust type yet; Mermaid never sets them).
    fn get_individual_or_default(a: &Arena, node: NodeId, option: SpacingOption) -> f64 {
        let g = a.node_graph(node).expect("node graph");
        option(&a[g].props)
    }
}
