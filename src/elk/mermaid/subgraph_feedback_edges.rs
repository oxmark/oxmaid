//! `subgraphFeedbackEdges.ts`: the edges that close a cycle only because a
//! subgraph is laid out as one node.

use std::collections::HashMap;

use super::find_common_ancestor::{find_common_ancestor, TreeData};

/// `EdgeEnds`: the ids of an edge's two ends.
#[derive(Clone, Debug)]
pub(crate) struct EdgeEnds {
    pub source: String,
    pub target: String,
}

const ROOT: &str = "root";

/// `childOnPath`: the ancestor of `id` that is a direct child of `ancestor_id`
/// (or `id` itself).
fn child_on_path(id: &str, ancestor_id: &str, tree: &TreeData) -> String {
    let mut current = id.to_string();
    while tree.parent_by_id.get(&current).map_or(ROOT, String::as_str) != ancestor_id {
        match tree.parent_by_id.get(&current) {
            Some(p) => current = p.clone(),
            // `parentById[current]` is undefined: JavaScript would loop on
            // `undefined`, whose parent is again `root`.
            None => return current,
        }
    }
    current
}

struct LevelEdge {
    index: usize,
    from: String,
    to: String,
    collapsed: bool,
}

/// `findSubgraphFeedbackEdges`: one flag per edge, true where the edge should
/// be laid out reversed.
pub(crate) fn find_subgraph_feedback_edges(edges: &[EdgeEnds], tree: &TreeData) -> Vec<bool> {
    let mut flags = vec![false; edges.len()];
    // lowest common subgraph -> edges between its direct children (Map order)
    let mut levels: Vec<(String, Vec<LevelEdge>)> = Vec::new();
    for (index, EdgeEnds { source, target }) in edges.iter().enumerate() {
        if source == target {
            continue;
        }
        let ancestor = find_common_ancestor(source, target, tree);
        if &ancestor == source || &ancestor == target {
            continue;
        }
        let from = child_on_path(source, &ancestor, tree);
        let to = child_on_path(target, &ancestor, tree);
        let collapsed = &from != source || &to != target;
        let edge = LevelEdge {
            index,
            from,
            to,
            collapsed,
        };
        match levels.iter_mut().find(|(a, _)| *a == ancestor) {
            Some((_, level)) => level.push(edge),
            None => levels.push((ancestor, vec![edge])),
        }
    }

    for (_, level) in &levels {
        let mut successors: HashMap<&str, Vec<usize>> = HashMap::new();
        let mut nodes: Vec<&str> = Vec::new();
        let mut in_degree: HashMap<&str, usize> = HashMap::new();
        for (i, edge) in level.iter().enumerate() {
            for node in [edge.from.as_str(), edge.to.as_str()] {
                if !successors.contains_key(node) {
                    successors.insert(node, Vec::new());
                    nodes.push(node);
                    in_degree.insert(node, 0);
                }
            }
            successors.get_mut(edge.from.as_str()).unwrap().push(i);
            *in_degree.get_mut(edge.to.as_str()).unwrap() += 1;
        }

        const ON_STACK: u8 = 1;
        const DONE: u8 = 2;
        let mut state: HashMap<&str, u8> = HashMap::new();
        let roots: Vec<&str> = nodes
            .iter()
            .copied()
            .filter(|n| in_degree[n] == 0)
            .chain(nodes.iter().copied())
            .collect();
        for root in roots {
            if state.contains_key(root) {
                continue;
            }
            state.insert(root, ON_STACK);
            let mut stack: Vec<(&str, usize)> = vec![(root, 0)];
            while let Some(frame) = stack.last_mut() {
                let out = &successors[frame.0];
                if frame.1 >= out.len() {
                    state.insert(frame.0, DONE);
                    stack.pop();
                    continue;
                }
                let edge = &level[out[frame.1]];
                frame.1 += 1;
                match state.get(edge.to.as_str()) {
                    Some(&ON_STACK) => flags[edge.index] = edge.collapsed,
                    None => {
                        state.insert(edge.to.as_str(), ON_STACK);
                        stack.push((edge.to.as_str(), 0));
                    }
                    _ => {}
                }
            }
        }
    }
    flags
}
