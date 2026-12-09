//! `grid/groups.ts`: the containment forest every later phase uses.

use std::collections::HashMap;

use super::types::*;
use crate::elk::mermaid::Node;

/// `buildGridForest`.
pub(crate) fn build_grid_forest(nodes: &[Node]) -> Result<GridForest, GridError> {
    let n = nodes.len();
    let mut node_by_id: HashMap<String, usize> = HashMap::with_capacity(n);
    let mut groups = Vec::new();
    let mut helper = vec![false; n];
    for (i, node) in nodes.iter().enumerate() {
        if node.id == ROOT_CONTAINER_ID {
            return Err(GridError::new(
                GridErrorCode::InvalidContainment,
                format_args!(
                    "Node id \"{ROOT_CONTAINER_ID}\" is reserved for the grid layout root"
                ),
            ));
        }
        if node_by_id.contains_key(&node.id) {
            return Err(GridError::new(
                GridErrorCode::InvalidContainment,
                format_args!("Duplicate node id \"{}\"", node.id),
            ));
        }
        node_by_id.insert(node.id.clone(), i);
        if node.is_edge_label {
            helper[i] = true;
            continue;
        }
        if node.is_group {
            groups.push(i);
        }
    }

    let mut children: Vec<Vec<usize>> = vec![Vec::new(); n + 1];
    let mut parent_of = vec![n; n];
    for (i, node) in nodes.iter().enumerate() {
        if helper[i] {
            continue;
        }
        let parent = match &node.parent_id {
            None => n,
            Some(p) if p == ROOT_CONTAINER_ID => n,
            Some(p) => match node_by_id.get(p) {
                Some(&g) if !helper[g] && nodes[g].is_group => g,
                _ => {
                    return Err(GridError::new(
                        GridErrorCode::InvalidContainment,
                        format_args!("Missing parent \"{p}\" for \"{}\"", node.id),
                    ))
                }
            },
        };
        parent_of[i] = parent;
        children[parent].push(i);
    }

    // 0: unvisited, 1: on the active path, 2: done.
    let mut state = vec![0u8; n];
    let mut post_order = Vec::with_capacity(groups.len());
    let child_groups = |g: usize| -> Vec<usize> {
        children[g]
            .iter()
            .copied()
            .filter(|&c| nodes[c].is_group)
            .collect()
    };
    let visit =
        |start: usize, state: &mut Vec<u8>, post_order: &mut Vec<usize>| -> Result<(), GridError> {
            match state[start] {
                1 => {
                    return Err(GridError::new(
                        GridErrorCode::InvalidContainment,
                        format_args!("Containment cycle at \"{}\"", nodes[start].id),
                    ))
                }
                2 => return Ok(()),
                _ => {}
            }
            state[start] = 1;
            let mut stack: Vec<(usize, Vec<usize>, usize)> = vec![(start, child_groups(start), 0)];
            while let Some(frame) = stack.last_mut() {
                if let Some(&child) = frame.1.get(frame.2) {
                    frame.2 += 1;
                    match state[child] {
                        1 => {
                            return Err(GridError::new(
                                GridErrorCode::InvalidContainment,
                                format_args!("Containment cycle at \"{}\"", nodes[child].id),
                            ))
                        }
                        2 => continue,
                        _ => {}
                    }
                    state[child] = 1;
                    stack.push((child, child_groups(child), 0));
                    continue;
                }
                let (g, _, _) = stack.pop().unwrap();
                state[g] = 2;
                post_order.push(g);
            }
            Ok(())
        };
    let root_children = children[n].clone();
    for c in root_children {
        if nodes[c].is_group {
            visit(c, &mut state, &mut post_order)?;
        }
    }
    for &g in &groups {
        if state[g] == 0 {
            visit(g, &mut state, &mut post_order)?;
        }
    }
    Ok(GridForest {
        node_by_id,
        groups,
        children,
        post_order_groups: post_order,
        helper,
    })
}
