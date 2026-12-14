//! `DepthFirstCycleBreaker`: reverses the back edges found by depth-first
//! searches started at the sources, then at the remaining nodes.

use crate::elk::layered::graph::{Arena, EdgeId, GraphId, NodeId};
use crate::elk::layered::props::*;
use crate::elk::layered::util::reverse_edge;

struct Dfs {
    visited: Vec<bool>,
    active: Vec<bool>,
    edges_to_be_reversed: Vec<EdgeId>,
}

/// `DepthFirstCycleBreaker.process`.
pub(crate) fn process(a: &mut Arena, g: GraphId) {
    let nodes = a[g].layerless.clone();
    let node_count = nodes.len();
    let mut sources = Vec::new();
    let mut st = Dfs {
        visited: vec![false; node_count],
        active: vec![false; node_count],
        edges_to_be_reversed: Vec::new(),
    };

    // The node id is the index into the arrays.
    for (index, &node) in nodes.iter().enumerate() {
        a[node].id = index as i32;
        if a.incoming_edges(node).is_empty() {
            sources.push(node);
        }
    }

    for &source in &sources {
        dfs(a, &mut st, source);
    }
    // Unvisited nodes are part of a cycle.
    for (i, &node) in nodes.iter().enumerate().take(node_count) {
        if !st.visited[i] {
            dfs(a, &mut st, node);
        }
    }

    for &edge in &st.edges_to_be_reversed {
        reverse_edge(a, edge, true);
        a[g].props.set::<Cyclic>(true);
    }
}

fn dfs(a: &Arena, st: &mut Dfs, n: NodeId) {
    let id = a[n].id as usize;
    if st.visited[id] {
        return;
    }
    st.visited[id] = true;
    st.active[id] = true;
    for out in a.outgoing_edges(n) {
        if a.is_self_loop(out) {
            continue;
        }
        let target = a.target_node(out);
        // An edge to an active node closes a cycle: a back edge.
        if st.active[a[target].id as usize] {
            st.edges_to_be_reversed.push(out);
        } else {
            dfs(a, st, target);
        }
    }
    st.active[id] = false;
}
