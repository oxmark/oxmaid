//! `ElkGraphImporter`: turns an [`ElkGraph`] (or the part of it that one
//! layered run handles) into an [`Arena`] of layered graphs.
//!
//! Java shares property value objects between an ElkGraph element and the
//! LGraph element its properties are copied to; where the importer mutates
//! such a shared object, both sides are updated here.

use std::collections::{HashMap, HashSet, VecDeque};

use crate::elk::graph::{Connectable, ElkGraph, ElkIndex, LabelOwner};
use crate::elk::layered::graph::*;
use crate::elk::layered::layered_spacings;
use crate::elk::layered::options::*;
use crate::elk::layered::props::*;
use crate::elk::layered::util;
use crate::elk::math::{KVector, Spacing};

use super::elk_util::*;
use super::node_label_and_size_calculator::{
    compute_inside_node_label_padding, compute_minimum_size, get_stored,
};

/// `LayeredOptions.ALGORITHM_ID`.
pub(crate) const LAYERED_ALGORITHM_ID: &str = "org.eclipse.elk.layered";

/// What an ElkGraph node or port became.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LElem {
    Node(NodeId),
    Port(PortId),
}

/// The `nodeAndPortMap` key of a node or port.
fn ck(c: Connectable) -> (bool, ElkIndex) {
    match c {
        Connectable::Node(n) => (false, n),
        Connectable::Port(p) => (true, p),
    }
}

/// `ElkGraphImporter`.
pub(crate) struct ElkGraphImporter<'a> {
    elk: &'a mut ElkGraph,
    a: &'a mut Arena,
    /// `nodeAndPortMap`.
    map: HashMap<(bool, ElkIndex), LElem>,
}

/// `Strings.isNullOrEmpty(label.getText())` is false and the label is laid out.
fn label_is_laid_out(elk: &ElkGraph, l: ElkIndex) -> bool {
    let label = &elk.labels[l as usize];
    !label.props.get::<NoLayout>() && !label.text.is_empty()
}

/// `LayeredOptions.ALGORITHM_ID.endsWith(node.getProperty(ALGORITHM))` for a
/// node that sets the option.
pub(crate) fn is_layered_algorithm(id: &str) -> bool {
    LAYERED_ALGORITHM_ID.ends_with(id)
}

impl<'a> ElkGraphImporter<'a> {
    pub(crate) fn new(elk: &'a mut ElkGraph, a: &'a mut Arena) -> Self {
        ElkGraphImporter {
            elk,
            a,
            map: HashMap::new(),
        }
    }

    fn node_props(&mut self, n: ElkIndex) -> &mut Props {
        &mut self.elk.nodes[n as usize].props
    }

    /// `importGraph(elkgraph)`.
    pub(crate) fn import_graph(&mut self, elkgraph: ElkIndex) -> GraphId {
        let top = self.create_lgraph(elkgraph);
        for p in self.elk.nodes[elkgraph as usize].ports.clone() {
            self.ensure_defined_port_side(top, p);
        }
        self.check_external_ports(elkgraph, top);
        if self.a[top]
            .props
            .get::<GraphPropertiesProp>()
            .contains(GraphProperties::ExternalPorts)
        {
            for p in self.elk.nodes[elkgraph as usize].ports.clone() {
                self.transform_external_port(elkgraph, top, p);
            }
        }
        if self.should_calculate_minimum_graph_size(elkgraph) {
            self.calculate_minimum_graph_size(elkgraph, top);
        }
        if self.a[top].props.get::<PartitioningActivate>() {
            self.a[top]
                .props
                .get_mut::<GraphPropertiesProp>()
                .insert(GraphProperties::Partitions);
        }
        if let Some(base) = self.a[top].props.get::<SpacingBaseValue>() {
            layered_spacings::apply_base_value(&mut self.a[top].props, base);
        }
        if self.elk.nodes[elkgraph as usize]
            .props
            .get::<HierarchyHandlingProp>()
            == HierarchyHandling::IncludeChildren
        {
            self.import_hierarchical_graph(elkgraph, top);
        } else {
            self.import_flat_graph(elkgraph, top);
        }
        top
    }

    /// `ensureDefinedPortSide(lgraph, elkport)`.
    fn ensure_defined_port_side(&mut self, lgraph: GraphId, p: ElkIndex) {
        let direction = self.a[lgraph].props.get::<DirectionProp>();
        let mut side = self.elk.ports[p as usize].props.get::<PortSideProp>();
        let pc = self.a[lgraph].props.get::<PortConstraintsProp>();
        if !pc.is_side_fixed() {
            let net_flow = self.calculate_net_flow(p);
            side = if net_flow > 0 {
                util::port_side_from_direction(direction)
            } else {
                util::port_side_from_direction(direction).opposed()
            };
        } else if side == PortSide::Undefined {
            side = calc_port_side(self.elk, p, direction);
            if side == PortSide::Undefined {
                side = util::port_side_from_direction(direction);
            }
        }
        self.elk.ports[p as usize].props.set::<PortSideProp>(side);
    }

    /// `shouldCalculateMinimumGraphSize(elkgraph)`.
    fn should_calculate_minimum_graph_size(&mut self, n: ElkIndex) -> bool {
        !get_stored::<NodeSizeConstraints>(self.node_props(n)).is_empty()
    }

    /// `calculateMinimumGraphSize(elkgraph, lgraph)`.
    fn calculate_minimum_graph_size(&mut self, n: ElkIndex, lgraph: GraphId) {
        if self.elk.nodes[n as usize].parent.is_none() {
            return;
        }
        // The size constraints are shared with the ElkNode (non-empty, so set).
        let mut sc = get_stored::<NodeSizeConstraints>(&mut self.a[lgraph].props);
        if self.node_props(n).get::<PortConstraintsProp>() == PortConstraints::Undefined {
            self.node_props(n)
                .set::<PortConstraintsProp>(PortConstraints::Free);
        }
        let min_size = compute_minimum_size(self.elk, n);
        sc.insert(SizeConstraint::MinimumSize);
        self.a[lgraph].props.set::<NodeSizeConstraints>(sc);
        if self.node_props(n).has::<NodeSizeConstraints>() {
            self.node_props(n).set::<NodeSizeConstraints>(sc);
        }
        let shared_min = self.node_props(n).has::<NodeSizeMinimum>()
            && self.a[lgraph].props.has::<NodeSizeMinimum>();
        let mut configured = get_stored::<NodeSizeMinimum>(&mut self.a[lgraph].props);
        configured.x = min_size.x.max(configured.x);
        configured.y = min_size.y.max(configured.y);
        self.a[lgraph].props.set::<NodeSizeMinimum>(configured);
        if shared_min {
            self.node_props(n).set::<NodeSizeMinimum>(configured);
        }
    }

    /// `importFlatGraph(elkgraph, lgraph)`.
    fn import_flat_graph(&mut self, elkgraph: ElkIndex, lgraph: GraphId) {
        let mut index = 0;
        let mut cb_groups: Vec<i32> = Vec::new();
        for child in self.elk.nodes[elkgraph as usize].children.clone() {
            if !self.node_props(child).get::<NoLayout>() {
                if self.needs_model_order(child) {
                    self.node_props(child).set::<ModelOrder>(Some(index));
                    index += 1;
                    if self
                        .node_props(child)
                        .has::<ConsiderModelOrderGroupModelOrderCycleBreakingId>()
                    {
                        let id = self
                            .node_props(child)
                            .get::<ConsiderModelOrderGroupModelOrderCycleBreakingId>();
                        if !cb_groups.contains(&id) {
                            cb_groups.push(id);
                        }
                    }
                }
                self.transform_node(child, lgraph);
            }
        }
        self.a[lgraph].props.set::<MaxModelOrderNodes>(Some(index));
        self.a[lgraph]
            .props
            .set::<CbNumModelOrderGroups>(Some(cb_groups.len() as i32));
        index = 0;
        for e in self.elk.nodes[elkgraph as usize].edges.clone() {
            if self.needs_model_order_based_on_parent(elkgraph) {
                self.elk.edges[e as usize]
                    .props
                    .set::<ModelOrder>(Some(index));
                index += 1;
            }
            let source = shape_node(self.elk, self.elk.edges[e as usize].sources[0]);
            let target = shape_node(self.elk, self.elk.edges[e as usize].targets[0]);
            let enable_inside = self.node_props(source).get::<InsideSelfLoopsActivate>();
            let to_be_laid_out = !self.elk.edges[e as usize].props.get::<NoLayout>();
            let inside_self_loop = enable_inside
                && is_selfloop(self.elk, e)
                && self.elk.edges[e as usize].props.get::<InsideSelfLoopsYo>();
            let sp = self.elk.nodes[source as usize].parent;
            let tp = self.elk.nodes[target as usize].parent;
            let connects_siblings = sp == Some(elkgraph) && sp == tp;
            let connects_to_graph = (sp == Some(elkgraph) && target == elkgraph)
                ^ (tp == Some(elkgraph) && source == elkgraph);
            if to_be_laid_out && !inside_self_loop && (connects_to_graph || connects_siblings) {
                self.transform_edge(e, elkgraph, lgraph);
            }
        }
        if let Some(parent) = self.elk.nodes[elkgraph as usize].parent {
            for e in self.elk.nodes[parent as usize].edges.clone() {
                let source = shape_node(self.elk, self.elk.edges[e as usize].sources[0]);
                if source == elkgraph && is_selfloop(self.elk, e) {
                    let inside = self.node_props(source).get::<InsideSelfLoopsActivate>()
                        && self.elk.edges[e as usize].props.get::<InsideSelfLoopsYo>();
                    if inside {
                        self.transform_edge(e, elkgraph, lgraph);
                    }
                }
            }
        }
    }

    fn uses_elk_layered(&self, n: ElkIndex) -> bool {
        let props = &self.elk.nodes[n as usize].props;
        !props.has::<Algorithm>()
            || props
                .get::<Algorithm>()
                .is_some_and(|id| is_layered_algorithm(&id))
    }

    /// `importHierarchicalGraph(elkgraph, lgraph)`.
    fn import_hierarchical_graph(&mut self, elkgraph: ElkIndex, lgraph: GraphId) {
        let mut queue: VecDeque<ElkIndex> = VecDeque::new();
        let parent_direction = self.a[lgraph].props.get::<DirectionProp>();
        let mut index = 0;
        let mut cb_groups: Vec<i32> = Vec::new();
        queue.extend(self.elk.nodes[elkgraph as usize].children.iter().copied());
        while let Some(elknode) = queue.pop_front() {
            if self.needs_model_order(elknode) {
                self.node_props(elknode).set::<ModelOrder>(Some(index));
                index += 1;
                if self
                    .node_props(elknode)
                    .has::<ConsiderModelOrderGroupModelOrderCycleBreakingId>()
                {
                    let id = self
                        .node_props(elknode)
                        .get::<ConsiderModelOrderGroupModelOrderCycleBreakingId>();
                    if !cb_groups.contains(&id) {
                        cb_groups.push(id);
                    }
                }
            }
            if self.node_props(elknode).get::<NoLayout>() {
                continue;
            }
            let has_children = !self.elk.nodes[elknode as usize].children.is_empty();
            let has_inside_self_loops = self.has_inside_self_loops(elknode);
            let hierarchy = self.node_props(elknode).get::<HierarchyHandlingProp>()
                == HierarchyHandling::IncludeChildren;
            let uses_layered = self.uses_elk_layered(elknode);
            let mut nested = None;
            if uses_layered && hierarchy && (has_children || has_inside_self_loops) {
                let ng = self.create_lgraph(elknode);
                self.a[ng].props.set::<DirectionProp>(parent_direction);
                if let Some(base) = self.a[ng].props.get::<SpacingBaseValue>() {
                    layered_spacings::apply_base_value(&mut self.a[ng].props, base);
                }
                if self.should_calculate_minimum_graph_size(elknode) {
                    for p in self.elk.nodes[elknode as usize].ports.clone() {
                        self.ensure_defined_port_side(ng, p);
                    }
                    self.calculate_minimum_graph_size(elknode, ng);
                }
                nested = Some(ng);
            }
            let mut parent_lgraph = lgraph;
            if let Some(parent) = self.elk.nodes[elknode as usize].parent {
                if let Some(LElem::Node(pn)) = self.map.get(&ck(Connectable::Node(parent))) {
                    parent_lgraph = self.a[*pn].nested.expect("nested graph");
                }
            }
            let lnode = self.transform_node(elknode, parent_lgraph);
            if let Some(ng) = nested {
                self.a[lnode].nested = Some(ng);
                self.a[ng].parent = Some(lnode);
                self.ensure_no_model_order_strategies(lnode, ng);
                queue.extend(self.elk.nodes[elknode as usize].children.iter().copied());
            }
        }
        self.a[lgraph].props.set::<MaxModelOrderNodes>(Some(index));
        self.a[lgraph]
            .props
            .set::<CbNumModelOrderGroups>(Some(cb_groups.len() as i32));

        index = 0;
        queue.push_back(elkgraph);
        while let Some(graph_node) = queue.pop_front() {
            for e in self.elk.nodes[graph_node as usize].edges.clone() {
                check_edge_validity(self.elk, e);
                if self.needs_model_order_based_on_parent(elkgraph) {
                    self.elk.edges[e as usize]
                        .props
                        .set::<ModelOrder>(Some(index));
                    index += 1;
                }
                let source = shape_node(self.elk, self.elk.edges[e as usize].sources[0]);
                let target = shape_node(self.elk, self.elk.edges[e as usize].targets[0]);
                if self.elk.edges[e as usize].props.get::<NoLayout>()
                    || self.node_props(source).get::<NoLayout>()
                    || self.node_props(target).get::<NoLayout>()
                {
                    continue;
                }
                let inside_self_loop = is_selfloop(self.elk, e)
                    && self.node_props(source).get::<InsideSelfLoopsActivate>()
                    && self.elk.edges[e as usize].props.get::<InsideSelfLoopsYo>();
                let mut parent_elk_graph = graph_node;
                if inside_self_loop || is_descendant(self.elk, target, source) {
                    parent_elk_graph = source;
                } else if is_descendant(self.elk, source, target) {
                    parent_elk_graph = target;
                }
                let mut parent_lgraph = lgraph;
                if let Some(LElem::Node(pn)) =
                    self.map.get(&ck(Connectable::Node(parent_elk_graph)))
                {
                    parent_lgraph = self.a[*pn].nested.expect("nested graph");
                }
                let ledge = self.transform_edge(e, parent_elk_graph, parent_lgraph);
                let origin = self.find_coordinate_system_origin(e, elkgraph, lgraph);
                self.a[ledge].props.set::<CoordinateSystemOrigin>(origin);
            }
            let hierarchy = self.node_props(graph_node).get::<HierarchyHandlingProp>()
                == HierarchyHandling::IncludeChildren;
            if hierarchy {
                for child in self.elk.nodes[graph_node as usize].children.clone() {
                    let uses_layered = self.uses_elk_layered(child);
                    let same_run = self.node_props(child).get::<HierarchyHandlingProp>()
                        == HierarchyHandling::IncludeChildren;
                    if uses_layered && same_run {
                        queue.push_back(child);
                    }
                }
            }
        }
    }

    /// `needsModelOrder(child)`.
    fn needs_model_order(&mut self, child: ElkIndex) -> bool {
        let parent = self.elk.nodes[child as usize]
            .parent
            .expect("child node has a parent");
        self.needs_model_order_based_on_parent(parent)
            && !self
                .node_props(child)
                .get::<ConsiderModelOrderNoModelOrder>()
    }

    /// `needsModelOrderBasedOnParent(elkgraph)`.
    fn needs_model_order_based_on_parent(&self, g: ElkIndex) -> bool {
        let p = &self.elk.nodes[g as usize].props;
        let cb = p.get::<CycleBreakingStrategyProp>();
        let cycle_breaking = matches!(
            cb,
            CycleBreakingStrategy::ModelOrder
                | CycleBreakingStrategy::BfsNodeOrder
                | CycleBreakingStrategy::DfsNodeOrder
                | CycleBreakingStrategy::GreedyModelOrder
                | CycleBreakingStrategy::SccConnectivity
                | CycleBreakingStrategy::SccNodeType
        );
        // BF_MODEL_ORDER and DF_MODEL_ORDER layering are not ported, so the
        // layering strategy never asks for a model order here.
        let layering = matches!(
            p.get::<LayeringNodePromotionStrategy>(),
            NodePromotionStrategy::ModelOrderLeftToRight
                | NodePromotionStrategy::ModelOrderRightToLeft
        );
        let crossing_minimization = p.get::<ConsiderModelOrderStrategy>() != OrderingStrategy::None
            || p.get::<CrossingMinimizationForceNodeModelOrder>()
            || p.get::<ConsiderModelOrderComponents>() != ComponentOrderingStrategy::None
            || p.get::<ConsiderModelOrderCrossingCounterNodeInfluence>() != 0.0
            || p.get::<ConsiderModelOrderCrossingCounterPortInfluence>() != 0.0;
        cycle_breaking || layering || crossing_minimization
    }

    /// `ensureNoModelOrderStrategies(lnode, nestedGraph)`.
    fn ensure_no_model_order_strategies(&self, lnode: NodeId, nested: GraphId) {
        let p = &self.a[nested].props;
        let cb = p.get::<CycleBreakingStrategyProp>();
        let mut setting: Option<String> = match cb {
            CycleBreakingStrategy::ModelOrder
            | CycleBreakingStrategy::GreedyModelOrder
            | CycleBreakingStrategy::SccConnectivity
            | CycleBreakingStrategy::SccNodeType => Some(format!(
                "org.eclipse.elk.layered.cycleBreaking.strategy {}",
                cb.name()
            )),
            CycleBreakingStrategy::DfsNodeOrder | CycleBreakingStrategy::BfsNodeOrder => {
                if p.get::<ConsiderModelOrderGroupModelOrderCbGroupOrderStrategy>()
                    == GroupOrderStrategy::Enforced
                {
                    Some(format!(
                        "org.eclipse.elk.layered.cycleBreaking.strategy {} with ENFORCED group order",
                        cb.name()
                    ))
                } else {
                    None
                }
            }
            _ => None,
        };
        let os = p.get::<ConsiderModelOrderStrategy>();
        if setting.is_none() && os != OrderingStrategy::None {
            setting = Some(format!(
                "org.eclipse.elk.layered.considerModelOrder.strategy {}",
                os.name()
            ));
        }
        if setting.is_none()
            && p.get::<CrossingMinimizationForceNodeModelOrder>()
            && p.get::<CrossingMinimizationStrategyProp>()
                == CrossingMinimizationStrategy::LayerSweep
        {
            setting = Some(
                "org.eclipse.elk.layered.crossingMinimization.forceNodeModelOrder true".into(),
            );
        }
        if let Some(s) = setting {
            panic!(
                "UnsupportedConfigurationException: node {lnode:?} sets {s}, but it is laid out as part \
                 of its parent's hierarchy (INCLUDE_CHILDREN), which does not support model order \
                 strategies in nested graphs"
            );
        }
    }

    /// `hasInsideSelfLoops(elknode)`.
    fn has_inside_self_loops(&self, n: ElkIndex) -> bool {
        if self.elk.nodes[n as usize]
            .props
            .get::<InsideSelfLoopsActivate>()
        {
            for e in all_outgoing_edges(self.elk, n) {
                if is_selfloop(self.elk, e)
                    && self.elk.edges[e as usize].props.get::<InsideSelfLoopsYo>()
                {
                    return true;
                }
            }
        }
        false
    }

    /// `findCoordinateSystemOrigin(elkedge, topLevelElkGraph, topLevelLGraph)`.
    fn find_coordinate_system_origin(
        &self,
        e: ElkIndex,
        top_elk: ElkIndex,
        top_lgraph: GraphId,
    ) -> Option<GraphId> {
        let source = shape_node(self.elk, self.elk.edges[e as usize].sources[0]);
        let target = shape_node(self.elk, self.elk.edges[e as usize].targets[0]);
        if self.elk.nodes[source as usize].parent == self.elk.nodes[target as usize].parent {
            return None;
        }
        if is_descendant(self.elk, target, source) {
            return None;
        }
        let origin = self.elk.edges[e as usize].container?;
        if origin == top_elk {
            return Some(top_lgraph);
        }
        if let Some(LElem::Node(n)) = self.map.get(&ck(Connectable::Node(origin))) {
            if let Some(g) = self.a[*n].nested {
                return Some(g);
            }
        }
        None
    }

    /// `createLGraph(elkgraph)`.
    fn create_lgraph(&mut self, n: ElkIndex) -> GraphId {
        let lg = self.a.new_graph();
        let props = self.elk.nodes[n as usize].props.clone();
        self.a[lg].props.copy_from(&props);
        if self.a[lg].props.get::<DirectionProp>() == Direction::Undefined {
            let d = util::get_direction(self.a, lg);
            self.a[lg].props.set::<DirectionProp>(d);
        }
        // LABEL_MANAGER: never set (label management is not ported).
        self.a[lg].props.set::<OriginProp>(Some(Origin::ElkNode(n)));
        self.a[lg].props.set::<GraphPropertiesProp>(EnumSet::none());
        let label_padding = compute_inside_node_label_padding(self.elk, n, Direction::Right);
        let node_padding = get_stored::<Padding>(&mut self.a[lg].props);
        add_padding(&mut self.a[lg].padding, node_padding);
        add_padding(&mut self.a[lg].padding, label_padding);
        lg
    }

    /// `checkExternalPorts(elkgraph, graphProperties)`.
    fn check_external_ports(&mut self, n: ElkIndex, lgraph: GraphId) {
        let enable_self_loops = self.node_props(n).get::<InsideSelfLoopsActivate>();
        let plp = get_stored::<PortLabelsPlacement>(self.node_props(n));
        let mut has_external_ports = false;
        let mut has_hyperedges = false;
        for p in self.elk.nodes[n as usize].ports.clone() {
            if has_external_ports && has_hyperedges {
                break;
            }
            let mut external_port_edges = 0;
            for e in all_incident_edges_of_port(self.elk, p) {
                let edge = &self.elk.edges[e as usize];
                let inside_self_loop = enable_self_loops
                    && is_selfloop(self.elk, e)
                    && edge.props.get::<InsideSelfLoopsYo>();
                let connects_to_child = if edge.sources.contains(&Connectable::Port(p)) {
                    Some(n) == self.elk.nodes[shape_node(self.elk, edge.targets[0]) as usize].parent
                } else {
                    Some(n) == self.elk.nodes[shape_node(self.elk, edge.sources[0]) as usize].parent
                };
                if inside_self_loop || connects_to_child {
                    external_port_edges += 1;
                    if external_port_edges > 1 {
                        break;
                    }
                }
            }
            if external_port_edges > 0
                || (plp.contains(PortLabelPlacement::Inside)
                    && !self.elk.ports[p as usize].labels.is_empty())
            {
                has_external_ports = true;
            }
            if external_port_edges > 1 {
                has_hyperedges = true;
            }
        }
        let gp = self.a[lgraph].props.get_mut::<GraphPropertiesProp>();
        if has_external_ports {
            gp.insert(GraphProperties::ExternalPorts);
        }
        if has_hyperedges {
            gp.insert(GraphProperties::Hyperedges);
        }
    }

    /// `transformExternalPort(elkgraph, lgraph, elkport)`.
    fn transform_external_port(&mut self, n: ElkIndex, lgraph: GraphId, p: ElkIndex) {
        let port = &self.elk.ports[p as usize];
        let position = KVector::new(port.x + port.width / 2.0, port.y + port.height / 2.0);
        let port_size = KVector::new(port.width, port.height);
        let net_flow = self.calculate_net_flow(p);
        let pc = self.node_props(n).get::<PortConstraintsProp>();
        let side = self.elk.ports[p as usize].props.get::<PortSideProp>();
        if !self.elk.ports[p as usize].props.has::<PortBorderOffset>() {
            let port = &self.elk.ports[p as usize];
            let offset = if port.x == 0.0 && port.y == 0.0 {
                0.0
            } else {
                calc_port_offset(self.elk, p, side)
            };
            self.elk.ports[p as usize]
                .props
                .set::<PortBorderOffset>(offset);
        }
        let graph_size = KVector::new(
            self.elk.nodes[n as usize].width,
            self.elk.nodes[n as usize].height,
        );
        let direction = self.a[lgraph].props.get::<DirectionProp>();
        let dummy = util::create_external_port_dummy(
            self.a,
            &mut self.elk.ports[p as usize].props,
            pc,
            side,
            net_flow,
            graph_size,
            position,
            port_size,
            direction,
            lgraph,
        );
        self.a[dummy]
            .props
            .set::<OriginProp>(Some(Origin::ElkPort(p)));
        let dummy_port = self.a[dummy].ports[0];
        self.a[dummy_port].connected_to_external_nodes = self.is_connected_to_external_nodes(p);
        self.a[dummy]
            .props
            .set::<PortLabelsPlacement>(EnumSet::of(&[PortLabelPlacement::Outside]));
        let plp = get_stored::<PortLabelsPlacement>(self.node_props(n));
        let inside_port_labels = plp.contains(PortLabelPlacement::Inside);
        for l in self.elk.ports[p as usize].labels.clone() {
            if label_is_laid_out(self.elk, l) {
                let ll = self.transform_label(l);
                self.a[dummy_port].labels.push(ll);
                if !inside_port_labels {
                    let plp = get_stored::<PortLabelsPlacement>(self.node_props(n));
                    if is_fixed_port_label_placement(plp) {
                        panic!("ElkGraphImporter: fixed port label placement is not supported");
                    }
                    match side {
                        PortSide::East | PortSide::West => self.a[ll].size.x = 0.0,
                        PortSide::North | PortSide::South => self.a[ll].size.y = 0.0,
                        PortSide::Undefined => {}
                    }
                }
            }
        }
        let parent = self.elk.nodes[n as usize].parent;
        let (lph, lpv, ll) = match parent {
            Some(pa) => {
                let pp = &self.elk.nodes[pa as usize].props;
                (
                    pp.get::<SpacingLabelPortHorizontal>(),
                    pp.get::<SpacingLabelPortVertical>(),
                    pp.get::<SpacingLabelLabel>(),
                )
            }
            None => panic!("ElkGraphImporter: external ports on the root graph are not supported"),
        };
        self.a[dummy].props.set::<SpacingLabelPortHorizontal>(lph);
        self.a[dummy].props.set::<SpacingLabelPortVertical>(lpv);
        self.a[dummy].props.set::<SpacingLabelLabel>(ll);
        self.a[lgraph].layerless.push(dummy);
        self.map
            .insert(ck(Connectable::Port(p)), LElem::Node(dummy));
    }

    /// `calculateNetFlow(elkport)`.
    fn calculate_net_flow(&self, p: ElkIndex) -> i32 {
        let graph = self.elk.ports[p as usize].parent;
        let inside_enabled = self.elk.nodes[graph as usize]
            .props
            .get::<InsideSelfLoopsActivate>();
        let (mut output_vote, mut input_vote) = (0, 0);
        for e in outgoing_edges(self.elk, Connectable::Port(p)) {
            let self_loop = is_selfloop(self.elk, e);
            let inside = self_loop
                && inside_enabled
                && self.elk.edges[e as usize].props.get::<InsideSelfLoopsYo>();
            let target = shape_node(self.elk, self.elk.edges[e as usize].targets[0]);
            if self_loop && inside {
                input_vote += 1;
            } else if self_loop && !inside {
                output_vote += 1;
            } else if self.elk.nodes[target as usize].parent == Some(graph) || target == graph {
                input_vote += 1;
            } else {
                output_vote += 1;
            }
        }
        for e in incoming_edges(self.elk, Connectable::Port(p)) {
            let self_loop = is_selfloop(self.elk, e);
            let inside = self_loop
                && inside_enabled
                && self.elk.edges[e as usize].props.get::<InsideSelfLoopsYo>();
            let source = shape_node(self.elk, self.elk.edges[e as usize].sources[0]);
            if self_loop && inside {
                output_vote += 1;
            } else if self_loop && !inside {
                input_vote += 1;
            } else if self.elk.nodes[source as usize].parent == Some(graph) || source == graph {
                output_vote += 1;
            } else {
                input_vote += 1;
            }
        }
        output_vote - input_vote
    }

    /// `isConnectedToExternalNodes(elkport)`.
    fn is_connected_to_external_nodes(&self, p: ElkIndex) -> bool {
        let parent = self.elk.ports[p as usize].parent;
        for e in outgoing_edges(self.elk, Connectable::Port(p)) {
            let t = shape_node(self.elk, self.elk.edges[e as usize].targets[0]);
            if !is_descendant(self.elk, t, parent) {
                return true;
            }
        }
        for e in incoming_edges(self.elk, Connectable::Port(p)) {
            let s = shape_node(self.elk, self.elk.edges[e as usize].sources[0]);
            if !is_descendant(self.elk, s, parent) {
                return true;
            }
        }
        false
    }

    /// `transformNode(elknode, lgraph)`.
    fn transform_node(&mut self, n: ElkIndex, lgraph: GraphId) -> NodeId {
        let lnode = self.a.new_node(lgraph);
        let props = self.elk.nodes[n as usize].props.clone();
        self.a[lnode].props.copy_from(&props);
        self.a[lnode]
            .props
            .set::<OriginProp>(Some(Origin::ElkNode(n)));
        let en = &self.elk.nodes[n as usize];
        self.a[lnode].size = KVector::new(en.width, en.height);
        self.a[lnode].pos = KVector::new(en.x, en.y);
        self.a[lgraph].layerless.push(lnode);
        self.map
            .insert(ck(Connectable::Node(n)), LElem::Node(lnode));
        if !self.elk.nodes[n as usize].children.is_empty()
            || self.node_props(n).get::<InsideSelfLoopsActivate>()
        {
            self.a[lnode].props.set::<CompoundNode>(true);
        }
        let pc = self.a[lnode].props.get::<PortConstraintsProp>();
        if pc == PortConstraints::Undefined {
            self.a[lnode]
                .props
                .set::<PortConstraintsProp>(PortConstraints::Free);
        } else if pc != PortConstraints::Free {
            self.a[lgraph]
                .props
                .get_mut::<GraphPropertiesProp>()
                .insert(GraphProperties::NonFreePorts);
        }
        let mut port_model_order = 0;
        let direction = self.a[lgraph].props.get::<DirectionProp>();
        for p in self.elk.nodes[n as usize].ports.clone() {
            if self.needs_model_order(n) {
                self.elk.ports[p as usize]
                    .props
                    .set::<ModelOrder>(Some(port_model_order));
                port_model_order += 1;
            }
            if !self.elk.ports[p as usize].props.get::<NoLayout>() {
                self.transform_port(p, lnode, lgraph, direction, pc);
            }
        }
        for l in self.elk.nodes[n as usize].labels.clone() {
            if label_is_laid_out(self.elk, l) {
                let ll = self.transform_label(l);
                self.a[lnode].labels.push(ll);
            }
        }
        if self.a[lnode].props.get::<CommentBox>() {
            self.a[lgraph]
                .props
                .get_mut::<GraphPropertiesProp>()
                .insert(GraphProperties::Comments);
        }
        if self.a[lnode].props.get::<Hypernode>() {
            let gp = self.a[lgraph].props.get_mut::<GraphPropertiesProp>();
            gp.insert(GraphProperties::Hypernodes);
            gp.insert(GraphProperties::Hyperedges);
            self.a[lnode]
                .props
                .set::<PortConstraintsProp>(PortConstraints::Free);
        }
        lnode
    }

    /// `transformPort(elkport, parentLNode, graphProperties, layoutDirection, portConstraints)`.
    fn transform_port(
        &mut self,
        p: ElkIndex,
        lnode: NodeId,
        lgraph: GraphId,
        direction: Direction,
        pc: PortConstraints,
    ) -> PortId {
        let lport = self.a.new_port();
        let props = self.elk.ports[p as usize].props.clone();
        self.a[lport].props.copy_from(&props);
        let side = self.elk.ports[p as usize].props.get::<PortSideProp>();
        self.a.set_side(lport, side);
        self.a[lport]
            .props
            .set::<OriginProp>(Some(Origin::ElkPort(p)));
        self.a.set_node(lport, Some(lnode));
        let ep = &self.elk.ports[p as usize];
        self.a[lport].size = KVector::new(ep.width, ep.height);
        self.a[lport].pos = KVector::new(ep.x, ep.y);
        self.map
            .insert(ck(Connectable::Port(p)), LElem::Port(lport));
        let parent = self.elk.ports[p as usize].parent;
        let mut to_descendants = outgoing_edges(self.elk, Connectable::Port(p))
            .into_iter()
            .flat_map(|e| self.elk.edges[e as usize].targets.clone())
            .any(|t| is_descendant(self.elk, shape_node(self.elk, t), parent));
        if !to_descendants {
            to_descendants = incoming_edges(self.elk, Connectable::Port(p))
                .into_iter()
                .flat_map(|e| self.elk.edges[e as usize].sources.clone())
                .any(|s| is_descendant(self.elk, shape_node(self.elk, s), parent));
        }
        if !to_descendants {
            to_descendants = outgoing_edges(self.elk, Connectable::Port(p))
                .into_iter()
                .any(|e| {
                    is_selfloop(self.elk, e)
                        && self.elk.edges[e as usize].props.get::<InsideSelfLoopsYo>()
                });
        }
        self.a[lport].props.set::<InsideConnections>(to_descendants);
        let anchor = self.elk.ports[p as usize].props.get::<PortAnchor>();
        util::initialize_port(self.a, lport, pc, direction, anchor);
        for l in self.elk.ports[p as usize].labels.clone() {
            if label_is_laid_out(self.elk, l) {
                let ll = self.transform_label(l);
                self.a[lport].labels.push(ll);
            }
        }
        let side = self.a[lport].side;
        let ns = match direction {
            Direction::Left | Direction::Right => {
                side == PortSide::North || side == PortSide::South
            }
            Direction::Up | Direction::Down => side == PortSide::East || side == PortSide::West,
            Direction::Undefined => false,
        };
        if ns {
            self.a[lgraph]
                .props
                .get_mut::<GraphPropertiesProp>()
                .insert(GraphProperties::NorthSouthPorts);
        }
        lport
    }

    /// `transformEdge(elkedge, elkparent, lgraph)`.
    fn transform_edge(&mut self, e: ElkIndex, elkparent: ElkIndex, lgraph: GraphId) -> EdgeId {
        check_edge_validity(self.elk, e);
        let source_shape = self.elk.edges[e as usize].sources[0];
        let target_shape = self.elk.edges[e as usize].targets[0];
        let source_node = shape_node(self.elk, source_shape);
        let target_node = shape_node(self.elk, target_shape);
        let section = self.elk.edges[e as usize].sections.first().cloned();
        let as_node = |x: Option<&LElem>| match x {
            Some(LElem::Node(n)) => Some(*n),
            _ => None,
        };
        let mut source_lnode = as_node(self.map.get(&ck(Connectable::Node(source_node))));
        let mut target_lnode = as_node(self.map.get(&ck(Connectable::Node(target_node))));
        let mut source_lport = None;
        let mut target_lport = None;
        if let Connectable::Port(_) = source_shape {
            match self.map.get(&ck(source_shape)) {
                Some(LElem::Port(p)) => source_lport = Some(*p),
                Some(LElem::Node(n)) => {
                    source_lnode = Some(*n);
                    source_lport = Some(self.a[*n].ports[0]);
                }
                None => {}
            }
        }
        if let Connectable::Port(_) = target_shape {
            match self.map.get(&ck(target_shape)) {
                Some(LElem::Port(p)) => target_lport = Some(*p),
                Some(LElem::Node(n)) => {
                    target_lnode = Some(*n);
                    target_lport = Some(self.a[*n].ports[0]);
                }
                None => {}
            }
        }
        let (Some(source_lnode), Some(target_lnode)) = (source_lnode, target_lnode) else {
            panic!(
                "UnsupportedGraphException: the source or the target of edge {} could not be found",
                self.elk.edges[e as usize].id
            );
        };
        let ledge = self.a.new_edge();
        let props = self.elk.edges[e as usize].props.clone();
        self.a[ledge].props.copy_from(&props);
        self.a[ledge]
            .props
            .set::<OriginProp>(Some(Origin::ElkEdge(e)));
        self.a[ledge].props.remove::<JunctionPoints>();
        if source_lnode == target_lnode {
            self.a[lgraph]
                .props
                .get_mut::<GraphPropertiesProp>()
                .insert(GraphProperties::SelfLoops);
        }
        let container = self.elk.edges[e as usize].container;
        let source_lport = match source_lport {
            Some(p) => p,
            None => {
                let mut ty = PortType::Output;
                let mut point = None;
                if let Some(s) = &section {
                    if self.a[source_lnode]
                        .props
                        .get::<PortConstraintsProp>()
                        .is_side_fixed()
                    {
                        let mut sp = s.start;
                        to_absolute(self.elk, &mut sp, container);
                        to_relative(self.elk, &mut sp, Some(elkparent));
                        if is_descendant(self.elk, target_node, source_node) {
                            ty = PortType::Input;
                            sp += self.a[source_lnode].pos;
                        }
                        point = Some(sp);
                    }
                }
                util::create_port(self.a, source_lnode, point, ty, lgraph)
            }
        };
        let target_lport = match target_lport {
            Some(p) => p,
            None => {
                let mut point = None;
                if let Some(s) = &section {
                    if self.a[target_lnode]
                        .props
                        .get::<PortConstraintsProp>()
                        .is_side_fixed()
                    {
                        let mut tp = s.end;
                        to_absolute(self.elk, &mut tp, container);
                        to_relative(self.elk, &mut tp, Some(elkparent));
                        point = Some(tp);
                    }
                }
                let tg = self.a.node_graph(target_lnode).expect("node graph");
                util::create_port(self.a, target_lnode, point, PortType::Input, tg)
            }
        };
        self.a.set_source(ledge, Some(source_lport));
        self.a.set_target(ledge, Some(target_lport));
        if self.a[source_lport].incoming.len() > 1
            || self.a[source_lport].outgoing.len() > 1
            || self.a[target_lport].incoming.len() > 1
            || self.a[target_lport].outgoing.len() > 1
        {
            self.a[lgraph]
                .props
                .get_mut::<GraphPropertiesProp>()
                .insert(GraphProperties::Hyperedges);
        }
        for l in self.elk.edges[e as usize].labels.clone() {
            if label_is_laid_out(self.elk, l) {
                let ll = self.transform_label(l);
                self.a[ledge].labels.push(ll);
                match self.a[ll].props.get::<EdgeLabelsPlacement>() {
                    EdgeLabelPlacement::Head | EdgeLabelPlacement::Tail => {
                        self.a[lgraph]
                            .props
                            .get_mut::<GraphPropertiesProp>()
                            .insert(GraphProperties::EndLabels);
                    }
                    EdgeLabelPlacement::Center => {
                        self.a[lgraph]
                            .props
                            .get_mut::<GraphPropertiesProp>()
                            .insert(GraphProperties::CenterLabels);
                        self.a[ll]
                            .props
                            .set::<EdgeLabelsPlacement>(EdgeLabelPlacement::Center);
                    }
                }
            }
        }
        let cms = self.a[lgraph]
            .props
            .get::<CrossingMinimizationStrategyProp>();
        let nps = self.a[lgraph].props.get::<NodePlacementStrategyProp>();
        let _ = (cms, nps);
        // Bend points are only imported for interactive crossing minimization or
        // node placement, neither of which this port provides.
        ledge
    }

    /// `transformLabel(elklabel)`.
    fn transform_label(&mut self, l: ElkIndex) -> LabelId {
        let el = &self.elk.labels[l as usize];
        let ll = self.a.new_label(&el.text);
        let props = el.props.clone();
        let (pos, size) = (KVector::new(el.x, el.y), KVector::new(el.width, el.height));
        self.a[ll].props.copy_from(&props);
        self.a[ll]
            .props
            .set::<OriginProp>(Some(Origin::ElkLabel(l)));
        self.a[ll].size = size;
        self.a[ll].pos = pos;
        ll
    }
}

/// `LPadding.add(ElkPadding)`.
fn add_padding(p: &mut Spacing, o: Spacing) {
    p.top += o.top;
    p.right += o.right;
    p.bottom += o.bottom;
    p.left += o.left;
}

/// `PortLabelPlacement.isFixed(placement)`.
pub(crate) fn is_fixed_port_label_placement(p: EnumSet<PortLabelPlacement>) -> bool {
    !p.contains(PortLabelPlacement::Inside) && !p.contains(PortLabelPlacement::Outside)
}

/// `checkEdgeValidity(edge)`.
fn check_edge_validity(elk: &ElkGraph, e: ElkIndex) {
    let edge = &elk.edges[e as usize];
    if edge.sources.is_empty() {
        panic!("UnsupportedGraphException: Edges must have a source.");
    } else if edge.targets.is_empty() {
        panic!("UnsupportedGraphException: Edges must have a target.");
    } else if is_hyperedge(elk, e) {
        panic!("UnsupportedGraphException: Hyperedges are not supported.");
    }
}

/// The labels of an owner (unused helper kept for symmetry with Java's API).
#[allow(dead_code)]
fn owner_labels(elk: &ElkGraph, owner: LabelOwner) -> Vec<ElkIndex> {
    elk.labels_of(owner).to_vec()
}

#[allow(dead_code)]
fn unique<T: Eq + std::hash::Hash + Copy>(v: &[T]) -> HashSet<T> {
    v.iter().copied().collect()
}
