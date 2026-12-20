//! Phase 2, ranks and proper layering: `phase2.fixed.ts`, `phase2.laneAwareCompact.ts`,
//! `phase2.gravity.ts`, `phase2.longestPath.ts`, `phase2.crossOptimization.ts`,
//! `phase2.multitree.core.ts`, `phase2.multitree.order.ts`, `phase2.crossCounts.ts`,
//! `driving-tree.ts` (the parent, children and roots its callers read) and `phase2.dummies.ts`.
//!
//! `assignLayers_LongestPath` only runs under gravity layering, which turns cross-lane
//! filtering off, so its cross-lane branches (and `phase2.crossLaneAdjust.ts`) never run and
//! are left out; its own layer order is dropped by gravity and is not built either.

use std::cmp::Ordering;
use std::rc::Rc;

use super::graph::{
    count_inversions, layers_from_ranks, sorted_nodes, topo_sort_by_generation,
    topo_sort_if_acyclic, GEdge, GNode, Graph, Id, Ranks, TopLanes,
};
use super::{by_code_unit, js_round, js_sort, Data};
use crate::grid::hash::{HashMap, HashSet};
use crate::v13::core::layout::types::Dir;

const GRAVITY_ITERATIONS: usize = 8;
const MAX_CROSSING_OPTIMIZATION_PASSES: usize = 4;

/// `Layering`.
pub(crate) struct Layering {
    pub layers: Vec<Vec<Id>>,
    pub rank_of: Ranks,
    pub dummy: HashSet<Id>,
}

/// `assignLayers` (`pipeline.ts`).
pub(crate) fn assign_layers(
    g: &Graph,
    data: &Data,
    fixed: Option<&HashMap<String, f64>>,
    ignore_cross_lane_edges: bool,
    optimize_ranks_by_crossings: bool,
    direction: Dir,
) -> Layering {
    if let Some(ranks) = fixed {
        return assign_fixed(g, data, ranks);
    }
    if ignore_cross_lane_edges {
        lane_aware_compact(g, data, direction)
    } else {
        gravity(g, data, optimize_ranks_by_crossings)
    }
}

fn assign_fixed(g0: &Graph, data: &Data, ranks: &HashMap<String, f64>) -> Layering {
    let g = g0.normalize();
    let order = topo_sort_if_acyclic(&g, data).unwrap_or_else(|| sorted_nodes(&g));
    let incoming = g.incoming_index();
    let mut rank_of: Ranks = HashMap::with_capacity_and_hasher(g.nodes.len(), Default::default());
    for v in &order {
        if g.is_group(data, v) {
            continue;
        }
        if let Some(&given) = ranks.get(&**v) {
            rank_of.insert(v.clone(), given as i64);
            continue;
        }
        let mut base = 0;
        for &e in incoming.get(v).map_or(&[][..], |l| l.as_slice()) {
            base = i64::max(
                base,
                rank_of.get(&g.edges[e].src).copied().unwrap_or(-1) + 1,
            );
        }
        rank_of.insert(v.clone(), base);
    }
    Layering {
        layers: layers_from_ranks(&g, data, &order, &rank_of, true),
        rank_of,
        dummy: HashSet::default(),
    }
}

fn lane_aware_compact(g0: &Graph, data: &Data, direction: Dir) -> Layering {
    let g = g0.normalize();
    let order = if direction == Dir::LR {
        topo_sort_by_generation(&g, data)
    } else {
        topo_sort_if_acyclic(&g, data)
    }
    .unwrap_or_else(|| sorted_nodes(&g));
    let lanes = TopLanes::new(&g, data);
    let lane_of = |id: &Id| -> Id { lanes.of(id).cloned().unwrap_or_else(|| id.clone()) };
    let incoming = g.incoming_index();
    let mut rank_of: Ranks = HashMap::with_capacity_and_hasher(g.nodes.len(), Default::default());
    let mut next_free: HashMap<Id, i64> = HashMap::default();
    for v in &order {
        if g.is_group(data, v) {
            continue;
        }
        let lane = lane_of(v);
        let mut base = 0;
        for &e in incoming.get(v).map_or(&[][..], |l| l.as_slice()) {
            let u = &g.edges[e].src;
            let ru = rank_of.get(u).copied().unwrap_or(0);
            base = i64::max(base, ru + i64::from(lane_of(u) == lane));
        }
        let nf = next_free.get(&lane).copied().unwrap_or(0);
        let l = i64::max(base, nf);
        rank_of.insert(v.clone(), l);
        next_free.insert(lane, l + 1);
    }
    Layering {
        layers: layers_from_ranks(&g, data, &order, &rank_of, true),
        rank_of,
        dummy: HashSet::default(),
    }
}

/// `buildPredecessorSuccessorMaps`.
fn preds_succs(
    g: &Graph,
    include: impl Fn(&GEdge) -> bool,
) -> (HashMap<Id, Vec<Id>>, HashMap<Id, Vec<Id>>) {
    let mut preds: HashMap<Id, Vec<Id>> =
        HashMap::with_capacity_and_hasher(g.nodes.len(), Default::default());
    let mut succs: HashMap<Id, Vec<Id>> =
        HashMap::with_capacity_and_hasher(g.nodes.len(), Default::default());
    for v in &g.nodes {
        preds.insert(v.clone(), Vec::new());
        succs.insert(v.clone(), Vec::new());
    }
    for e in &g.edges {
        if !include(e) {
            continue;
        }
        succs.entry(e.src.clone()).or_default().push(e.dst.clone());
        preds.entry(e.dst.clone()).or_default().push(e.src.clone());
    }
    (preds, succs)
}

fn rank(r: &Ranks, id: &str) -> i64 {
    r.get(id).copied().unwrap_or(0)
}

/// `assignLayers_LongestPath`, as gravity layering calls it (no cross-lane filtering).
fn longest_path(g0: &Graph, data: &Data, optimize: bool) -> Ranks {
    let g = g0.normalize();
    let order = topo_sort_if_acyclic(&g, data).unwrap_or_else(|| sorted_nodes(&g));
    let lanes = TopLanes::new(&g, data);
    let incoming = g.incoming_index();
    let mut rank_of: Ranks = HashMap::with_capacity_and_hasher(g.nodes.len(), Default::default());
    for v in &order {
        let inc = incoming.get(v).map_or(&[][..], |l| l.as_slice());
        let r = if inc.is_empty() {
            0
        } else if inc.len() == 1 {
            let u = &g.edges[inc[0]].src;
            if lanes.of(u) != lanes.of(v) {
                rank(&rank_of, u)
            } else {
                rank(&rank_of, u) + 1
            }
        } else {
            let mut mx = i64::MIN;
            for &e in inc {
                mx = mx.max(rank(&rank_of, &g.edges[e].src) + 1);
            }
            mx
        };
        rank_of.insert(v.clone(), r);
    }
    if optimize {
        rank_of = optimize_ranks_by_crossings(&g, data, rank_of);
    }
    rank_of
}

fn gravity(g0: &Graph, data: &Data, optimize: bool) -> Layering {
    let g = g0.normalize();
    let mut rank_of = longest_path(&g, data, optimize);
    let (preds, succs) = preds_succs(&g, |_| true);
    let order = topo_sort_if_acyclic(&g, data).unwrap_or_else(|| g.nodes.clone());
    let rev: Vec<Id> = order.iter().rev().cloned().collect();
    let empty: Vec<Id> = Vec::new();
    let clamp = |rank_of: &Ranks, v: &Id, desired: f64| -> f64 {
        let mut lb = 0.0;
        for u in preds.get(v).unwrap_or(&empty) {
            lb = f64::max(lb, (rank(rank_of, u) + 1) as f64);
        }
        let s = succs.get(v).unwrap_or(&empty);
        let mut ub = f64::INFINITY;
        for w in s {
            ub = ub.min((rank(rank_of, w) - 1) as f64);
        }
        if !ub.is_finite() {
            ub = f64::max(lb, desired);
        }
        f64::min(f64::max(desired, lb), ub)
    };
    let relax = |rank_of: &mut Ranks, nodes: &[Id]| -> bool {
        let mut changed = false;
        for v in nodes {
            let ps = preds.get(v).unwrap_or(&empty);
            let ss = succs.get(v).unwrap_or(&empty);
            if ps.is_empty() && ss.is_empty() {
                continue;
            }
            let own = rank(rank_of, v) as f64;
            let pred_avg = if ps.is_empty() {
                own
            } else {
                ps.iter()
                    .fold(0.0, |a, u| a + rank(rank_of, u) as f64 + 1.0)
                    / ps.len() as f64
            };
            let succ_avg = if ss.is_empty() {
                own
            } else {
                ss.iter()
                    .fold(0.0, |a, w| a + rank(rank_of, w) as f64 - 1.0)
                    / ss.len() as f64
            };
            let desired = js_round((pred_avg + succ_avg) / 2.0);
            let clamped = clamp(rank_of, v, desired);
            if rank_of.get(v).map(|&r| r as f64) != Some(clamped) {
                rank_of.insert(v.clone(), clamped as i64);
                changed = true;
            }
        }
        changed
    };
    for _ in 0..GRAVITY_ITERATIONS {
        let forward = relax(&mut rank_of, &order);
        let backward = relax(&mut rank_of, &rev);
        if !forward && !backward {
            break;
        }
    }
    for v in &order {
        let mut lb = 0;
        for u in preds.get(v).unwrap_or(&empty) {
            lb = lb.max(rank(&rank_of, u) + 1);
        }
        if rank(&rank_of, v) < lb {
            rank_of.insert(v.clone(), lb);
        }
    }
    for v in &rev {
        let s = succs.get(v).unwrap_or(&empty);
        if let Some(ub) = s.iter().map(|w| rank(&rank_of, w) - 1).min() {
            if rank(&rank_of, v) > ub {
                rank_of.insert(v.clone(), ub);
            }
        }
    }
    Layering {
        layers: layers_from_ranks(&g, data, &order, &rank_of, false),
        rank_of,
        dummy: HashSet::default(),
    }
}

/// `totalCrossings` (`phase2.crossOptimization.ts`): only edges one layer long meet two
/// adjacent layers; each layer pair counts the inversions of its lower ends in edge order.
fn total_crossings(layers: &[Vec<Id>], edges: &[GEdge], rank_of: &Ranks) -> i64 {
    let mut index: HashMap<&str, i64> = HashMap::default();
    for layer in layers {
        for (i, id) in layer.iter().enumerate() {
            index.entry(id).or_insert(i as i64);
        }
    }
    let mut buckets: Vec<Vec<i64>> = vec![Vec::new(); layers.len()];
    for e in edges {
        let (Some(&ru), Some(&rv)) = (rank_of.get(&e.src), rank_of.get(&e.dst)) else {
            continue;
        };
        let (upper, lower, r) = if ru < rv {
            (&e.src, &e.dst, ru)
        } else {
            (&e.dst, &e.src, rv)
        };
        if (ru - rv).abs() != 1 || r < 0 || (r + 1) as usize >= layers.len() {
            continue;
        }
        let _ = upper;
        if let Some(&p) = index.get(&**lower) {
            buckets[r as usize].push(p);
        }
    }
    buckets.iter_mut().map(|b| count_inversions(b)).sum()
}

fn optimize_ranks_by_crossings(g: &Graph, data: &Data, initial: Ranks) -> Ranks {
    let mut rank_of = initial;
    let (preds, _) = preds_succs(g, |_| true);
    let lanes = TopLanes::new(g, data);
    let layers = multitree_layer_order(g, data, &rank_of, &lanes);
    let mut best = total_crossings(&layers, &g.edges, &rank_of);
    for _ in 0..MAX_CROSSING_OPTIMIZATION_PASSES {
        let mut changed = false;
        let mut by_rank = g.nodes.clone();
        js_sort(&mut by_rank, |a, b| {
            rank(&rank_of, b).cmp(&rank(&rank_of, a))
        });
        for v in &by_rank {
            let r = rank(&rank_of, v);
            if r == 0 {
                continue;
            }
            let mut lb = 0;
            for u in preds.get(v).map_or(&[][..], |l| l.as_slice()) {
                lb = lb.max(rank(&rank_of, u) + 1);
            }
            if lb >= r {
                continue;
            }
            rank_of.insert(v.clone(), lb);
            let trial = multitree_layer_order(g, data, &rank_of, &lanes);
            let score = total_crossings(&trial, &g.edges, &rank_of);
            if score < best {
                best = score;
                changed = true;
            } else {
                rank_of.insert(v.clone(), r);
            }
        }
        if !changed {
            break;
        }
    }
    rank_of
}

/// The parts of `buildDrivingTree` its callers read.
struct DrivingTree {
    parent: HashMap<Id, Option<Id>>,
    children: HashMap<Id, Vec<Id>>,
    roots: Vec<Id>,
}

fn driving_tree(g0: &Graph, data: &Data, rank_hint: &Ranks, lanes: &TopLanes) -> DrivingTree {
    let g = g0.normalize();
    let (mut preds, _) = preds_succs(&g, |_| true);
    for list in preds.values_mut() {
        js_sort(list, |a, b| by_code_unit(a, b));
    }
    let topo = topo_sort_if_acyclic(&g, data).unwrap_or_else(|| {
        let mut v = g.nodes.clone();
        js_sort(&mut v, |a, b| by_code_unit(a, b));
        v
    });
    let mut topo_index: HashMap<Id, usize> =
        HashMap::with_capacity_and_hasher(topo.len(), Default::default());
    for (i, id) in topo.iter().enumerate() {
        topo_index.insert(id.clone(), i);
    }
    let mut parent: HashMap<Id, Option<Id>> =
        HashMap::with_capacity_and_hasher(g.nodes.len(), Default::default());
    let mut children: HashMap<Id, Vec<Id>> =
        HashMap::with_capacity_and_hasher(g.nodes.len(), Default::default());
    for n in &g.nodes {
        children.insert(n.clone(), Vec::new());
    }
    for node in &topo {
        let mut candidates: Vec<Id> = preds
            .get(node)
            .map_or(&[][..], |l| l.as_slice())
            .iter()
            .filter(|p| parent.contains_key(*p))
            .cloned()
            .collect();
        if !candidates.is_empty() {
            let lane_node = lanes.of(node);
            js_sort(&mut candidates, |a, b| {
                let la = lanes.of(a);
                let lb = lanes.of(b);
                let sa = la.is_some() && la == lane_node;
                let sb = lb.is_some() && lb == lane_node;
                if sa != sb {
                    return if sa {
                        Ordering::Less
                    } else {
                        Ordering::Greater
                    };
                }
                if let (Some(ra), Some(rb)) = (rank_hint.get(a), rank_hint.get(b)) {
                    if ra != rb {
                        return rb.cmp(ra);
                    }
                }
                let ia = topo_index.get(a).copied().unwrap_or(0);
                let ib = topo_index.get(b).copied().unwrap_or(0);
                if ia != ib {
                    return ia.cmp(&ib);
                }
                by_code_unit(a, b)
            });
            let chosen = candidates.swap_remove(0);
            children
                .entry(chosen.clone())
                .or_default()
                .push(node.clone());
            parent.insert(node.clone(), Some(chosen));
        } else if !parent.contains_key(node) {
            parent.insert(node.clone(), None);
        }
    }
    let mut seen = HashSet::default();
    let mut roots: Vec<Id> = Vec::new();
    for node in &g.nodes {
        if parent.get(node).is_none_or(|p| p.is_none()) && seen.insert(node.clone()) {
            roots.push(node.clone());
        }
        parent.entry(node.clone()).or_insert(None);
    }
    js_sort(&mut roots, |a, b| {
        let ta = topo_index.get(a).copied().unwrap_or(0);
        let tb = topo_index.get(b).copied().unwrap_or(0);
        if ta == tb {
            by_code_unit(a, b)
        } else {
            ta.cmp(&tb)
        }
    });
    DrivingTree {
        parent,
        children,
        roots,
    }
}

/// `computeSubtreeCrossCounts`: for each tree edge parent → child, how many edges below the
/// child's subtree cross the parent's layer (plus one when the child is lower).
fn subtree_cross_counts(
    g: &Graph,
    rank_of: &Ranks,
    tree: &DrivingTree,
) -> HashMap<Id, HashMap<Id, i64>> {
    let nodes = &g.nodes;
    let n = nodes.len();
    let mut index_of: HashMap<&str, usize> =
        HashMap::with_capacity_and_hasher(n, Default::default());
    for (i, node) in nodes.iter().enumerate() {
        index_of.insert(node, i);
    }
    let mut parent_idx = vec![-1i64; n];
    let mut depth = vec![0i64; n];
    let mut queue: std::collections::VecDeque<usize> = std::collections::VecDeque::new();
    let mut seen = vec![false; n];
    for (i, node) in nodes.iter().enumerate() {
        if tree.parent.get(node).is_none_or(|p| p.is_none()) && !seen[index_of[&**node]] {
            let idx = index_of[&**node];
            let _ = i;
            parent_idx[idx] = -1;
            depth[idx] = 0;
            seen[idx] = true;
            queue.push_back(idx);
        }
    }
    let empty: Vec<Id> = Vec::new();
    while let Some(cur) = queue.pop_front() {
        for child in tree.children.get(&nodes[cur]).unwrap_or(&empty) {
            let Some(&ci) = index_of.get(&**child) else {
                continue;
            };
            if seen[ci] {
                continue;
            }
            parent_idx[ci] = cur as i64;
            depth[ci] = depth[cur] + 1;
            seen[ci] = true;
            queue.push_back(ci);
        }
    }
    let max_log = std::cmp::max(1, (f64::max(1.0, n as f64)).log2().ceil() as usize + 1);
    let mut up = vec![vec![-1i64; n]; max_log];
    up[0].copy_from_slice(&parent_idx);
    for k in 1..max_log {
        for i in 0..n {
            let prev = up[k - 1][i];
            up[k][i] = if prev == -1 {
                -1
            } else {
                up[k - 1][prev as usize]
            };
        }
    }
    let lca = |a: usize, b: usize| -> i64 {
        let (mut a, mut b) = (a as i64, b as i64);
        if depth[a as usize] < depth[b as usize] {
            std::mem::swap(&mut a, &mut b);
        }
        let diff = depth[a as usize] - depth[b as usize];
        for k in 0..max_log {
            if (diff >> k) & 1 == 1 {
                a = up[k][a as usize];
                if a == -1 {
                    return -1;
                }
            }
        }
        if a == b {
            return a;
        }
        for k in (0..max_log).rev() {
            let ua = up[k][a as usize];
            let ub = up[k][b as usize];
            if ua == -1 || ub == -1 {
                continue;
            }
            if ua != ub {
                a = ua;
                b = ub;
            }
        }
        up[0][a as usize]
    };
    let mut own: Vec<HashMap<i64, i64>> = vec![HashMap::default(); n];
    for e in &g.edges {
        let (Some(&r1), Some(&r2)) = (rank_of.get(&e.src), rank_of.get(&e.dst)) else {
            continue;
        };
        let (src, dst, ru, rv) = if r1 > r2 {
            (&e.dst, &e.src, r2, r1)
        } else {
            (&e.src, &e.dst, r1, r2)
        };
        if ru == rv {
            continue;
        }
        let (Some(&ui), Some(&li)) = (index_of.get(&**src), index_of.get(&**dst)) else {
            continue;
        };
        let l = lca(ui, li);
        if l == -1 {
            continue;
        }
        let bucket = &mut own[l as usize];
        for layer in ru..rv {
            *bucket.entry(layer).or_insert(0) += 1;
        }
    }
    // Post-order accumulation of each subtree's counts, iteratively.
    let mut counts: HashMap<Id, HashMap<Id, i64>> = HashMap::default();
    let mut visited = vec![false; n];
    let mut acc: Vec<Option<HashMap<i64, i64>>> = vec![None; n];
    let starts: Vec<usize> = tree
        .roots
        .iter()
        .filter_map(|r| index_of.get(&**r).copied())
        .chain(0..n)
        .collect();
    for start in starts {
        if visited[start] {
            continue;
        }
        let mut stack: Vec<(usize, usize)> = vec![(start, 0)];
        visited[start] = true;
        while let Some(&(node, k)) = stack.last() {
            let kids = tree.children.get(&nodes[node]).unwrap_or(&empty);
            if k < kids.len() {
                stack.last_mut().expect("frame").1 += 1;
                if let Some(&ci) = index_of.get(&*kids[k]) {
                    visited[ci] = true;
                    stack.push((ci, 0));
                }
                continue;
            }
            stack.pop();
            let mut total = own[node].clone();
            let parent_layer = rank_of.get(&nodes[node]).copied();
            for child in kids {
                let Some(&ci) = index_of.get(&**child) else {
                    continue;
                };
                let child_map = acc[ci].take().unwrap_or_default();
                if let Some(pl) = parent_layer {
                    let mut value = child_map.get(&pl).copied().unwrap_or(0);
                    if rank_of.get(child).is_some_and(|&cl| cl > pl) {
                        value += 1;
                    }
                    counts
                        .entry(nodes[node].clone())
                        .or_default()
                        .insert(child.clone(), value);
                }
                for (layer, v) in child_map {
                    *total.entry(layer).or_insert(0) += v;
                }
            }
            acc[node] = Some(total);
        }
    }
    counts
}

/// `buildMultitreeLayerOrder`.
fn multitree_layer_order(
    g: &Graph,
    data: &Data,
    rank_of: &Ranks,
    lanes: &TopLanes,
) -> Vec<Vec<Id>> {
    let tree = driving_tree(g, data, rank_of, lanes);
    let cross = subtree_cross_counts(g, rank_of, &tree);
    let mut roots = tree.roots.clone();
    js_sort(&mut roots, |a, b| by_rank_then_id(rank_of, a, b));
    let empty: Vec<Id> = Vec::new();
    // annotateMinimumLayers: each node's least layer over its subtree.
    let mut min_layer: HashMap<Id, i64> =
        HashMap::with_capacity_and_hasher(g.nodes.len(), Default::default());
    for root in &roots {
        let mut stack: Vec<(Id, usize)> = vec![(root.clone(), 0)];
        while let Some((node, k)) = stack.last().cloned() {
            let kids = tree.children.get(&node).unwrap_or(&empty);
            if k < kids.len() {
                stack.last_mut().expect("frame").1 += 1;
                stack.push((kids[k].clone(), 0));
                continue;
            }
            stack.pop();
            let mut m = rank(rank_of, &node);
            for c in kids {
                if let Some(&cm) = min_layer.get(c) {
                    m = m.min(cm);
                }
            }
            min_layer.insert(node, m);
        }
    }
    let order_children = |node: &Id| -> Vec<Id> {
        let raw = tree.children.get(node).unwrap_or(&empty);
        if raw.is_empty() {
            return Vec::new();
        }
        let layer = rank(rank_of, node);
        let cross_map = cross.get(node);
        let mut future: Vec<(Id, i64)> = Vec::new();
        let mut present: Vec<Id> = Vec::new();
        for child in raw {
            let m = min_layer.get(child).copied().unwrap_or(layer);
            if m > layer {
                future.push((child.clone(), m));
            } else {
                present.push(child.clone());
            }
        }
        js_sort(&mut future, |a, b| {
            if a.1 == b.1 {
                by_code_unit(&a.0, &b.0)
            } else {
                a.1.cmp(&b.1)
            }
        });
        js_sort(&mut present, |a, b| {
            let ca = cross_map.and_then(|m| m.get(a)).copied().unwrap_or(0);
            let cb = cross_map.and_then(|m| m.get(b)).copied().unwrap_or(0);
            if ca != cb {
                return ca.cmp(&cb);
            }
            let ma = min_layer.get(a).copied().unwrap_or(layer);
            let mb = min_layer.get(b).copied().unwrap_or(layer);
            if ma != mb {
                return ma.cmp(&mb);
            }
            by_code_unit(a, b)
        });
        future.into_iter().map(|(c, _)| c).chain(present).collect()
    };
    // emitNodesInTreeOrder, then deduplicateLayers (a no-op: each node is emitted once).
    let mut max_rank = 0;
    for node in &g.nodes {
        max_rank = max_rank.max(rank(rank_of, node));
    }
    let mut layers: Vec<Vec<Id>> = vec![Vec::new(); max_rank as usize + 1];
    let mut emitted: HashSet<Id> =
        HashSet::with_capacity_and_hasher(g.nodes.len(), Default::default());
    let put = |layers: &mut Vec<Vec<Id>>, node: &Id| {
        let l = rank(rank_of, node);
        if l >= 0 {
            if l as usize >= layers.len() {
                layers.resize(l as usize + 1, Vec::new());
            }
            layers[l as usize].push(node.clone());
        }
    };
    for root in &roots {
        let mut stack = vec![root.clone()];
        while let Some(node) = stack.pop() {
            if !emitted.insert(node.clone()) {
                continue;
            }
            put(&mut layers, &node);
            let kids = order_children(&node);
            stack.extend(kids.into_iter().rev());
        }
    }
    for node in &g.nodes {
        if emitted.insert(node.clone()) {
            put(&mut layers, node);
        }
    }
    layers
}

fn by_rank_then_id(rank_of: &Ranks, a: &Id, b: &Id) -> Ordering {
    let (ra, rb) = (rank(rank_of, a), rank(rank_of, b));
    if ra == rb {
        by_code_unit(a, b)
    } else {
        ra.cmp(&rb)
    }
}

/// `makeProperLayering`: placeholders on every layer a long edge passes.
pub(crate) fn make_proper_layering(layering: Layering, g0: &Graph) -> (Layering, Graph) {
    let g = g0.normalize();
    let Layering {
        mut layers,
        mut rank_of,
        mut dummy,
    } = layering;
    let mut node_by_id = g.node_by_id.clone();
    let mut keys = g.keys.clone();
    let mut new_dummies: Vec<Id> = Vec::new();
    let mut seq = 0usize;
    let mut edges_sorted: Vec<&GEdge> = g.edges.iter().collect();
    js_sort(&mut edges_sorted, |a, b| {
        if a.id != b.id {
            return by_code_unit(&a.id, &b.id);
        }
        if a.src == b.src {
            by_code_unit(&a.dst, &b.dst)
        } else {
            by_code_unit(&a.src, &b.src)
        }
    });
    let mut new_edges: Vec<GEdge> = Vec::with_capacity(g.edges.len());
    for e in edges_sorted {
        let ru = rank(&rank_of, &e.src);
        let rv = rank(&rank_of, &e.dst);
        if rv - ru <= 1 {
            new_edges.push(e.clone());
            continue;
        }
        let mut prev = e.src.clone();
        let mut k = 0;
        for l in ru + 1..rv {
            let id: Id = Rc::from(format!("\0placeholder\0{seq}"));
            seq += 1;
            if node_by_id.insert(id.clone(), GNode::Dummy).is_none() {
                keys.push(id.clone());
            }
            if dummy.insert(id.clone()) {
                new_dummies.push(id.clone());
            }
            let l = l.max(0) as usize;
            while layers.len() <= l {
                layers.push(Vec::new());
            }
            layers[l].push(id.clone());
            rank_of.insert(id.clone(), l as i64);
            new_edges.push(GEdge {
                id: Rc::from(format!("{}#{k}", e.id)),
                src: prev,
                dst: id.clone(),
                rf: e.rf,
            });
            prev = id;
            k += 1;
        }
        let last = rv - ru - 2;
        new_edges.push(GEdge {
            id: Rc::from(format!("{}#{}", e.id, (last + 1).max(0))),
            src: prev,
            dst: e.dst.clone(),
            rf: e.rf,
        });
    }
    let known: HashSet<&Id> = g.nodes.iter().collect();
    let mut nodes = g.nodes.clone();
    nodes.extend(new_dummies.into_iter().filter(|d| !known.contains(d)));
    let graph = Graph {
        nodes,
        edges: new_edges,
        node_by_id,
        keys,
    };
    (
        Layering {
            layers,
            rank_of,
            dummy,
        },
        graph,
    )
}
