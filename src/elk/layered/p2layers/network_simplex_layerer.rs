//! `NetworkSimplexLayerer`: layers each connected component with the network
//! simplex algorithm, minimizing the total edge length.

use crate::elk::common::networksimplex::n_edge::NEdge;
use crate::elk::common::networksimplex::n_graph::NGraph;
use crate::elk::common::networksimplex::n_node::{NNode, NNodeId};
use crate::elk::common::networksimplex::network_simplex::NetworkSimplex;
use crate::elk::layered::graph::{Arena, GraphId, NodeId};
use crate::elk::layered::props::*;

/// `ITER_LIMIT_FACTOR`.
const ITER_LIMIT_FACTOR: i32 = 4;

/// `connectedComponents`: the largest component found so far goes first.
fn connected_components(a: &mut Arena, the_nodes: &[NodeId]) -> Vec<Vec<NodeId>> {
    let mut node_visited = vec![false; the_nodes.len()];
    for (counter, &node) in the_nodes.iter().enumerate() {
        a[node].id = counter as i32;
    }
    let mut components: std::collections::VecDeque<Vec<NodeId>> = Default::default();
    for &node in the_nodes {
        if !node_visited[a[node].id as usize] {
            let mut component_nodes = Vec::new();
            connected_components_dfs(a, node, &mut node_visited, &mut component_nodes);
            if components.is_empty() || components[0].len() < component_nodes.len() {
                components.push_front(component_nodes);
            } else {
                components.push_back(component_nodes);
            }
        }
    }
    components.into_iter().collect()
}

fn connected_components_dfs(
    a: &Arena,
    node: NodeId,
    node_visited: &mut [bool],
    component_nodes: &mut Vec<NodeId>,
) {
    node_visited[a[node].id as usize] = true;
    component_nodes.push(node);
    for &port in &a[node].ports {
        for edge in a.port_connected_edges(port) {
            let opposite = a.port_node(a.other_port(edge, port));
            if !node_visited[a[opposite].id as usize] {
                connected_components_dfs(a, opposite, node_visited, component_nodes);
            }
        }
    }
}

/// `initialize`: the network simplex graph of a component; node origins are
/// indices into `the_nodes`.
fn initialize(a: &Arena, the_nodes: &[NodeId]) -> NGraph {
    let mut graph = NGraph::new();
    let mut node_map: std::collections::HashMap<NodeId, NNodeId> = Default::default();
    for (i, &l_node) in the_nodes.iter().enumerate() {
        let n = NNode::of().origin(i).create(&mut graph);
        node_map.insert(l_node, n);
    }
    let lookup = |n: NodeId| *node_map.get(&n).expect("node of the component");
    for &l_node in the_nodes {
        for l_edge in a.outgoing_edges(l_node) {
            if a.is_self_loop(l_edge) {
                continue;
            }
            // NEdge.of(lEdge) does not store the origin
            NEdge::of()
                .weight(f64::from(1.max(a[l_edge].props.get::<PriorityShortness>())))
                .delta(1)
                .source(lookup(a.source_node(l_edge)))
                .target(lookup(a.target_node(l_edge)))
                .create(&mut graph);
        }
    }
    graph
}

/// `NetworkSimplexLayerer.process`.
pub(crate) fn process(a: &mut Arena, g: GraphId) {
    let thoroughness = a[g].props.get::<Thoroughness>() * ITER_LIMIT_FACTOR;
    let the_nodes = a[g].layerless.clone();
    if the_nodes.is_empty() {
        return;
    }
    let components = connected_components(a, &the_nodes);
    let mut previous_layering_node_counts: Option<Vec<i32>> = None;
    for conn_comp in &components {
        let iter_limit = thoroughness.wrapping_mul((conn_comp.len() as f64).sqrt() as i32);
        let mut graph = initialize(a, conn_comp);
        NetworkSimplex::for_graph(&mut graph)
            .with_iteration_limit(iter_limit)
            .with_previous_layering(previous_layering_node_counts.take())
            .with_balancing(true)
            .execute();

        for &n in &graph.nodes {
            let layer = graph[n].layer as usize;
            while a[g].layers.len() <= layer {
                let l = a.new_layer(g);
                a[g].layers.push(l);
            }
            let l_node = conn_comp[graph[n].origin.expect("origin")];
            let target_layer = a[g].layers[layer];
            a.set_layer(l_node, Some(target_layer));
        }

        if components.len() > 1 {
            previous_layering_node_counts = Some(
                a[g].layers
                    .iter()
                    .map(|&l| a[l].nodes.len() as i32)
                    .collect(),
            );
        }
    }
    a[g].layerless.clear();
}
