//! `edgeLabelNodes.ts`: each labelled edge's label becomes a node of its own, tied to the
//! edge's ends by two layout-only edges.

use crate::grid::hash::HashMap;

use super::{Data, Edge, Node};

/// `labelNodeIdOf`.
pub(crate) fn label_node_id_of(edge_id: &str) -> String {
    format!("\0edge-label\0{edge_id}")
}

fn container_of(node: &Node) -> Option<&str> {
    if node.is_group && node.parent().is_none_or(str::is_empty) {
        Some(node.id.as_str())
    } else {
        node.parent()
    }
}

/// `createEdgeLabelNodes`.
pub(crate) fn create_edge_label_nodes(data: &mut Data) {
    let mut by_id: HashMap<&str, usize> =
        HashMap::with_capacity_and_hasher(data.nodes.len(), Default::default());
    for (i, n) in data.nodes.iter().enumerate() {
        by_id.insert(n.id.as_str(), i);
    }
    let mut add_nodes: Vec<Node> = Vec::new();
    let mut add_edges: Vec<Edge> = Vec::new();
    let mut stamped: Vec<(usize, String)> = Vec::new();
    for (ei, edge) in data.edges.iter().enumerate() {
        let Some(label) = edge.label else { continue };
        if edge.is_layout_only || edge.label_node_id.as_deref().is_some_and(|l| !l.is_empty()) {
            continue;
        }
        let (Some(&s), Some(&t)) = (by_id.get(edge.start.as_str()), by_id.get(edge.end.as_str()))
        else {
            continue;
        };
        let (source, target) = (&data.nodes[s], &data.nodes[t]);
        let id = label_node_id_of(&edge.id);
        let cross = container_of(source) != container_of(target);
        let lane = if cross {
            container_of(target)
        } else {
            container_of(source)
        };
        add_nodes.push(Node {
            id: id.clone(),
            edge_start: Some(edge.start.clone()),
            edge_end: Some(edge.end.clone()),
            shape: Some("labelRect".into()),
            width: Some(label.width),
            height: Some(label.height),
            is_edge_label: true,
            is_dummy: true,
            is_group: false,
            parent_id: lane.map(str::to_string),
            ..Node::default()
        });
        add_edges.push(Edge {
            id: format!("{}\0to-label", edge.id),
            start: edge.start.clone(),
            end: id.clone(),
            is_layout_only: true,
            ..Edge::default()
        });
        add_edges.push(Edge {
            id: format!("{}\0from-label", edge.id),
            start: id.clone(),
            end: edge.end.clone(),
            is_layout_only: true,
            ..Edge::default()
        });
        stamped.push((ei, id));
    }
    for (ei, id) in stamped {
        data.edges[ei].label_node_id = Some(id);
    }
    data.nodes.extend(add_nodes);
    data.edges.extend(add_edges);
}
