//! `SortByInputModelProcessor`: sorts nodes and ports by the model order
//! before crossing minimization.

use super::preserveorder::collections_sort;
use super::preserveorder::model_order_node_comparator::ModelOrderNodeComparator;
use super::preserveorder::model_order_port_comparator::ModelOrderPortComparator;
use crate::elk::layered::graph::{Arena, GraphId, NodeId, PortId};
use crate::elk::layered::options::{NodeType, PortConstraints};
use crate::elk::layered::props::{
    ConsiderModelOrderGroupModelOrderCmGroupOrderStrategy, ConsiderModelOrderLongEdgeStrategy,
    ConsiderModelOrderPortModelOrder, ConsiderModelOrderStrategy, LongEdgeTarget,
    LongEdgeTargetNode, ModelOrder, PortConstraintsProp, Reversed, TargetNodeModelOrder,
};

/// `SortByInputModelProcessor.process`.
pub(crate) fn process(a: &mut Arena, g: GraphId) {
    let strategy = a[g].props.get::<ConsiderModelOrderStrategy>();
    let long_edge = a[g].props.get::<ConsiderModelOrderLongEdgeStrategy>();
    let group = a[g]
        .props
        .get::<ConsiderModelOrderGroupModelOrderCmGroupOrderStrategy>();
    let port_mo = a[g].props.get::<ConsiderModelOrderPortModelOrder>();
    let layers = a[g].layers.clone();
    for (layer_index, &layer) in layers.iter().enumerate() {
        a[layer].id = layer_index as i32;
        let previous_index = if layer_index == 0 { 0 } else { layer_index - 1 };
        let previous_layer = a[layers[previous_index]].nodes.clone();
        let mut cmp = ModelOrderNodeComparator::new(
            g,
            previous_layer.clone(),
            strategy,
            long_edge,
            group,
            true,
        );
        let mut nodes = std::mem::take(&mut a[layer].nodes);
        insertion_sort(a, &mut nodes, &mut cmp);
        a[layer].nodes = nodes;
        for n in a[layer].nodes.clone() {
            let pc = a[n].props.get::<PortConstraintsProp>();
            if pc != PortConstraints::FixedOrder && pc != PortConstraints::FixedPos {
                let tnmo = long_edge_target_node_preprocessing(a, n);
                let mut pcmp = ModelOrderPortComparator::new(
                    g,
                    previous_layer.clone(),
                    strategy,
                    Some(tnmo),
                    port_mo,
                );
                let mut ports = std::mem::take(&mut a[n].ports);
                collections_sort(&mut ports, |p1, p2| pcmp.compare(a, p1, p2));
                a[n].ports = ports;
            }
        }
        let mut cmp =
            ModelOrderNodeComparator::new(g, previous_layer, strategy, long_edge, group, false);
        let mut nodes = std::mem::take(&mut a[layer].nodes);
        insertion_sort(a, &mut nodes, &mut cmp);
        a[layer].nodes = nodes;
    }
}

/// `longEdgeTargetNodePreprocessing(node)`.
pub(crate) fn long_edge_target_node_preprocessing(
    a: &mut Arena,
    node: NodeId,
) -> Vec<(NodeId, i32)> {
    if let Some(m) = a[node].props.get_ref::<TargetNodeModelOrder>() {
        return m.clone();
    }
    let mut map: Vec<(NodeId, i32)> = Vec::new();
    for p in a[node].ports.clone() {
        if a[p].outgoing.is_empty() {
            continue;
        }
        let target = get_target_node(a, p);
        a[p].props.set::<LongEdgeTargetNode>(target);
        if let Some(t) = target {
            let i = map.iter().position(|(k, _)| *k == t);
            let previous = i.map_or(i32::MAX, |i| map[i].1);
            let e = a[p].outgoing[0];
            if !a[e].props.get::<Reversed>() {
                let v = a[e]
                    .props
                    .get::<ModelOrder>()
                    .expect("edge model order")
                    .min(previous);
                match i {
                    Some(i) => map[i].1 = v,
                    None => map.push((t, v)),
                }
            }
        }
    }
    a[node].props.set::<TargetNodeModelOrder>(map.clone());
    map
}

/// `getTargetNode(port)`: the target of the (long) edge leaving `port`.
pub(crate) fn get_target_node(a: &Arena, port: PortId) -> Option<NodeId> {
    let mut edge = a[port].outgoing[0];
    loop {
        let node = a.target_node(edge);
        if let Some(t) = a[node].props.get_ref::<LongEdgeTarget>() {
            return t.map(|t| a.port_node(t));
        }
        if a[node].ty != NodeType::Normal {
            match a.outgoing_edges(node).first() {
                Some(&e) => edge = e,
                None => return None,
            }
        }
        if a[node].ty == NodeType::Normal {
            return Some(node);
        }
    }
}

/// `insertionSort(layer, comparator)`.
pub(crate) fn insertion_sort(a: &Arena, layer: &mut [NodeId], cmp: &mut ModelOrderNodeComparator) {
    for i in 1..layer.len() {
        let temp = layer[i];
        let mut j = i;
        while j > 0 && cmp.compare(a, layer[j - 1], temp) > 0 {
            layer[j] = layer[j - 1];
            j -= 1;
        }
        layer[j] = temp;
    }
    cmp.clear_transitive_ordering();
}

/// `insertionSortPort(ports, comparator)`.
pub(crate) fn insertion_sort_port(
    a: &Arena,
    ports: &mut [PortId],
    cmp: &mut ModelOrderPortComparator,
) {
    for i in 1..ports.len() {
        let temp = ports[i];
        let mut j = i;
        while j > 0 && cmp.compare(a, ports[j - 1], temp) > 0 {
            ports[j] = ports[j - 1];
            j -= 1;
        }
        ports[j] = temp;
    }
    cmp.clear_transitive_ordering();
}
