//! `NetworkSimplex`: the network simplex layering of Gansner et al., "A
//! Technique for Drawing Directed Graphs" (1993), on an [`NGraph`].

use std::collections::VecDeque;

use super::n_edge::NEdgeId;
use super::n_graph::NGraph;
use super::n_node::{remove_first, NNodeId};

/// Graphs with at least this many nodes have their leaf trees removed first.
const REMOVE_SUBTREES_THRESH: usize = 40;
/// Cut values below this are negative.
const FUZZY_ST_ZERO: f64 = -1e-10;

/// `NetworkSimplex`: configure with the `with_*` methods, then [`execute`](Self::execute).
pub(crate) struct NetworkSimplex<'g> {
    previous_layering_node_counts: Option<Vec<i32>>,
    balance: bool,
    iteration_limit: i32,

    graph: &'g mut NGraph,
    edges: Vec<NEdgeId>,
    /// A linked hash set in Java: insertion order.
    tree_edges: Vec<NEdgeId>,
    sources: Vec<NNodeId>,
    edge_visited: Vec<bool>,
    post_order: i32,
    po_id: Vec<i32>,
    lowest_po_id: Vec<i32>,
    cutvalue: Vec<f64>,
    subtree_nodes_stack: Vec<(NNodeId, NEdgeId)>,
}

impl<'g> NetworkSimplex<'g> {
    /// `NetworkSimplex.forGraph(graph)`.
    pub fn for_graph(graph: &'g mut NGraph) -> Self {
        NetworkSimplex {
            previous_layering_node_counts: None,
            balance: false,
            iteration_limit: i32::MAX,
            graph,
            edges: Vec::new(),
            tree_edges: Vec::new(),
            sources: Vec::new(),
            edge_visited: Vec::new(),
            post_order: 0,
            po_id: Vec::new(),
            lowest_po_id: Vec::new(),
            cutvalue: Vec::new(),
            subtree_nodes_stack: Vec::new(),
        }
    }

    /// `withBalancing`.
    pub fn with_balancing(mut self, do_balance: bool) -> Self {
        self.balance = do_balance;
        self
    }

    /// `withPreviousLayering`: node counts per layer of components layered before.
    pub fn with_previous_layering(mut self, counts: Option<Vec<i32>>) -> Self {
        self.previous_layering_node_counts = counts;
        self
    }

    /// `withIterationLimit`.
    pub fn with_iteration_limit(mut self, limit: i32) -> Self {
        self.iteration_limit = limit;
        self
    }

    // ----- Initialization ----------------------------------------------------

    fn initialize(&mut self) {
        let g = &mut *self.graph;
        let num_nodes = g.nodes.len();
        for &n in &g.nodes {
            g.node_data[n.index()].tree_node = false;
        }
        self.po_id = vec![0; num_nodes];
        self.lowest_po_id = vec![0; num_nodes];
        self.sources = Vec::new();
        let mut the_edges = Vec::new();
        for (index, &node) in g.nodes.iter().enumerate() {
            let nd = &mut g.node_data[node.index()];
            nd.internal_id = index;
            if nd.incoming.is_empty() {
                self.sources.push(node);
            }
            the_edges.extend_from_slice(&nd.outgoing);
        }
        for (counter, &e) in the_edges.iter().enumerate() {
            g[e].internal_id = counter;
            g[e].tree_edge = false;
        }
        let num_edges = the_edges.len();
        if self.cutvalue.len() < num_edges {
            self.cutvalue = vec![0.0; num_edges];
            self.edge_visited = vec![false; num_edges];
        } else {
            self.edge_visited.fill(false);
        }
        self.edges = the_edges;
        self.tree_edges = Vec::with_capacity(self.edges.len());
        self.post_order = 1;
    }

    // ----- Network simplex -----------------------------------------------------

    /// `execute()`: assigns each node's `layer`.
    pub fn execute(mut self) {
        if self.graph.nodes.is_empty() {
            return;
        }
        for &n in &self.graph.nodes.clone() {
            self.graph[n].layer = 0;
        }

        let remove_subtrees = self.graph.nodes.len() >= REMOVE_SUBTREES_THRESH;
        if remove_subtrees {
            self.remove_subtrees();
        }
        self.initialize();
        self.feasible_tree();

        let mut e = self.leave_edge();
        let mut iter = 0;
        while let Some(leave) = e {
            if iter >= self.iteration_limit {
                break;
            }
            let enter = self.enter_edge(leave);
            self.exchange(leave, enter);
            e = self.leave_edge();
            iter += 1;
        }

        if remove_subtrees {
            self.reattach_subtrees();
        }

        if self.balance {
            let filling = self.normalize();
            self.balance(filling);
        } else {
            self.normalize();
        }
    }

    fn remove_subtrees(&mut self) {
        self.subtree_nodes_stack = Vec::new();
        let g = &mut *self.graph;
        let mut leafs: VecDeque<NNodeId> = g
            .nodes
            .iter()
            .copied()
            .filter(|&n| g[n].degree() == 1)
            .collect();
        while let Some(node) = leafs.pop_front() {
            // was the edge already removed?
            if g[node].degree() == 0 {
                continue;
            }
            let edge = g[node].connected_edges()[0];
            let is_out_edge = !g[node].outgoing.is_empty();
            let other = g[edge].other(node);
            if is_out_edge {
                remove_first(&mut g[other].incoming, &edge);
            } else {
                remove_first(&mut g[other].outgoing, &edge);
            }
            if g[other].degree() == 1 {
                leafs.push_back(other);
            }
            self.subtree_nodes_stack.push((node, edge));
            remove_first(&mut g.nodes, &node);
        }
    }

    fn reattach_subtrees(&mut self) {
        let g = &mut *self.graph;
        while let Some((node, edge)) = self.subtree_nodes_stack.pop() {
            let placed = g[edge].other(node);
            let delta = g[edge].delta;
            if g[edge].target == node {
                g[placed].outgoing.push(edge);
                g[node].layer = g[placed].layer + delta;
            } else {
                g[placed].incoming.push(edge);
                g[node].layer = g[placed].layer - delta;
            }
            g.nodes.push(node);
        }
    }

    fn feasible_tree(&mut self) {
        let sources = std::mem::take(&mut self.sources);
        self.layering_topological_numbering(&sources);
        self.sources = sources;

        if !self.edges.is_empty() {
            self.edge_visited.fill(false);
            while self.tight_tree_dfs(self.graph.nodes[0]) < self.graph.nodes.len() as i32 {
                // some nodes are still not part of the tree
                let e = self.minimal_slack().expect("minimal slack edge");
                let g = &mut *self.graph;
                let mut slack = g[g[e].target].layer - g[g[e].source].layer - g[e].delta;
                if g[g[e].target].tree_node {
                    slack = -slack;
                }
                for &node in &g.nodes {
                    let nd = &mut g.node_data[node.index()];
                    if nd.tree_node {
                        nd.layer += slack;
                    }
                }
                self.edge_visited.fill(false);
            }
            self.edge_visited.fill(false);
            self.postorder_traversal(self.graph.nodes[0]);
            self.cutvalues();
        }
    }

    fn layering_topological_numbering(&mut self, initial_root_nodes: &[NNodeId]) {
        let g = &mut *self.graph;
        let mut incident = vec![0usize; g.nodes.len()];
        for &node in &g.nodes {
            incident[g[node].internal_id] += g[node].incoming.len();
        }
        let mut roots: VecDeque<NNodeId> = initial_root_nodes.iter().copied().collect();
        while let Some(node) = roots.pop_front() {
            for i in 0..g[node].outgoing.len() {
                let edge = g[node].outgoing[i];
                let target = g[edge].target;
                let l = g[target].layer.max(g[node].layer + g[edge].delta);
                g[target].layer = l;
                let t = g[target].internal_id;
                incident[t] -= 1;
                if incident[t] == 0 {
                    roots.push_back(target);
                }
            }
        }
    }

    /// `minimalSpan(node)`: (minimal span of incoming, of outgoing edges).
    fn minimal_span(&self, node: NNodeId) -> (i32, i32) {
        let g = &*self.graph;
        let mut min_span_out = i32::MAX;
        let mut min_span_in = i32::MAX;
        for e in g[node].connected_edges() {
            let current_span = g[g[e].target].layer - g[g[e].source].layer;
            if g[e].target == node && current_span < min_span_in {
                min_span_in = current_span;
            } else if current_span < min_span_out {
                min_span_out = current_span;
            }
        }
        if min_span_in == i32::MAX {
            min_span_in = -1;
        }
        if min_span_out == i32::MAX {
            min_span_out = -1;
        }
        (min_span_in, min_span_out)
    }

    fn tight_tree_dfs(&mut self, node: NNodeId) -> i32 {
        let mut node_count = 1;
        self.graph[node].tree_node = true;
        for edge in self.graph[node].connected_edges() {
            let iid = self.graph[edge].internal_id;
            if !self.edge_visited[iid] {
                self.edge_visited[iid] = true;
                let g = &*self.graph;
                let opposite = g[edge].other(node);
                if g[edge].tree_edge {
                    node_count += self.tight_tree_dfs(opposite);
                } else if !g[opposite].tree_node
                    && g[edge].delta == g[g[edge].target].layer - g[g[edge].source].layer
                {
                    // a tight non-tree edge
                    self.graph[edge].tree_edge = true;
                    self.tree_edges.push(edge);
                    node_count += self.tight_tree_dfs(opposite);
                }
            }
        }
        node_count
    }

    fn minimal_slack(&self) -> Option<NEdgeId> {
        let g = &*self.graph;
        let mut min_slack = i32::MAX;
        let mut min_slack_edge = None;
        for &edge in &self.edges {
            let (s, t) = (g[edge].source, g[edge].target);
            if g[s].tree_node ^ g[t].tree_node {
                let cur_slack = g[t].layer - g[s].layer - g[edge].delta;
                if cur_slack < min_slack {
                    min_slack = cur_slack;
                    min_slack_edge = Some(edge);
                }
            }
        }
        min_slack_edge
    }

    fn postorder_traversal(&mut self, node: NNodeId) -> i32 {
        let mut lowest = i32::MAX;
        for edge in self.graph[node].connected_edges() {
            let iid = self.graph[edge].internal_id;
            if self.graph[edge].tree_edge && !self.edge_visited[iid] {
                self.edge_visited[iid] = true;
                let other = self.graph[edge].other(node);
                lowest = lowest.min(self.postorder_traversal(other));
            }
        }
        let id = self.graph[node].internal_id;
        self.po_id[id] = self.post_order;
        self.lowest_po_id[id] = lowest.min(self.post_order);
        self.post_order += 1;
        self.lowest_po_id[id]
    }

    /// `isInHead(node, edge)`: whether `node` is in the head component of the
    /// tree split by removing tree edge `edge`.
    fn is_in_head(&self, node: NNodeId, edge: NEdgeId) -> bool {
        let g = &*self.graph;
        let source = g[g[edge].source].internal_id;
        let target = g[g[edge].target].internal_id;
        let n = g[node].internal_id;
        let (po, low) = (&self.po_id, &self.lowest_po_id);
        if low[source] <= po[n]
            && po[n] <= po[source]
            && low[target] <= po[n]
            && po[n] <= po[target]
        {
            // node is in a descending path in the DFS tree
            return po[source] >= po[target];
        }
        po[source] < po[target]
    }

    fn cutvalues(&mut self) {
        let g = &mut *self.graph;
        let mut leafs = Vec::new();
        for &node in &g.nodes {
            let edges = g[node].connected_edges();
            let mut tree_edge_count = 0;
            let mut unknown = Vec::new();
            for e in edges {
                if g[e].tree_edge {
                    unknown.push(e);
                    tree_edge_count += 1;
                }
            }
            g.node_data[node.index()].unknown_cutvalues = unknown;
            if tree_edge_count == 1 {
                leafs.push(node);
            }
        }

        for &leaf in &leafs {
            let mut node = leaf;
            while g[node].unknown_cutvalues.len() == 1 {
                let to_determine = g[node].unknown_cutvalues[0];
                let td = to_determine.index();
                let tdi = g.edge_data[td].internal_id;
                self.cutvalue[tdi] = g.edge_data[td].weight;
                let source = g.edge_data[td].source;
                let target = g.edge_data[td].target;
                for edge in g[node].connected_edges() {
                    if edge == to_determine {
                        continue;
                    }
                    let ed = &g[edge];
                    if ed.tree_edge {
                        if source == ed.source || target == ed.target {
                            // not the same direction as to_determine
                            self.cutvalue[tdi] -= self.cutvalue[ed.internal_id] - ed.weight;
                        } else {
                            self.cutvalue[tdi] += self.cutvalue[ed.internal_id] - ed.weight;
                        }
                    } else if node == source {
                        if ed.source == node {
                            self.cutvalue[tdi] += ed.weight;
                        } else {
                            self.cutvalue[tdi] -= ed.weight;
                        }
                    } else if ed.source == node {
                        self.cutvalue[tdi] -= ed.weight;
                    } else {
                        self.cutvalue[tdi] += ed.weight;
                    }
                }
                remove_first(&mut g[source].unknown_cutvalues, &to_determine);
                remove_first(&mut g[target].unknown_cutvalues, &to_determine);
                node = if source == node { target } else { source };
            }
        }
    }

    fn leave_edge(&self) -> Option<NEdgeId> {
        let g = &*self.graph;
        self.tree_edges
            .iter()
            .copied()
            .find(|&e| g[e].tree_edge && self.cutvalue[g[e].internal_id] < FUZZY_ST_ZERO)
    }

    fn enter_edge(&self, leave: NEdgeId) -> NEdgeId {
        let g = &*self.graph;
        assert!(g[leave].tree_edge, "The input edge is not a tree edge.");
        let mut replace = None;
        let mut rep_slack = i32::MAX;
        for &edge in &self.edges {
            let (source, target) = (g[edge].source, g[edge].target);
            if self.is_in_head(source, leave) && !self.is_in_head(target, leave) {
                let slack = g[target].layer - g[source].layer - g[edge].delta;
                if slack < rep_slack {
                    rep_slack = slack;
                    replace = Some(edge);
                }
            }
        }
        replace.expect("no entering edge")
    }

    fn exchange(&mut self, leave: NEdgeId, enter: NEdgeId) {
        assert!(
            self.graph[leave].tree_edge,
            "Given leave edge is no tree edge."
        );
        assert!(
            !self.graph[enter].tree_edge,
            "Given enter edge is a tree edge already."
        );
        self.graph[leave].tree_edge = false;
        remove_first(&mut self.tree_edges, &leave);
        self.graph[enter].tree_edge = true;
        self.tree_edges.push(enter);

        let g = &*self.graph;
        let mut delta = g[g[enter].target].layer - g[g[enter].source].layer - g[enter].delta;
        if !self.is_in_head(g[enter].target, leave) {
            delta = -delta;
        }
        let shifted: Vec<NNodeId> = g
            .nodes
            .iter()
            .copied()
            .filter(|&n| !self.is_in_head(n, leave))
            .collect();
        for n in shifted {
            self.graph[n].layer += delta;
        }

        self.post_order = 1;
        self.edge_visited.fill(false);
        self.postorder_traversal(self.graph.nodes[0]);
        self.cutvalues();
    }

    /// `normalize()`: shifts the layers to start at 0 and returns the number
    /// of nodes per layer, including the previously layered components.
    fn normalize(&mut self) -> Vec<i32> {
        let g = &mut *self.graph;
        let mut highest = i32::MIN;
        let mut lowest = i32::MAX;
        for &node in &g.nodes {
            lowest = lowest.min(g[node].layer);
            highest = highest.max(g[node].layer);
        }
        let mut filling = vec![0i32; (highest - lowest + 1) as usize];
        for &node in &g.nodes {
            let nd = &mut g.node_data[node.index()];
            nd.layer -= lowest;
            filling[nd.layer as usize] += 1;
        }
        if let Some(prev) = &self.previous_layering_node_counts {
            let mut layer_id = 0;
            for &cnt in prev {
                filling[layer_id] += cnt;
                layer_id += 1;
                if filling.len() == layer_id {
                    break;
                }
            }
        }
        filling
    }

    fn balance(&mut self, mut filling: Vec<i32>) {
        for node in self.graph.nodes.clone() {
            let g = &*self.graph;
            if g[node].incoming.len() == g[node].outgoing.len() {
                let layer = g[node].layer;
                let mut new_layer = layer;
                let range = self.minimal_span(node);
                let mut i = layer - range.0 + 1;
                while i < layer + range.1 {
                    if filling[i as usize] < filling[new_layer as usize] {
                        new_layer = i;
                    }
                    i += 1;
                }
                if filling[new_layer as usize] < filling[layer as usize] {
                    filling[layer as usize] -= 1;
                    filling[new_layer as usize] += 1;
                    self.graph[node].layer = new_layer;
                }
            }
        }
    }
}
