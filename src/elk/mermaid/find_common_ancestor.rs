//! `find-common-ancestor.ts`: the subgraph tree of a layout and the lowest
//! common subgraph of two nodes.

use std::collections::HashMap;

/// `TreeData`: each node's subgraph, and each subgraph's direct children in
/// declaration order.
#[derive(Clone, Debug, Default)]
pub(crate) struct TreeData {
    pub parent_by_id: HashMap<String, String>,
    pub children_by_id: HashMap<String, Vec<String>>,
}

/// `findCommonAncestor`: the lowest subgraph holding both nodes (one of them
/// when it holds the other), or `root`.
pub(crate) fn find_common_ancestor(id1: &str, id2: &str, tree: &TreeData) -> String {
    let parent_by_id = &tree.parent_by_id;
    // Edge case with self edges
    if id1 == id2 {
        return match parent_by_id.get(id1) {
            Some(p) if !p.is_empty() => p.clone(),
            _ => "root".to_string(),
        };
    }
    let mut visited: Vec<&str> = Vec::new();
    let mut current: Option<&str> = Some(id1);
    while let Some(c) = current.filter(|c| !c.is_empty()) {
        visited.push(c);
        if c == id2 {
            return c.to_string();
        }
        current = parent_by_id.get(c).map(String::as_str);
    }
    current = Some(id2);
    while let Some(c) = current.filter(|c| !c.is_empty()) {
        if visited.contains(&c) {
            return c.to_string();
        }
        current = parent_by_id.get(c).map(String::as_str);
    }
    "root".to_string()
}
