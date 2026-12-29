//! Ports `packages/core/src/layout/layered/compound-levels.ts` (Mermaid
//! 13.0.0): the levels of the group tree, the port budget and the sorting
//! of edges into levels.

use super::super::types::Dir;
use super::compound::{add_port, CNode, Compound, Level, LevelEdge};
use super::layered::{js_order, or};

const MAX_PORTS: i64 = 40000;

/// Adds a level for each group below the levels from `from` on, and sets
/// the depth of each item.
fn descend(
    nodes: &[CNode],
    children: &mut [Vec<usize>],
    placed: &mut [u8],
    depth: &mut [i32],
    level_of: &mut [usize],
    order: &mut Vec<Level>,
    from: usize,
) {
    let mut q = from;
    while q < order.len() {
        let lid = order[q].id;
        let ldir = order[q].dir;
        for ii in 0..order[q].items.len() {
            let item = order[q].items[ii];
            placed[item] = 1;
            depth[item] = if lid < 0 { 0 } else { depth[lid as usize] + 1 };
            if nodes[item].is_group {
                let mut child = Level::new(item as i32, nodes[item].dir.unwrap_or(ldir));
                child.items = std::mem::take(&mut children[item]);
                level_of[item] = order.len();
                order.push(child);
            }
        }
        q += 1;
    }
}

/// The levels of the nodes' groups (`level_of`, the root's at `n`; `order`),
/// and each node's depth. A group takes the least `seq` of its members, and
/// a level's items are in `seq` order.
pub(crate) fn levels_of(nodes: &mut [CNode], root_dir: Dir) -> (Vec<usize>, Vec<Level>, Vec<i32>) {
    let n = nodes.len();
    let mut level_of = vec![usize::MAX; n + 1];
    let mut order: Vec<Level> = Vec::new();
    let mut root = Level::new(-1, root_dir);
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); n];
    for i in 0..n {
        let p = nodes[i].parent;
        if p >= 0 && (p as usize) < n && p as usize != i && nodes[p as usize].is_group {
            children[p as usize].push(i);
        } else {
            nodes[i].parent = -1;
            root.items.push(i);
        }
    }
    level_of[n] = 0;
    order.push(root);
    let mut depth = vec![0i32; n];
    let mut placed = vec![0u8; n];
    descend(
        nodes,
        &mut children,
        &mut placed,
        &mut depth,
        &mut level_of,
        &mut order,
        0,
    );
    // Groups that contain each other are unreachable from the root; lifts them out.
    for i in 0..n {
        if placed[i] != 0 {
            continue;
        }
        let former = nodes[i].parent as usize;
        children[former].retain(|&c| c != i);
        nodes[i].parent = -1;
        order[0].items.push(i);
        placed[i] = 1;
        depth[i] = 0;
        if nodes[i].is_group {
            let from = order.len();
            let mut child = Level::new(i as i32, nodes[i].dir.unwrap_or(root_dir));
            child.items = std::mem::take(&mut children[i]);
            level_of[i] = order.len();
            order.push(child);
            descend(
                nodes,
                &mut children,
                &mut placed,
                &mut depth,
                &mut level_of,
                &mut order,
                from,
            );
        }
    }

    for q in (1..order.len()).rev() {
        let mut seq = f64::INFINITY;
        for &item in &order[q].items {
            if nodes[item].seq < seq {
                seq = nodes[item].seq;
            }
        }
        if seq != f64::INFINITY {
            nodes[order[q].id as usize].seq = seq;
        }
    }
    for level in order.iter_mut() {
        level
            .items
            .sort_by(|&a, &b| js_order(or(nodes[a].seq - nodes[b].seq, a as f64 - b as f64)));
    }
    (level_of, order, depth)
}

/// Every group border an edge crosses costs a port. Past the budget, an
/// edge is drawn between the groups that hold its ends. Returns the ports kept.
pub(crate) fn budget_ports(c: &mut Compound) -> i64 {
    let mut ports: i64 = 0;
    let nodes = &c.nodes;
    let depth = &c.depth;
    for e in c.edges.iter_mut() {
        let mut a = e.src;
        let mut b = e.dst;
        let mut crossed: i64 = 0;
        while depth[a] > depth[b] {
            a = nodes[a].parent as usize;
            crossed += 1;
        }
        while depth[b] > depth[a] {
            b = nodes[b].parent as usize;
            crossed += 1;
        }
        while a != b && nodes[a].parent != nodes[b].parent {
            a = nodes[a].parent as usize;
            b = nodes[b].parent as usize;
            crossed += 2;
        }
        if a == b {
            continue;
        }
        if ports + crossed > MAX_PORTS {
            e.src = a;
            e.dst = b;
        } else {
            ports += crossed;
        }
    }
    ports
}

/// Puts edge `ei` in the level it runs in, and a port in each level it
/// crosses a border of.
fn assign_edge(c: &mut Compound, ei: usize, a_path: &mut Vec<usize>, b_path: &mut Vec<usize>) {
    c.edges[ei].route = Vec::new();
    let (src, dst, label_w) = (c.edges[ei].src, c.edges[ei].dst, c.edges[ei].label_w);
    if src == dst {
        c.loops.push(ei);
        return;
    }
    let nodes = &c.nodes;
    let depth = &c.depth;
    let mut a = src;
    let mut b = dst;
    a_path.clear();
    b_path.clear();
    while depth[a] > depth[b] {
        a_path.push(a);
        a = nodes[a].parent as usize;
    }
    while depth[b] > depth[a] {
        b_path.push(b);
        b = nodes[b].parent as usize;
    }
    if a == b {
        // Unlabelled edges between a group and its own member, in px (#405, #415).
        if c.opt.grid || label_w > 0.0 {
            c.stray.push(ei);
            return;
        }
        let q = c.level_of[a];
        c.order[q].own.push(LevelEdge { e: ei, a, b });
    } else {
        while nodes[a].parent != nodes[b].parent {
            a_path.push(a);
            b_path.push(b);
            a = nodes[a].parent as usize;
            b = nodes[b].parent as usize;
        }
        let q = c.level_index(c.nodes[a].parent);
        c.order[q].edges.push(LevelEdge { e: ei, a, b });
    }
    for (path, out) in [(&*a_path, true), (&*b_path, false)] {
        for &inner in path {
            let q = c.level_index(c.nodes[inner].parent);
            add_port(&mut c.order[q], ei, inner, out, a, b);
        }
    }
}

/// Sorts every edge into its level, with the ports it needs.
pub(crate) fn assign_edges(c: &mut Compound) {
    let mut a_path = Vec::new();
    let mut b_path = Vec::new();
    for ei in 0..c.edges.len() {
        assign_edge(c, ei, &mut a_path, &mut b_path);
    }
}
