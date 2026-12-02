//! `InteractiveNodeReorderer`: sorts the children by their desired position.

use crate::elk::graph::{ElkGraph, ElkIndex};
use crate::elk::rectpacking::options::rect_packing_options::{CurrentPosition, DesiredPosition};

/// `process(graph, progressMonitor)`.
pub(crate) fn process(g: &mut ElkGraph, graph: ElkIndex) {
    let mut rectangles = g.nodes[graph as usize].children.clone();
    let mut fixed_nodes: Vec<ElkIndex> = Vec::new();
    // modelOrder: the index of a fixed node in fixedNodes before sorting.
    for &elk_node in &rectangles {
        if g.nodes[elk_node as usize].props.has::<DesiredPosition>() {
            fixed_nodes.push(elk_node);
        }
    }
    let model_order = fixed_nodes.clone();
    let order = |n: ElkIndex| {
        model_order
            .iter()
            .position(|&m| m == n)
            .expect("fixed node")
    };
    for elk_node in &fixed_nodes {
        if let Some(i) = rectangles.iter().position(|n| n == elk_node) {
            rectangles.remove(i);
        }
    }
    // Nodes with the same desired position are sorted later node first, since
    // inserting them at the same index below reverses them again.
    fixed_nodes.sort_by(|&a, &b| {
        let position_a = g.nodes[a as usize].props.get::<DesiredPosition>();
        let position_b = g.nodes[b as usize].props.get::<DesiredPosition>();
        if position_a == position_b {
            order(b).cmp(&order(a))
        } else {
            position_a.cmp(&position_b)
        }
    });
    for &elk_node in &fixed_nodes {
        let position = g.nodes[elk_node as usize].props.get::<DesiredPosition>();
        let position = (position as i64).min(rectangles.len() as i64);
        rectangles.insert(position as usize, elk_node);
    }
    for (index, &elk_node) in rectangles.iter().enumerate() {
        g.nodes[elk_node as usize]
            .props
            .set::<CurrentPosition>(index as i32);
    }
    g.nodes[graph as usize].children = rectangles;
}
