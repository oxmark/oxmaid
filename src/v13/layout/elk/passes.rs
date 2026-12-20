//! Ports `packages/layout-elk/src/passes.ts` (Mermaid 13.0.0): the two pre-passes v12 develop's
//! ELK adapter runs before layout, `orientFeedbackEdges` (`findSubgraphFeedbackEdges`) and
//! `keepEntryNodeOnTop` (`findCyclicEntryNodes`). Both only pick ids; the builder applies them.

use std::collections::{HashMap, HashSet};

use super::tree::{find_common_ancestor, EdgeEnds, Tree, ROOT};

/// `childOnPath`: the ancestor of `id` that is a direct child of `ancestor` (or `id` itself).
fn child_on_path<'a>(id: &'a str, ancestor: &str, tree: &Tree<'a>) -> &'a str {
    let mut current = id;
    while tree.get(current).copied().unwrap_or(ROOT) != ancestor {
        match tree.get(current) {
            Some(p) => current = p,
            None => break,
        }
    }
    current
}

struct LevelEdge<'a> {
    index: usize,
    from: &'a str,
    to: &'a str,
    collapsed: bool,
}

/// `findSubgraphFeedbackEdges`: one flag per edge, true where the edge goes to ELK reversed.
pub(crate) fn find_subgraph_feedback_edges(edges: &[EdgeEnds<'_>], tree: &Tree<'_>) -> Vec<bool> {
    let mut flags = vec![false; edges.len()];
    // Lowest common group -> edges between its direct children, groups in first-seen order.
    let mut level_index: HashMap<&str, usize> = HashMap::new();
    let mut levels: Vec<Vec<LevelEdge<'_>>> = Vec::new();
    for (index, e) in edges.iter().enumerate() {
        if e.source == e.target {
            continue;
        }
        let ancestor = find_common_ancestor(e.source, e.target, tree);
        if ancestor == e.source || ancestor == e.target {
            continue;
        }
        let from = child_on_path(e.source, ancestor, tree);
        let to = child_on_path(e.target, ancestor, tree);
        let k = *level_index.entry(ancestor).or_insert_with(|| {
            levels.push(Vec::new());
            levels.len() - 1
        });
        levels[k].push(LevelEdge {
            index,
            from,
            to,
            collapsed: from != e.source || to != e.target,
        });
    }

    const ON_STACK: u8 = 1;
    const DONE: u8 = 2;
    for level in &levels {
        let mut slot: HashMap<&str, usize> = HashMap::new();
        let mut successors: Vec<Vec<usize>> = Vec::new();
        let mut in_degree: Vec<usize> = Vec::new();
        for (k, edge) in level.iter().enumerate() {
            for node in [edge.from, edge.to] {
                if !slot.contains_key(node) {
                    slot.insert(node, successors.len());
                    successors.push(Vec::new());
                    in_degree.push(0);
                }
            }
            successors[slot[edge.from]].push(k);
            in_degree[slot[edge.to]] += 1;
        }
        let count = successors.len();
        let mut state = vec![0u8; count];
        let roots = (0..count).filter(|&n| in_degree[n] == 0).chain(0..count);
        for root in roots {
            if state[root] != 0 {
                continue;
            }
            state[root] = ON_STACK;
            let mut stack: Vec<(usize, usize)> = vec![(root, 0)];
            while let Some(frame) = stack.last_mut() {
                let out = &successors[frame.0];
                if frame.1 >= out.len() {
                    state[frame.0] = DONE;
                    stack.pop();
                    continue;
                }
                let edge = &level[out[frame.1]];
                frame.1 += 1;
                let to = slot[edge.to];
                match state[to] {
                    ON_STACK => flags[edge.index] = edge.collapsed,
                    0 => {
                        state[to] = ON_STACK;
                        stack.push((to, 0));
                    }
                    _ => {}
                }
            }
        }
    }
    flags
}

/// `findCyclicEntryNodes`: the entry node of each recursive flow (`keepEntryNodeOnTop`), to pin
/// to the first layer. `nodes` are the groups and nodes (id, parent) in declaration order.
pub(crate) fn find_cyclic_entry_nodes<'a>(
    nodes: &[(&'a str, Option<&'a str>)],
    edges: &[EdgeEnds<'_>],
) -> HashSet<&'a str> {
    let mut entries = HashSet::new();
    // Containers by parent, in first-seen order.
    let mut container_index: HashMap<Option<&str>, usize> = HashMap::new();
    let mut containers: Vec<Vec<&'a str>> = Vec::new();
    for &(id, parent) in nodes {
        let k = *container_index.entry(parent).or_insert_with(|| {
            containers.push(Vec::new());
            containers.len() - 1
        });
        containers[k].push(id);
    }

    for ids in &containers {
        // Index of each id in this container (the last mention wins, as a Map does).
        let mut at: HashMap<&str, usize> = HashMap::with_capacity(ids.len());
        for (i, &id) in ids.iter().enumerate() {
            at.insert(id, i);
        }
        let n = ids.len();
        let mut in_degree = vec![0usize; n];
        let mut neighbours: Vec<Vec<usize>> = vec![Vec::new(); n];
        let mut internal: Vec<(usize, usize)> = Vec::new();
        for e in edges {
            if e.source == e.target {
                continue;
            }
            let (Some(&s), Some(&t)) = (at.get(e.source), at.get(e.target)) else {
                continue;
            };
            in_degree[t] += 1;
            neighbours[s].push(t);
            neighbours[t].push(s);
            internal.push((s, t));
        }

        // `components`, in declaration order. A repeated id shares its last slot.
        let slot = |i: usize| at[ids[i]];
        let mut component: Vec<Option<usize>> = vec![None; n];
        let mut count = 0;
        for i in 0..n {
            let s = slot(i);
            if component[s].is_some() {
                continue;
            }
            component[s] = Some(count);
            let mut stack = vec![s];
            while let Some(c) = stack.pop() {
                for &next in &neighbours[c] {
                    if component[next].is_some() {
                        continue;
                    }
                    component[next] = Some(count);
                    stack.push(next);
                }
            }
            count += 1;
        }
        let comp = |i: usize| component[slot(i)].unwrap_or(0);
        let mut has_source = vec![false; count];
        for i in 0..n {
            if in_degree[slot(i)] == 0 {
                has_source[comp(i)] = true;
            }
        }
        if !has_source.contains(&false) {
            continue;
        }

        // Break cycles greedily in edge order; the forward edges left are acyclic.
        let mut forward: Vec<Vec<usize>> = vec![Vec::new(); n];
        let mut residual = vec![0usize; n];
        let mut seen = vec![false; n];
        for &(source, target) in &internal {
            // `reaches(target, source)`.
            seen.iter_mut().for_each(|s| *s = false);
            seen[target] = true;
            let mut stack = vec![target];
            let mut reached = false;
            while let Some(current) = stack.pop() {
                if current == source {
                    reached = true;
                    break;
                }
                for &next in &forward[current] {
                    if seen[next] {
                        continue;
                    }
                    seen[next] = true;
                    stack.push(next);
                }
            }
            if reached {
                continue;
            }
            forward[source].push(target);
            residual[target] += 1;
        }
        let mut nominated = vec![false; count];
        for i in 0..n {
            let c = comp(i);
            if !has_source[c] && !nominated[c] && residual[slot(i)] == 0 {
                entries.insert(ids[i]);
                nominated[c] = true;
            }
        }
    }
    entries
}
