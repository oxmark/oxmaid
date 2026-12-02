//! `ElkGraphLayoutTransferrer`: writes the layout of a layered graph back
//! into the [`ElkGraph`] it was imported from.

use crate::elk::graph::{ElkGraph, ElkIndex};
use crate::elk::layered::graph::*;
use crate::elk::layered::options::*;
use crate::elk::layered::props::*;
use crate::elk::layered::util;
use crate::elk::math::KVector;

use super::elk_graph_importer::is_fixed_port_label_placement;
use super::elk_util::{apply_vector_chain, first_edge_section, resize_node};
use super::node_label_and_size_calculator::get_stored;

/// `applyLayout(lgraph)`.
pub(crate) fn apply_layout(elk: &mut ElkGraph, a: &mut Arena, lgraph: GraphId) {
    apply_layout_replayed(elk, a, lgraph, &|_| false);
}

/// [`apply_layout`] for tests that replay the oracle: the oracle dumps some
/// final states after the transfer, whose edges (`transferred`) already hold
/// their transferred points; their points are then used as they are.
pub(crate) fn apply_layout_replayed(
    elk: &mut ElkGraph,
    a: &mut Arena,
    lgraph: GraphId,
    transferred: &dyn Fn(EdgeId) -> bool,
) {
    let Some(Origin::ElkNode(parent_elk_node)) = a[lgraph].props.get::<OriginProp>() else {
        return;
    };
    let parent_lnode = a[lgraph].parent;
    let mut offset = a[lgraph].offset;
    let l_padding = a[lgraph].padding;
    offset.x += l_padding.left;
    offset.y += l_padding.top;
    let size_options =
        get_stored::<NodeSizeOptions>(&mut elk.nodes[parent_elk_node as usize].props);
    if size_options.contains(SizeOptions::ComputePadding) {
        let padding = elk.nodes[parent_elk_node as usize]
            .props
            .get_mut::<Padding>();
        padding.bottom = l_padding.bottom;
        padding.top = l_padding.top;
        padding.left = l_padding.left;
        padding.right = l_padding.right;
    }
    let mut edge_list = Vec::new();
    for lnode in a[lgraph].layerless.clone() {
        match a[lnode].props.get::<OriginProp>() {
            Some(Origin::ElkNode(_)) => apply_node_layout(elk, a, lnode, offset),
            Some(Origin::ElkPort(elkport)) if parent_lnode.is_none() => {
                let (w, h) = {
                    let p = &elk.ports[elkport as usize];
                    (p.width, p.height)
                };
                let port_position = util::get_external_port_position(a, lgraph, lnode, w, h);
                elk.ports[elkport as usize].x = port_position.x;
                elk.ports[elkport as usize].y = port_position.y;
            }
            _ => {}
        }
        for &port in &a[lnode].ports {
            for &edge in &a[port].outgoing {
                let target_node = a.target_node(edge);
                if !util::is_descendant(a, target_node, lnode) {
                    edge_list.push(edge);
                }
            }
        }
    }
    if let Some(parent_lnode) = parent_lnode {
        for &port in &a[parent_lnode].ports {
            for &edge in &a[port].outgoing {
                let target_node = a.target_node(edge);
                if util::is_descendant(a, target_node, parent_lnode) {
                    edge_list.push(edge);
                }
            }
        }
    }
    let routing = elk.nodes[parent_elk_node as usize]
        .props
        .get::<EdgeRoutingProp>();
    for ledge in edge_list {
        apply_edge_layout(elk, a, ledge, routing, offset, transferred(ledge));
    }
    apply_parent_node_layout(elk, a, lgraph);
    for lnode in a[lgraph].layerless.clone() {
        if let Some(nested) = a[lnode].nested {
            apply_layout_replayed(elk, a, nested, transferred);
        }
    }
}

/// `applyNodeLayout(lnode, offset)`.
fn apply_node_layout(elk: &mut ElkGraph, a: &mut Arena, lnode: NodeId, offset: KVector) {
    let Some(Origin::ElkNode(elknode)) = a[lnode].props.get::<OriginProp>() else {
        unreachable!("represents a node");
    };
    let node_id = a[lnode].props.get::<CrossingMinimizationPositionId>();
    let layer_id = a[lnode].props.get::<LayeringLayerId>();
    let en = &mut elk.nodes[elknode as usize];
    en.props.set::<CrossingMinimizationPositionId>(node_id);
    en.props.set::<LayeringLayerId>(layer_id);
    en.x = a[lnode].pos.x + offset.x;
    en.y = a[lnode].pos.y + offset.y;
    let flexible_size = {
        let g = a.node_graph(lnode).expect("node in a graph");
        a[g].props.get::<NodePlacementStrategyProp>() == NodePlacementStrategy::NetworkSimplex
            && node_flexibility(a, lnode) == NodeFlexibility::NodeSize
    };
    if !get_stored::<NodeSizeConstraints>(&mut en.props).is_empty()
        || a[lnode].nested.is_some()
        || flexible_size
    {
        en.width = a[lnode].size.x;
        en.height = a[lnode].size.y;
    }
    for &lport in &a[lnode].ports {
        if let Some(Origin::ElkPort(elkport)) = a[lport].props.get::<OriginProp>() {
            let ep = &mut elk.ports[elkport as usize];
            ep.x = a[lport].pos.x;
            ep.y = a[lport].pos.y;
            ep.props.set::<PortSideProp>(a[lport].side);
        }
    }
    let node_has_label_placement =
        !get_stored::<NodeLabelsPlacement>(&mut a[lnode].props).is_empty();
    for llabel in a[lnode].labels.clone() {
        if node_has_label_placement
            || !get_stored::<NodeLabelsPlacement>(&mut a[llabel].props).is_empty()
        {
            if let Some(Origin::ElkLabel(elklabel)) = a[llabel].props.get::<OriginProp>() {
                let el = &mut elk.labels[elklabel as usize];
                el.width = a[llabel].size.x;
                el.height = a[llabel].size.y;
                el.x = a[llabel].pos.x;
                el.y = a[llabel].pos.y;
            }
        }
    }
    let plp = get_stored::<PortLabelsPlacement>(&mut a[lnode].props);
    if !is_fixed_port_label_placement(plp) {
        for &lport in &a[lnode].ports {
            for &llabel in &a[lport].labels {
                if let Some(Origin::ElkLabel(elklabel)) = a[llabel].props.get::<OriginProp>() {
                    let el = &mut elk.labels[elklabel as usize];
                    el.width = a[llabel].size.x;
                    el.height = a[llabel].size.y;
                    el.x = a[llabel].pos.x;
                    el.y = a[llabel].pos.y;
                }
            }
        }
    }
}

/// `NodeFlexibility.getNodeFlexibility(lnode)` (`None` stands for null).
fn node_flexibility(a: &Arena, lnode: NodeId) -> NodeFlexibility {
    if a[lnode]
        .props
        .has::<NodePlacementNetworkSimplexNodeFlexibility>()
    {
        a[lnode]
            .props
            .get::<NodePlacementNetworkSimplexNodeFlexibility>()
            .unwrap_or(NodeFlexibility::None)
    } else {
        let g = a.node_graph(lnode).expect("node in a graph");
        a[g].props
            .get::<NodePlacementNetworkSimplexNodeFlexibilityDefault>()
    }
}

/// `applyEdgeLayout(ledge, routing, offset, additionalPadding)`.
fn apply_edge_layout(
    elk: &mut ElkGraph,
    a: &mut Arena,
    ledge: EdgeId,
    routing: EdgeRouting,
    offset: KVector,
    transferred: bool,
) {
    let Some(Origin::ElkEdge(elkedge)) = a[ledge].props.get::<OriginProp>() else {
        return;
    };
    let mut edge_offset = offset;
    edge_offset += calculate_hierarchical_offset(a, ledge);
    let source = a.source(ledge);
    let source_node = a.port_node(source);
    let target_node = a.target_node(ledge);
    let source_point = if util::is_descendant(a, target_node, source_node) {
        let mut p = a[source].pos + a[source].anchor;
        p -= offset;
        p
    } else {
        a.absolute_anchor(source)
    };
    if !transferred {
        a[ledge].bends.insert(0, source_point);
        let mut target_point = a.absolute_anchor(a.target(ledge));
        if let Some(target_offset) = a[ledge].props.get::<TargetOffset>() {
            target_point += target_offset;
        }
        a[ledge].bends.push(target_point);
        for b in a[ledge].bends.iter_mut() {
            *b += edge_offset;
        }
    }
    let incoming = elk.edges[elkedge as usize].sources[0];
    let outgoing = elk.edges[elkedge as usize].targets[0];
    let section = first_edge_section(elk, elkedge);
    section.incoming_shape = Some(incoming);
    section.outgoing_shape = Some(outgoing);
    apply_vector_chain(&a[ledge].bends, section);
    for &llabel in &a[ledge].labels {
        if let Some(Origin::ElkLabel(elklabel)) = a[llabel].props.get::<OriginProp>() {
            let el = &mut elk.labels[elklabel as usize];
            el.width = a[llabel].size.x;
            el.height = a[llabel].size.y;
            el.x = a[llabel].pos.x + edge_offset.x;
            el.y = a[llabel].pos.y + edge_offset.y;
            // LabelDummySwitcher.INCLUDE_LABEL only matters to Java callers.
        }
    }
    // The `getProperty` stores the default empty chain: never null.
    let junction_points = get_stored::<JunctionPoints>(&mut a[ledge].props);
    let ee = &mut elk.edges[elkedge as usize];
    match junction_points {
        Some(mut jp) => {
            if !transferred {
                for v in jp.iter_mut() {
                    *v += edge_offset;
                }
            }
            a[ledge].props.set::<JunctionPoints>(Some(jp.clone()));
            ee.props.set::<JunctionPoints>(Some(jp));
        }
        None => {
            ee.props.remove::<JunctionPoints>();
        }
    }
    if routing == EdgeRouting::Splines {
        ee.props.set::<EdgeRoutingProp>(EdgeRouting::Splines);
    } else {
        ee.props.remove::<EdgeRoutingProp>();
    }
}

/// `calculateHierarchicalOffset(ledge)`.
fn calculate_hierarchical_offset(a: &Arena, ledge: EdgeId) -> KVector {
    if let Some(target) = a[ledge].props.get::<CoordinateSystemOrigin>() {
        let mut result = KVector::default();
        let mut current = a.node_graph(a.source_node(ledge)).expect("node in a graph");
        while current != target {
            let representing = a[current].parent.expect("nested graph");
            current = a.node_graph(representing).expect("node in a graph");
            result += a[representing].pos;
            result += a[current].offset;
            result += KVector::new(a[current].padding.left, a[current].padding.top);
        }
        return result;
    }
    KVector::default()
}

/// `applyParentNodeLayout(lgraph)`.
fn apply_parent_node_layout(elk: &mut ElkGraph, a: &mut Arena, lgraph: GraphId) {
    let Some(Origin::ElkNode(elknode)) = a[lgraph].props.get::<OriginProp>() else {
        unreachable!("graph from an ElkNode");
    };
    let size_constraints_included_port_labels =
        get_stored::<NodeSizeConstraints>(&mut elk.nodes[elknode as usize].props)
            .contains(SizeConstraint::PortLabels);
    if a[lgraph].parent.is_none() {
        let graph_props = get_stored::<GraphPropertiesProp>(&mut a[lgraph].props);
        let actual_graph_size = a.graph_actual_size(lgraph);
        if graph_props.contains(GraphProperties::ExternalPorts) {
            elk.nodes[elknode as usize]
                .props
                .set::<PortConstraintsProp>(PortConstraints::FixedPos);
            resize_node(
                elk,
                elknode,
                actual_graph_size.x,
                actual_graph_size.y,
                false,
                true,
            );
        } else if !elk.nodes[elknode as usize]
            .props
            .get::<NodeSizeFixedGraphSize>()
        {
            resize_node(
                elk,
                elknode,
                actual_graph_size.x,
                actual_graph_size.y,
                true,
                true,
            );
        }
    }
    let constraints = if size_constraints_included_port_labels {
        EnumSet::of(&[SizeConstraint::PortLabels])
    } else {
        EnumSet::none()
    };
    elk.nodes[elknode as usize]
        .props
        .set::<NodeSizeConstraints>(constraints);
}

/// Which ElkGraph node a layered graph was imported from.
pub(crate) fn graph_origin(a: &Arena, g: GraphId) -> Option<ElkIndex> {
    match a[g].props.get::<OriginProp>() {
        Some(Origin::ElkNode(n)) => Some(n),
        _ => None,
    }
}
