//! `CompoundGraphPreprocessor`: splits cross-hierarchy edges into
//! hierarchy-local segments connected through external ports. The result is
//! stored in `CROSS_HIERARCHY_MAP` on the top-level graph.

use super::cross_hierarchy_edge::{CrossHierarchyEdge, CrossHierarchyMap, CrossHierarchyMapProp};
use super::cross_hierarchy_edge_comparator;
use crate::elk::layered::graph::{Arena, EdgeId, GraphId, NodeId, PortId};
use crate::elk::layered::options::*;
use crate::elk::layered::props::*;
use crate::elk::layered::util::{
    create_external_port_dummy, get_direction, is_descendant, port_side_from_direction,
};
use crate::elk::math::KVector;

/// `ExternalPort`: the split point of a hierarchy-crossing edge at the boundary
/// of a parent node, passed up to the containing hierarchy level.
#[derive(Debug)]
struct ExternalPort {
    /// The original edges for which the port is created.
    orig_edges: Vec<EdgeId>,
    /// The new edge by which the original edge is replaced.
    new_edge: EdgeId,
    /// The dummy node representing the external port.
    dummy_node: NodeId,
    /// The port of the parent node the dummy stands for.
    dummy_port: PortId,
    /// The flow direction.
    ty: PortType,
    /// Whether the port is exported to the containing level.
    exported: bool,
}

/// The processor's state during one run. External ports are addressed by
/// their index in `ext_ports` (Java compares them by identity).
struct Pre {
    cross_hierarchy_map: CrossHierarchyMap,
    /// `dummyNodeMap`: ports and their dummy nodes in the nested graphs.
    dummy_node_map: Vec<(PortId, NodeId)>,
    ext_ports: Vec<ExternalPort>,
}

/// `CompoundGraphPreprocessor.process`.
pub(crate) fn process(a: &mut Arena, graph: GraphId) {
    let mut pre = Pre {
        cross_hierarchy_map: CrossHierarchyMap::default(),
        dummy_node_map: Vec::new(),
        ext_ports: Vec::new(),
    };
    pre.transform_hierarchy_edges(a, graph, None);
    pre.move_labels_and_remove_original_edges(a, graph);
    pre.set_sides_of_ports_to_sides_of_dummy_nodes(a);
    a[graph]
        .props
        .set::<CrossHierarchyMapProp>(Some(std::mem::take(&mut pre.cross_hierarchy_map)));
}

/// `ElkUtil.computeInsidePart(labelPosition, labelSize, portSize, portBorderOffset, portSide)`.
fn compute_inside_part(
    label_position: KVector,
    label_size: KVector,
    port_size: KVector,
    port_border_offset: f64,
    port_side: PortSide,
) -> f64 {
    match port_side {
        PortSide::North => {
            0f64.max(label_size.y + label_position.y - (port_size.y + port_border_offset))
        }
        PortSide::South => 0f64.max(-label_position.y - port_border_offset),
        PortSide::East => 0f64.max(-label_position.x - port_border_offset),
        PortSide::West => {
            0f64.max(label_size.x + label_position.x - (port_size.x + port_border_offset))
        }
        PortSide::Undefined => 0.0,
    }
}

/// `PortLabelPlacement.isFixed`.
fn port_label_placement_is_fixed(placement: EnumSet<PortLabelPlacement>) -> bool {
    !placement.contains(PortLabelPlacement::Inside)
        && !placement.contains(PortLabelPlacement::Outside)
}

/// `LGraphUtil.createExternalPortDummy` with a port as the property holder.
#[allow(clippy::too_many_arguments)]
fn create_external_port_dummy_for_port(
    a: &mut Arena,
    port: PortId,
    pc: PortConstraints,
    port_side: PortSide,
    net_flow: i32,
    port_node_size: KVector,
    port_position: KVector,
    port_size: KVector,
    layout_direction: Direction,
    g: GraphId,
) -> NodeId {
    let mut holder = std::mem::take(&mut a[port].props);
    let dummy = create_external_port_dummy(
        a,
        &mut holder,
        pc,
        port_side,
        net_flow,
        port_node_size,
        port_position,
        port_size,
        layout_direction,
        g,
    );
    a[port].props = holder;
    dummy
}

impl Pre {
    fn dummy_node_of(&self, port: PortId) -> Option<NodeId> {
        self.dummy_node_map
            .iter()
            .find(|(p, _)| *p == port)
            .map(|(_, n)| *n)
    }

    fn put_dummy_node(&mut self, port: PortId, node: NodeId) {
        match self.dummy_node_map.iter_mut().find(|(p, _)| *p == port) {
            Some(e) => e.1 = node,
            None => self.dummy_node_map.push((port, node)),
        }
    }

    /// `setSidesOfPortsToSidesOfDummyNodes`: links each external port and its
    /// dummy node and fixes the port's side to the dummy's.
    fn set_sides_of_ports_to_sides_of_dummy_nodes(&mut self, a: &mut Arena) {
        for &(external_port, dummy_node) in &self.dummy_node_map {
            a[dummy_node]
                .props
                .set::<OriginProp>(Some(Origin::Port(external_port)));
            a[external_port].props.set::<PortDummy>(Some(dummy_node));
            a[external_port].props.set::<InsideConnections>(true);
            let side = a[dummy_node].props.get::<ExtPortSide>();
            a.set_side(external_port, side);
            let node = a.port_node(external_port);
            if !a[node].props.get::<PortConstraintsProp>().is_side_fixed() {
                a[node]
                    .props
                    .set::<PortConstraintsProp>(PortConstraints::FixedSide);
            }
            let g = a.node_graph(node).expect("node graph");
            a[g].props
                .get_mut::<GraphPropertiesProp>()
                .insert(GraphProperties::NonFreePorts);
        }
    }

    /// `transformHierarchyEdges`: recursively splits the cross-hierarchy edges
    /// and returns the external ports created at the boundary of `parent_node`.
    fn transform_hierarchy_edges(
        &mut self,
        a: &mut Arena,
        graph: GraphId,
        parent_node: Option<NodeId>,
    ) -> Vec<usize> {
        // process all children and recurse down to gather their external ports
        let mut contained_external_ports = Vec::new();

        for node in a[graph].layerless.clone() {
            let Some(nested_graph) = a[node].nested else {
                continue;
            };
            // recursively process the child graph
            let child_ports = self.transform_hierarchy_edges(a, nested_graph, Some(node));
            contained_external_ports.extend(child_ports);

            // process inside self loops
            self.process_inside_self_loops(a, nested_graph, node);

            // make sure that all hierarchical ports have had dummy nodes created for them
            if !a[nested_graph]
                .props
                .get_mut::<GraphPropertiesProp>()
                .contains(GraphProperties::ExternalPorts)
            {
                continue;
            }
            let port_constraints = a[node].props.get::<PortConstraintsProp>();
            let inside_port_labels = a[node]
                .props
                .get_mut::<PortLabelsPlacement>()
                .contains(PortLabelPlacement::Inside);

            for port in a[node].ports.clone() {
                // Make sure that every port has a dummy node created for it
                let dummy_node = match self.dummy_node_of(port) {
                    Some(d) => d,
                    None => {
                        let side = a[port].side;
                        let net_flow = -a.port_net_flow(port);
                        let (node_size, pos, size) = (a[node].size, a[port].pos, a[port].size);
                        let dir = a[nested_graph].props.get::<DirectionProp>();
                        let d = create_external_port_dummy_for_port(
                            a,
                            port,
                            port_constraints,
                            side,
                            net_flow,
                            node_size,
                            pos,
                            size,
                            dir,
                            nested_graph,
                        );
                        a[d].props.set::<OriginProp>(Some(Origin::Port(port)));
                        self.put_dummy_node(port, d);
                        a[nested_graph].layerless.push(d);
                        d
                    }
                };

                // reserve space for external port labels by adding them to the dummy nodes
                let dummy_node_port = a[dummy_node].ports[0];
                for ext_port_label in a[port].labels.clone() {
                    let dummy_port_label = a.new_label("");
                    a[dummy_port_label].size.x = a[ext_port_label].size.x;
                    a[dummy_port_label].size.y = a[ext_port_label].size.y;
                    a[dummy_node_port].labels.push(dummy_port_label);

                    // If port labels are placed outside, modify the size (see #596).
                    if !inside_port_labels {
                        let side = a[port].side;
                        let mut inside_part = 0.0;
                        let placement = *a[node].props.get_mut::<PortLabelsPlacement>();
                        if port_label_placement_is_fixed(placement) {
                            inside_part = compute_inside_part(
                                a[ext_port_label].pos,
                                a[ext_port_label].size,
                                a[port].size,
                                0.0,
                                side,
                            );
                        }
                        if port_constraints == PortConstraints::Free
                            || side == PortSide::East
                            || side == PortSide::West
                        {
                            a[dummy_port_label].size.x = inside_part;
                        } else {
                            a[dummy_port_label].size.y = inside_part;
                        }
                    }
                }
            }
        }

        // this will be the list of external ports we will export
        let mut exported_external_ports = Vec::new();

        // process the cross-hierarchy edges connected to the inside of the child nodes
        self.process_inner_hierarchical_edge_segments(
            a,
            graph,
            parent_node,
            &contained_external_ports,
            &mut exported_external_ports,
        );

        // process the cross-hierarchy edges connected to the outside of the parent node
        if let Some(parent_node) = parent_node {
            self.process_outer_hierarchical_edge_segments(
                a,
                graph,
                parent_node,
                &mut exported_external_ports,
            );
        }

        exported_external_ports
    }

    /// `moveLabelsAndRemoveOriginalEdges`: moves the labels of the original
    /// edges to their segments and disconnects the original edges.
    fn move_labels_and_remove_original_edges(&mut self, a: &mut Arena, graph: GraphId) {
        for orig_edge in self.cross_hierarchy_map.keys() {
            if !a[orig_edge].labels.is_empty() {
                // retrieve and sort the edge segments introduced for the original edge
                let mut edge_segments = self.cross_hierarchy_map.get(orig_edge);
                cross_hierarchy_edge_comparator::sort(a, graph, &mut edge_segments);

                // iterate over the labels and move them to the edge segments
                let mut i = 0;
                while i < a[orig_edge].labels.len() {
                    let curr_label = a[orig_edge].labels[i];
                    let target_dummy_edge_index: i32 = match a[curr_label]
                        .props
                        .get::<EdgeLabelsPlacement>()
                    {
                        EdgeLabelPlacement::Head => edge_segments.len() as i32 - 1,
                        EdgeLabelPlacement::Center => get_shallowest_edge_segment(&edge_segments),
                        EdgeLabelPlacement::Tail => 0,
                    };

                    if target_dummy_edge_index != -1 {
                        let target_segment = &edge_segments[target_dummy_edge_index as usize];
                        let e = target_segment.new_edge;
                        a[e].labels.push(curr_label);
                        let g = a.node_graph(a.source_node(e)).expect("node graph");
                        a[g].props
                            .get_mut::<GraphPropertiesProp>()
                            .insert(GraphProperties::EndLabels);
                        a[g].props
                            .get_mut::<GraphPropertiesProp>()
                            .insert(GraphProperties::CenterLabels);

                        a[orig_edge].labels.remove(i);
                        a[curr_label]
                            .props
                            .set::<OriginalLabelEdge>(Some(orig_edge));
                    } else {
                        i += 1;
                    }
                }
            }

            // remove original edge
            a.set_source(orig_edge, None);
            a.set_target(orig_edge, None);
        }
    }

    // ----- inner hierarchical edge segments ---------------------------------

    /// `processInnerHierarchicalEdgeSegments`: breaks the inner segments of
    /// hierarchical edges between the external ports of the children.
    fn process_inner_hierarchical_edge_segments(
        &mut self,
        a: &mut Arena,
        graph: GraphId,
        parent_node: Option<NodeId>,
        contained_external_ports: &[usize],
        exported_external_ports: &mut Vec<usize>,
    ) {
        let mut created_external_ports: Vec<usize> = Vec::new();

        for &external_port in contained_external_ports {
            let mut current_external_port: Option<usize> = None;
            let ty = self.ext_ports[external_port].ty;
            let dummy_port = self.ext_ports[external_port].dummy_port;

            let orig_edges = self.ext_ports[external_port].orig_edges.clone();
            if ty == PortType::Output {
                for out_edge in orig_edges {
                    let target_node = a.target_node(out_edge);
                    if a.node_graph(target_node) == Some(graph) {
                        // case 1: edge connects to a direct child
                        let tgt = a.target(out_edge);
                        self.connect_child(a, graph, external_port, out_edge, dummy_port, tgt);
                    } else if parent_node.map_or(true, |p| is_descendant(a, target_node, p)) {
                        // case 2: edge connects two direct children
                        self.connect_siblings(
                            a,
                            graph,
                            external_port,
                            contained_external_ports,
                            out_edge,
                        );
                    } else {
                        // case 3: edge connects to the parent node or to the outside world
                        let new_external_port = self.introduce_hierarchical_edge_segment(
                            a,
                            graph,
                            parent_node.expect("parent node"),
                            out_edge,
                            dummy_port,
                            PortType::Output,
                            current_external_port,
                        );
                        if Some(new_external_port) != current_external_port {
                            created_external_ports.push(new_external_port);
                        }
                        if self.ext_ports[new_external_port].exported {
                            current_external_port = Some(new_external_port);
                        }
                    }
                }
            } else {
                for in_edge in orig_edges {
                    let source_node = a.source_node(in_edge);
                    if a.node_graph(source_node) == Some(graph) {
                        // case 1: edge comes from a direct child
                        let src = a.source(in_edge);
                        self.connect_child(a, graph, external_port, in_edge, src, dummy_port);
                    } else if parent_node.map_or(true, |p| is_descendant(a, source_node, p)) {
                        // case 2: handled by the output ports above
                        continue;
                    } else {
                        // case 3: edge comes from the parent node or from the outside
                        let new_external_port = self.introduce_hierarchical_edge_segment(
                            a,
                            graph,
                            parent_node.expect("parent node"),
                            in_edge,
                            dummy_port,
                            PortType::Input,
                            current_external_port,
                        );
                        if Some(new_external_port) != current_external_port {
                            created_external_ports.push(new_external_port);
                        }
                        if self.ext_ports[new_external_port].exported {
                            current_external_port = Some(new_external_port);
                        }
                    }
                }
            }
        }

        self.add_created_external_ports(a, graph, &created_external_ports, exported_external_ports);
    }

    /// Adds the dummy nodes of the created external ports to `graph` and
    /// collects the exported ones.
    fn add_created_external_ports(
        &self,
        a: &mut Arena,
        graph: GraphId,
        created_external_ports: &[usize],
        exported_external_ports: &mut Vec<usize>,
    ) {
        for &external_port in created_external_ports {
            let dummy = self.ext_ports[external_port].dummy_node;
            if !a[graph].layerless.contains(&dummy) {
                a[graph].layerless.push(dummy);
            }
            if self.ext_ports[external_port].exported {
                exported_external_ports.push(external_port);
            }
        }
    }

    /// `connectChild`: connects an external port with a child node of `graph`.
    fn connect_child(
        &mut self,
        a: &mut Arena,
        graph: GraphId,
        external_port: usize,
        orig_edge: EdgeId,
        source_port: PortId,
        target_port: PortId,
    ) {
        let dummy_edge = create_dummy_edge(a, orig_edge);
        a.set_source(dummy_edge, Some(source_port));
        a.set_target(dummy_edge, Some(target_port));
        let ty = self.ext_ports[external_port].ty;
        self.cross_hierarchy_map
            .put(orig_edge, CrossHierarchyEdge::new(dummy_edge, graph, ty));
    }

    /// `connectSiblings`: connects the external ports of two children of `graph`.
    fn connect_siblings(
        &mut self,
        a: &mut Arena,
        graph: GraphId,
        external_output_port: usize,
        contained_external_ports: &[usize],
        orig_edge: EdgeId,
    ) {
        // find the opposite external port
        let target_external_port = contained_external_ports
            .iter()
            .copied()
            .find(|&p| {
                p != external_output_port && self.ext_ports[p].orig_edges.contains(&orig_edge)
            })
            .expect("target external port");

        let dummy_edge = create_dummy_edge(a, orig_edge);
        a.set_source(
            dummy_edge,
            Some(self.ext_ports[external_output_port].dummy_port),
        );
        a.set_target(
            dummy_edge,
            Some(self.ext_ports[target_external_port].dummy_port),
        );
        let ty = self.ext_ports[external_output_port].ty;
        self.cross_hierarchy_map
            .put(orig_edge, CrossHierarchyEdge::new(dummy_edge, graph, ty));
    }

    // ----- outer hierarchical edge segments ---------------------------------

    /// `processOuterHierarchicalEdgeSegments`: breaks hierarchical edges at
    /// the children of `graph` where they start or end.
    fn process_outer_hierarchical_edge_segments(
        &mut self,
        a: &mut Arena,
        graph: GraphId,
        parent_node: NodeId,
        exported_external_ports: &mut Vec<usize>,
    ) {
        let mut created_external_ports: Vec<usize> = Vec::new();

        for child_node in a[graph].layerless.clone() {
            for child_port in a[child_node].ports.clone() {
                let mut current_external_output_port: Option<usize> = None;
                for out_edge in a[child_port].outgoing.clone() {
                    if !is_descendant(a, a.target_node(out_edge), parent_node) {
                        let src = a.source(out_edge);
                        let new_external_port = self.introduce_hierarchical_edge_segment(
                            a,
                            graph,
                            parent_node,
                            out_edge,
                            src,
                            PortType::Output,
                            current_external_output_port,
                        );
                        if Some(new_external_port) != current_external_output_port {
                            created_external_ports.push(new_external_port);
                        }
                        if self.ext_ports[new_external_port].exported {
                            current_external_output_port = Some(new_external_port);
                        }
                    }
                }

                let mut current_external_input_port: Option<usize> = None;
                for in_edge in a[child_port].incoming.clone() {
                    if !is_descendant(a, a.source_node(in_edge), parent_node) {
                        let tgt = a.target(in_edge);
                        let new_external_port = self.introduce_hierarchical_edge_segment(
                            a,
                            graph,
                            parent_node,
                            in_edge,
                            tgt,
                            PortType::Input,
                            current_external_input_port,
                        );
                        if Some(new_external_port) != current_external_input_port {
                            created_external_ports.push(new_external_port);
                        }
                        if self.ext_ports[new_external_port].exported {
                            current_external_input_port = Some(new_external_port);
                        }
                    }
                }
            }
        }

        self.add_created_external_ports(a, graph, &created_external_ports, exported_external_ports);
    }

    // ----- inside self loops ---------------------------------------------------

    /// `processInsideSelfLoops`: routes self loops of `node` marked as inside
    /// self loops through its nested graph.
    fn process_inside_self_loops(&mut self, a: &mut Arena, nested_graph: GraphId, node: NodeId) {
        if !a[node].props.get::<InsideSelfLoopsActivate>() {
            return;
        }
        let port_constraints = a[node].props.get::<PortConstraintsProp>();

        for lport in a[node].ports.clone() {
            for out_edge in a[lport].outgoing.clone() {
                let is_self_loop = a.target_node(out_edge) == node;
                let is_inside_self_loop =
                    is_self_loop && a[out_edge].props.get::<InsideSelfLoopsYo>();
                if !is_inside_self_loop {
                    continue;
                }

                // Check if the ports have already been transformed into external port dummies
                let source_port = a.source(out_edge);
                let source_ext_port_dummy = match self.dummy_node_of(source_port) {
                    Some(d) => d,
                    None => {
                        let d = self.create_self_loop_dummy(
                            a,
                            source_port,
                            port_constraints,
                            -1,
                            node,
                            nested_graph,
                        );
                        a[nested_graph].layerless.push(d);
                        d
                    }
                };

                let target_port = a.target(out_edge);
                let target_ext_port_dummy = match self.dummy_node_of(target_port) {
                    Some(d) => d,
                    None => {
                        let d = self.create_self_loop_dummy(
                            a,
                            target_port,
                            port_constraints,
                            1,
                            node,
                            nested_graph,
                        );
                        a[nested_graph].layerless.push(d);
                        d
                    }
                };

                // Create a new dummy edge
                let dummy_edge = create_dummy_edge(a, out_edge);
                let (sp, tp) = (
                    a[source_ext_port_dummy].ports[0],
                    a[target_ext_port_dummy].ports[0],
                );
                a.set_source(dummy_edge, Some(sp));
                a.set_target(dummy_edge, Some(tp));

                self.cross_hierarchy_map.put(
                    out_edge,
                    CrossHierarchyEdge::new(dummy_edge, nested_graph, PortType::Output),
                );

                a[nested_graph]
                    .props
                    .get_mut::<GraphPropertiesProp>()
                    .insert(GraphProperties::ExternalPorts);
            }
        }
    }

    fn create_self_loop_dummy(
        &mut self,
        a: &mut Arena,
        port: PortId,
        port_constraints: PortConstraints,
        net_flow: i32,
        node: NodeId,
        nested_graph: GraphId,
    ) -> NodeId {
        let (side, node_size, pos, size) = (a[port].side, a[node].size, a[port].pos, a[port].size);
        let dir = a[nested_graph].props.get::<DirectionProp>();
        let d = create_external_port_dummy_for_port(
            a,
            port,
            port_constraints,
            side,
            net_flow,
            node_size,
            pos,
            size,
            dir,
            nested_graph,
        );
        a[d].props.set::<OriginProp>(Some(Origin::Port(port)));
        self.put_dummy_node(port, d);
        d
    }

    // ----- general hierarchical edge segments ----------------------------------

    /// `introduceHierarchicalEdgeSegment`: creates (or reuses, when merging
    /// hierarchy edges) the external port for a new segment of `orig_edge`
    /// ending at `opposite_port`, and records the segment.
    #[allow(clippy::too_many_arguments)]
    fn introduce_hierarchical_edge_segment(
        &mut self,
        a: &mut Arena,
        graph: GraphId,
        parent_node: NodeId,
        orig_edge: EdgeId,
        opposite_port: PortId,
        port_type: PortType,
        default_external_port: Option<usize>,
    ) -> usize {
        let merge_external_ports = a[graph].props.get::<MergeHierarchyEdges>();

        // does the edge connect to the parent node instead of the outside world?
        let mut parent_end_port = None;
        if port_type == PortType::Input && a.source_node(orig_edge) == parent_node {
            parent_end_port = Some(a.source(orig_edge));
        } else if port_type == PortType::Output && a.target_node(orig_edge) == parent_node {
            parent_end_port = Some(a.target(orig_edge));
        }

        let external_port = match default_external_port {
            Some(ep) if merge_external_ports && parent_end_port.is_none() => {
                // reuse the existing external port
                self.ext_ports[ep].orig_edges.push(orig_edge);
                let new_edge = self.ext_ports[ep].new_edge;
                let thickness = a[new_edge]
                    .props
                    .get::<EdgeThickness>()
                    .max(a[orig_edge].props.get::<EdgeThickness>());
                a[new_edge].props.set::<EdgeThickness>(thickness);
                ep
            }
            _ => {
                let mut external_port_side = PortSide::Undefined;
                if let Some(pep) = parent_end_port {
                    external_port_side = a[pep].side;
                } else if a[parent_node]
                    .props
                    .get::<PortConstraintsProp>()
                    .is_side_fixed()
                {
                    external_port_side = if port_type == PortType::Input {
                        PortSide::West
                    } else {
                        PortSide::East
                    };
                }
                let dummy_node = self.create_external_port_dummy(
                    a,
                    graph,
                    parent_node,
                    port_type,
                    external_port_side,
                    orig_edge,
                );

                let dummy_edge = create_dummy_edge(a, orig_edge);
                let dport = a[dummy_node].ports[0];
                if port_type == PortType::Input {
                    a.set_source(dummy_edge, Some(dport));
                    a.set_target(dummy_edge, Some(opposite_port));
                } else {
                    a.set_source(dummy_edge, Some(opposite_port));
                    a.set_target(dummy_edge, Some(dport));
                }

                let dummy_port = match a[dummy_node].props.get::<OriginProp>() {
                    Some(Origin::Port(p)) => p,
                    o => panic!("external port dummy without port origin: {o:?}"),
                };
                self.ext_ports.push(ExternalPort {
                    orig_edges: vec![orig_edge],
                    new_edge: dummy_edge,
                    dummy_node,
                    dummy_port,
                    ty: port_type,
                    exported: parent_end_port.is_none(),
                });
                self.ext_ports.len() - 1
            }
        };

        let new_edge = self.ext_ports[external_port].new_edge;
        self.cross_hierarchy_map.put(
            orig_edge,
            CrossHierarchyEdge::new(new_edge, graph, port_type),
        );
        external_port
    }

    /// `createExternalPortDummy`: the dummy node representing a new external
    /// port of `parent_node`, reusing an existing one for a port of the parent.
    fn create_external_port_dummy(
        &mut self,
        a: &mut Arena,
        graph: GraphId,
        parent_node: NodeId,
        port_type: PortType,
        port_side: PortSide,
        edge: EdgeId,
    ) -> NodeId {
        let outside_port = if port_type == PortType::Input {
            a.source(edge)
        } else {
            a.target(edge)
        };
        let layout_direction = get_direction(a, graph);

        let dummy_node = if a.port_node(outside_port) == parent_node {
            match self.dummy_node_of(outside_port) {
                Some(d) => d,
                None => {
                    let pc = a[parent_node].props.get::<PortConstraintsProp>();
                    let net_flow = calculate_net_flow(a, outside_port);
                    let (pos, size) = (a[outside_port].pos, a[outside_port].size);
                    let d = create_external_port_dummy_for_port(
                        a,
                        outside_port,
                        pc,
                        port_side,
                        net_flow,
                        KVector::default(),
                        pos,
                        size,
                        layout_direction,
                        graph,
                    );
                    a[d].props
                        .set::<OriginProp>(Some(Origin::Port(outside_port)));
                    self.put_dummy_node(outside_port, d);
                    d
                }
            }
        } else {
            // a new dummy node and a new port on the parent node
            let mut holder = create_external_port_properties(a, graph);
            let pc = a[parent_node].props.get::<PortConstraintsProp>();
            let d = create_external_port_dummy(
                a,
                &mut holder,
                pc,
                port_side,
                if port_type == PortType::Input { -1 } else { 1 },
                KVector::default(),
                KVector::default(),
                // A dummy port is not considered to have a size (#766)
                KVector::new(0.0, 0.0),
                layout_direction,
                graph,
            );
            let dummy_port = create_port_for_dummy(a, d, parent_node, port_type);
            a[d].props.set::<OriginProp>(Some(Origin::Port(dummy_port)));
            self.put_dummy_node(dummy_port, d);
            d
        };

        // set a few graph properties
        a[graph]
            .props
            .get_mut::<GraphPropertiesProp>()
            .insert(GraphProperties::ExternalPorts);
        if a[graph].props.get::<PortConstraintsProp>().is_side_fixed() {
            a[graph]
                .props
                .set::<PortConstraintsProp>(PortConstraints::FixedSide);
        } else {
            a[graph]
                .props
                .set::<PortConstraintsProp>(PortConstraints::Free);
        }

        dummy_node
    }
}

/// `getShallowestEdgeSegment`: the last OUTPUT segment before the first INPUT
/// one, the last segment if all are OUTPUT segments.
fn get_shallowest_edge_segment(edge_segments: &[CrossHierarchyEdge]) -> i32 {
    let mut result = -1;
    for (index, che) in edge_segments.iter().enumerate() {
        let index = index as i32;
        if che.ty == PortType::Input {
            result = if index == 0 { 0 } else { index - 1 };
            break;
        } else if index == edge_segments.len() as i32 - 1 {
            result = index;
        }
    }
    result
}

/// `createDummyEdge`: a new edge with the original edge's properties but no
/// junction points.
fn create_dummy_edge(a: &mut Arena, orig_edge: EdgeId) -> EdgeId {
    let dummy_edge = a.new_edge();
    let props = a[orig_edge].props.clone();
    a[dummy_edge].props.copy_from(&props);
    a[dummy_edge].props.remove::<JunctionPoints>();
    dummy_edge
}

/// `calculateNetFlow`: the votes for `port` (of a compound node) being an
/// output port minus the votes for it being an input port.
fn calculate_net_flow(a: &Arena, port: PortId) -> i32 {
    let node = a.port_node(port);
    let inside_self_loops_enabled = a[node].props.get::<InsideSelfLoopsActivate>();
    let (mut output_port_vote, mut input_port_vote) = (0, 0);

    for &outgoing_edge in &a[port].outgoing {
        let is_self_loop = a.is_self_loop(outgoing_edge);
        let is_inside_self_loop = is_self_loop
            && inside_self_loops_enabled
            && a[outgoing_edge].props.get::<InsideSelfLoopsYo>();
        let target_node = a.target_node(outgoing_edge);
        if is_self_loop && is_inside_self_loop {
            input_port_vote += 1;
        } else if is_self_loop && !is_inside_self_loop {
            output_port_vote += 1;
        } else if a.node_graph(target_node).and_then(|g| a[g].parent) == Some(node) {
            input_port_vote += 1;
        } else {
            output_port_vote += 1;
        }
    }

    for &incoming_edge in &a[port].incoming {
        let is_self_loop = a.is_self_loop(incoming_edge);
        let is_inside_self_loop = is_self_loop
            && inside_self_loops_enabled
            && a[incoming_edge].props.get::<InsideSelfLoopsYo>();
        let source_node = a.source_node(incoming_edge);
        if is_self_loop && is_inside_self_loop {
            output_port_vote += 1;
        } else if is_self_loop && !is_inside_self_loop {
            input_port_vote += 1;
        } else if a.node_graph(source_node).and_then(|g| a[g].parent) == Some(node) {
            output_port_vote += 1;
        } else {
            input_port_vote += 1;
        }
    }

    output_port_vote - input_port_vote
}

/// `createExternalPortProperties`: the properties of a dummy external port.
fn create_external_port_properties(a: &Arena, graph: GraphId) -> Props {
    let mut holder = Props::default();
    // FIXME No idea why ...
    let offset = a[graph].props.get::<SpacingEdgeEdge>() / 2.0;
    holder.set::<PortBorderOffset>(offset);
    holder
}

/// `createPortForDummy`: a new port of `parent_node` for an external port dummy.
fn create_port_for_dummy(
    a: &mut Arena,
    dummy_node: NodeId,
    parent_node: NodeId,
    ty: PortType,
) -> PortId {
    let graph = a.node_graph(parent_node).expect("node graph");
    let layout_direction = get_direction(a, graph);
    let port = a.new_port();
    a.set_node(port, Some(parent_node));
    match ty {
        PortType::Input => a.set_side(port, port_side_from_direction(layout_direction).opposed()),
        PortType::Output => a.set_side(port, port_side_from_direction(layout_direction)),
        PortType::Undefined => {}
    }
    let offset = a[dummy_node].props.get::<PortBorderOffset>();
    a[port].props.set::<PortBorderOffset>(offset);
    port
}
