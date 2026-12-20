//! Phase 3, the order within layers (`phase3.ordering.ts`), and the automatic lane order
//! (`laneOrdering.ts`).

use std::cmp::Ordering;

use super::graph::{build_top_lane_order, resolve_top_lane_order, GEdge, Graph, Id, TopLanes};
use super::{by_code_unit, js_sort, ord, Data};
use crate::grid::hash::{HashMap, HashSet};

fn median(values: &[i64]) -> f64 {
    let n = values.len();
    if n == 0 {
        return f64::INFINITY;
    }
    let mut a = values.to_vec();
    a.sort_unstable();
    if n % 2 == 1 {
        a[(n - 1) / 2] as f64
    } else {
        0.5 * (a[n / 2 - 1] as f64 + a[n / 2] as f64)
    }
}

fn barycenter(values: &[i64]) -> f64 {
    if values.is_empty() {
        return f64::INFINITY;
    }
    values.iter().fold(0.0, |a, &v| a + v as f64) / values.len() as f64
}

/// `edgesAtNodes`: the edges leaving and entering each node, in edge order.
struct EdgesAt {
    leaving: HashMap<Id, Vec<usize>>,
    entering: HashMap<Id, Vec<usize>>,
}

fn layer_index(layer: &[Id]) -> HashMap<&str, i64> {
    let mut m = HashMap::with_capacity_and_hasher(layer.len(), Default::default());
    for (i, id) in layer.iter().enumerate() {
        m.insert(&**id, i as i64);
    }
    m
}

fn neighbor_positions(
    target: &[Id],
    fixed: &HashMap<&str, i64>,
    edges: &[GEdge],
    at: &EdgesAt,
    down: bool,
) -> HashMap<Id, Vec<i64>> {
    let mut out: HashMap<Id, Vec<i64>> =
        HashMap::with_capacity_and_hasher(target.len(), Default::default());
    for v in target {
        if out.contains_key(v) {
            continue;
        }
        let near = if down {
            at.entering.get(v)
        } else {
            at.leaving.get(v)
        };
        let mut positions = Vec::new();
        for &e in near.map_or(&[][..], |l| l.as_slice()) {
            let end = if down { &edges[e].src } else { &edges[e].dst };
            if let Some(&p) = fixed.get(&**end) {
                positions.push(p);
            }
        }
        out.insert(v.clone(), positions);
    }
    out
}

fn sort_by_heuristic(
    nodes: &[Id],
    positions: &HashMap<Id, Vec<i64>>,
    current: &HashMap<&str, i64>,
) -> Vec<Id> {
    let medians: HashMap<&str, f64> = nodes
        .iter()
        .map(|id| {
            (
                &**id,
                median(positions.get(id).map_or(&[][..], |p| p.as_slice())),
            )
        })
        .collect();
    let mut out = nodes.to_vec();
    js_sort(&mut out, |a, b| {
        let sa = medians[&**a];
        let sb = medians[&**b];
        if sa == sb {
            let ia = current.get(&**a).copied().unwrap_or(0);
            let ib = current.get(&**b).copied().unwrap_or(0);
            return if ia != ib {
                ia.cmp(&ib)
            } else {
                by_code_unit(a, b)
            };
        }
        if !sa.is_finite() {
            return Ordering::Greater;
        }
        if !sb.is_finite() {
            return Ordering::Less;
        }
        ord(sa - sb)
    });
    out
}

fn reorder_layer(
    fixed_layer: &[Id],
    target: &[Id],
    edges: &[GEdge],
    at: &EdgesAt,
    down: bool,
    lanes: &TopLanes,
    lane_order: &[String],
) -> Vec<Id> {
    let fixed = layer_index(fixed_layer);
    let current = layer_index(target);
    let positions = neighbor_positions(target, &fixed, edges, at, down);
    if lane_order.is_empty() {
        return sort_by_heuristic(target, &positions, &current);
    }
    let mut by_lane: HashMap<Option<&str>, Vec<Id>> = HashMap::default();
    for id in target {
        by_lane
            .entry(lanes.of(id).map(|l| &**l))
            .or_default()
            .push(id.clone());
    }
    let mut result: Vec<Id> = Vec::with_capacity(target.len());
    for lane in lane_order {
        if let Some(nodes) = by_lane.get(&Some(lane.as_str())) {
            if !nodes.is_empty() {
                result.extend(sort_by_heuristic(nodes, &positions, &current));
            }
        }
    }
    if let Some(nulls) = by_lane.get(&None).filter(|n| !n.is_empty()) {
        let sorted = sort_by_heuristic(nulls, &positions, &current);
        let mut known: HashMap<Id, f64> = HashMap::default();
        for nid in sorted {
            let bc = barycenter(positions.get(&nid).map_or(&[][..], |p| p.as_slice()));
            let mut at_index = result.len();
            if bc.is_finite() {
                for (i, rid) in result.iter().enumerate() {
                    let r_bc = *known.entry(rid.clone()).or_insert_with(|| {
                        barycenter(positions.get(rid).map_or(&[][..], |p| p.as_slice()))
                    });
                    if bc < r_bc {
                        at_index = i;
                        break;
                    }
                }
            }
            result.insert(at_index, nid);
        }
    }
    result
}

fn crossings_of_neighbours(left: &[i64], right: &[i64]) -> i64 {
    let mut count = 0;
    let mut below = 0;
    for &p in left {
        while below < right.len() && right[below] < p {
            below += 1;
        }
        count += below as i64;
    }
    count
}

fn far_end_positions(
    layer: &[Id],
    edges_of: &HashMap<Id, Vec<usize>>,
    edges: &[GEdge],
    src_end: bool,
    other: &[Id],
) -> HashMap<Id, Vec<i64>> {
    let other_index = layer_index(other);
    let mut out: HashMap<Id, Vec<i64>> =
        HashMap::with_capacity_and_hasher(layer.len(), Default::default());
    for id in layer {
        if out.contains_key(id) {
            continue;
        }
        let mut list = Vec::new();
        for &e in edges_of.get(id).map_or(&[][..], |l| l.as_slice()) {
            let far = if src_end {
                &edges[e].src
            } else {
                &edges[e].dst
            };
            if let Some(&p) = other_index.get(&**far) {
                list.push(p);
            }
        }
        list.sort_unstable();
        out.insert(id.clone(), list);
    }
    out
}

fn transpose_improve(
    upper: &[Id],
    current: &[Id],
    edges: &[GEdge],
    at: &EdgesAt,
    next: &[Id],
    lanes: &TopLanes,
) -> Vec<Id> {
    let mut best = current.to_vec();
    let above = far_end_positions(current, &at.entering, edges, true, upper);
    let below = far_end_positions(current, &at.leaving, edges, false, next);
    let crossings = |a: &Id, b: &Id| {
        crossings_of_neighbours(&above[a], &above[b])
            + crossings_of_neighbours(&below[a], &below[b])
    };
    let mut improved = true;
    while improved {
        improved = false;
        for i in 0..best.len().saturating_sub(1) {
            let (a, b) = (best[i].clone(), best[i + 1].clone());
            if lanes.of(&a) != lanes.of(&b) {
                continue;
            }
            if crossings(&b, &a) < crossings(&a, &b) {
                best.swap(i, i + 1);
                improved = true;
            }
        }
    }
    best
}

/// `orderLayers`.
pub(crate) fn order_layers(
    layers: &[Vec<Id>],
    g: &Graph,
    data: &Data,
    lane_order: Option<&[String]>,
) -> Vec<Vec<Id>> {
    let mut layers = layers.to_vec();
    let mut at = EdgesAt {
        leaving: HashMap::default(),
        entering: HashMap::default(),
    };
    for (i, e) in g.edges.iter().enumerate() {
        at.leaving.entry(e.src.clone()).or_default().push(i);
        at.entering.entry(e.dst.clone()).or_default().push(i);
    }
    let lanes = TopLanes::new(g, data);
    let lane_order = resolve_top_lane_order(data, lane_order);
    let n = layers.len();
    let none: Vec<Id> = Vec::new();
    for _ in 0..3 {
        for i in 1..n {
            layers[i] = reorder_layer(
                &layers[i - 1],
                &layers[i],
                &g.edges,
                &at,
                true,
                &lanes,
                &lane_order,
            );
            let next = if i + 1 < n { &layers[i + 1] } else { &none };
            layers[i] = transpose_improve(&layers[i - 1], &layers[i], &g.edges, &at, next, &lanes);
        }
        for i in (0..n.saturating_sub(1)).rev() {
            layers[i] = reorder_layer(
                &layers[i + 1],
                &layers[i],
                &g.edges,
                &at,
                false,
                &lanes,
                &lane_order,
            );
            let next = if i > 0 { &layers[i - 1] } else { &none };
            layers[i] = transpose_improve(&layers[i + 1], &layers[i], &g.edges, &at, next, &lanes);
        }
    }
    layers
}

pub(crate) const AUTOMATIC_LANE_ORDERING_RESTARTS: usize = 8;

fn hash_string(input: &str) -> u32 {
    let mut hash: u32 = 2166136261;
    for unit in input.encode_utf16() {
        hash ^= u32::from(unit);
        hash = hash.wrapping_mul(16777619);
    }
    hash
}

fn mulberry32(seed: u32) -> impl FnMut() -> f64 {
    let mut state = seed;
    move || {
        state = state.wrapping_add(1831565813);
        let mut t = state;
        t = (t ^ (t >> 15)).wrapping_mul(t | 1);
        t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
        f64::from(t ^ (t >> 14)) / 4294967296.0
    }
}

struct Weight {
    a: String,
    b: String,
    weight: i64,
}

fn arrangement_cost(order: &[String], weights: &[Weight]) -> i64 {
    let position: HashMap<&str, i64> = order
        .iter()
        .enumerate()
        .map(|(i, l)| (l.as_str(), i as i64))
        .collect();
    let mut cost = 0;
    for w in weights {
        if let (Some(ai), Some(bi)) = (position.get(w.a.as_str()), position.get(w.b.as_str())) {
            cost += w.weight * (ai - bi).abs();
        }
    }
    cost
}

/// `optimizeTopLaneOrder`: lanes that share edges side by side, by greedy swaps from the
/// source order and from seeded shuffles of it.
pub(crate) fn optimize_top_lane_order(g: &Graph, data: &Data) -> Vec<String> {
    let source = build_top_lane_order(data);
    if source.len() < 2 {
        return source;
    }
    let source_index: HashMap<&str, i64> = source
        .iter()
        .enumerate()
        .map(|(i, l)| (l.as_str(), i as i64))
        .collect();
    let lanes = TopLanes::new(g, data);
    let mut weights: Vec<Weight> = Vec::new();
    let mut slot: HashMap<String, usize> = HashMap::default();
    for e in &data.edges {
        if e.is_layout_only || e.start.is_empty() || e.end.is_empty() {
            continue;
        }
        if !g.node_by_id.contains_key(e.start.as_str())
            || !g.node_by_id.contains_key(e.end.as_str())
        {
            continue;
        }
        let (Some(la), Some(lb)) = (lanes.of(&e.start), lanes.of(&e.end)) else {
            continue;
        };
        if la.is_empty() || lb.is_empty() || la == lb {
            continue;
        }
        let (Some(&ia), Some(&ib)) = (source_index.get(&**la), source_index.get(&**lb)) else {
            continue;
        };
        let (a, b) = if ia <= ib { (la, lb) } else { (lb, la) };
        let key = format!("{a}\0{b}");
        match slot.get(&key) {
            Some(&k) => weights[k].weight += 1,
            None => {
                slot.insert(key, weights.len());
                weights.push(Weight {
                    a: a.to_string(),
                    b: b.to_string(),
                    weight: 1,
                });
            }
        }
    }
    if weights.is_empty() {
        return source;
    }
    let greedy = |start: Vec<String>| -> (Vec<String>, i64, i64) {
        let mut order = start;
        let mut cost = arrangement_cost(&order, &weights);
        let mut changed = true;
        let mut sweeps = 0;
        let max_sweeps = order.len().max(1);
        while changed && sweeps < max_sweeps {
            changed = false;
            sweeps += 1;
            for i in 0..order.len() - 1 {
                order.swap(i, i + 1);
                let next = arrangement_cost(&order, &weights);
                if next < cost {
                    cost = next;
                    changed = true;
                } else {
                    order.swap(i, i + 1);
                }
            }
        }
        let distance = order
            .iter()
            .enumerate()
            .map(|(i, l)| {
                (i as i64 - source_index.get(l.as_str()).copied().unwrap_or(i as i64)).abs()
            })
            .sum();
        (order, cost, distance)
    };
    let mut best = greedy(source.clone());
    let mut sorted: Vec<&Weight> = weights.iter().collect();
    js_sort(&mut sorted, |a, b| {
        if a.a == b.a {
            by_code_unit(&a.b, &b.b)
        } else {
            by_code_unit(&a.a, &b.a)
        }
    });
    let signature = sorted
        .iter()
        .map(|w| format!("{}:{}:{}", w.a, w.b, w.weight))
        .collect::<Vec<_>>()
        .join("|");
    let joined = source.join("|");
    for restart in 0..AUTOMATIC_LANE_ORDERING_RESTARTS {
        let seed = hash_string(&format!("{joined}#{signature}#{restart}"));
        let mut random = mulberry32(seed);
        let mut start = source.clone();
        for i in (1..start.len()).rev() {
            let j = (random() * (i + 1) as f64).floor() as usize;
            start.swap(i, j);
        }
        let candidate = greedy(start);
        let better = if candidate.1 != best.1 {
            candidate.1 < best.1
        } else {
            candidate.2 < best.2
        };
        if better {
            best = candidate;
        }
    }
    best.0
}

/// `withEmptyLanesBesideDeclaredNeighbours`.
pub(crate) fn with_empty_lanes_beside_declared(
    drawn: &[String],
    declared: &[String],
    empty: &HashSet<String>,
) -> Vec<String> {
    let mut order: Vec<String> = drawn
        .iter()
        .filter(|id| !empty.contains(*id))
        .cloned()
        .collect();
    for (index, id) in declared.iter().enumerate() {
        if !empty.contains(id) {
            continue;
        }
        let slot = if index > 0 {
            order
                .iter()
                .position(|o| *o == declared[index - 1])
                .map_or(0, |p| p + 1)
        } else {
            match declared.iter().find(|d| order.contains(d)) {
                None => 0,
                Some(next) => order.iter().position(|o| o == next).unwrap_or(0),
            }
        };
        order.insert(slot, id.clone());
    }
    order
}
