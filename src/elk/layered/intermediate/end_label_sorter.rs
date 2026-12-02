//! `EndLabelSorter`: orders the end labels of ports with several labelled
//! edges by the edges they belong to.

use super::end_label_preprocessor::EndLabels;
use crate::elk::layered::graph::{Arena, EdgeId, GraphId, LabelId, NodeId, PortId};
use crate::elk::layered::options::{EdgeLabelPlacement, NodeType};
use crate::elk::layered::props::{EdgeLabelsPlacement, EndLabelEdge};

/// `EndLabelSorter.process`.
pub(crate) fn process(a: &mut Arena, g: GraphId) {
    for node in a.layered_nodes(g) {
        if a[node].ty == NodeType::Normal {
            process_node(a, node);
        }
    }
}

fn process_node(a: &mut Arena, node: NodeId) {
    let mut initialized = false;
    if !a[node].props.has::<EndLabels>() {
        return;
    }
    for port in a[node].ports.clone() {
        if needs_sorting(a, port) {
            if !initialized {
                let g = a.node_graph(node).expect("graph");
                initialize(a, g);
                initialized = true;
            }
            sort(a, node, port);
        }
    }
}

fn has_placement(a: &Arena, e: EdgeId, placement: EdgeLabelPlacement) -> bool {
    a[e].labels
        .iter()
        .any(|&l| a[l].props.get::<EdgeLabelsPlacement>() == placement)
}

fn needs_sorting(a: &Arena, port: PortId) -> bool {
    let n = a[port]
        .incoming
        .iter()
        .filter(|&&e| has_placement(a, e, EdgeLabelPlacement::Head))
        .count()
        + a[port]
            .outgoing
            .iter()
            .filter(|&&e| has_placement(a, e, EdgeLabelPlacement::Tail))
            .count();
    n >= 2
}

fn initialize(a: &mut Arena, g: GraphId) {
    let mut next = 0;
    for node in a.layered_nodes(g) {
        a[node].id = next;
        next += 1;
        for p in a[node].ports.clone() {
            a[p].id = next;
            next += 1;
        }
    }
}

fn sort(a: &mut Arena, node: NodeId, port: PortId) {
    let mut cells = a[node].props.get::<EndLabels>().expect("end labels");
    // `labelCellMap.get(port)` is null for a port without end labels.
    let cell = &mut cells
        .iter_mut()
        .find(|(p, _)| *p == port)
        .expect("label cell of the port")
        .1;
    let mut groups: Vec<(Option<EdgeId>, Vec<LabelId>)> = Vec::new();
    for &l in &cell.labels {
        let e = a[l].props.get::<EndLabelEdge>();
        match groups.iter_mut().find(|(x, _)| *x == e) {
            Some(g) => g.1.push(l),
            None => groups.push((e, vec![l])),
        }
    }
    groups.sort_by(|(e1, _), (e2, _)| {
        let (e1, e2) = (e1.expect("edge"), e2.expect("edge"));
        let s = a[a.source(e1)].id.cmp(&a[a.source(e2)].id);
        if s.is_ne() {
            return s;
        }
        let t = a[a.target_node(e1)].id.cmp(&a[a.target_node(e2)].id);
        if t.is_ne() {
            return t;
        }
        a[a.target(e2)].id.cmp(&a[a.target(e1)].id)
    });
    cell.labels = groups.into_iter().flat_map(|(_, l)| l).collect();
    a[node].props.set::<EndLabels>(Some(cells));
}
