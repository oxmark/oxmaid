//! The node placement phases: `toGraphView`, `sugiyamaLayout` (cycle removal,
//! lane-aware layering, dummy nodes, ordering, coordinates) and
//! `writeBackToLayoutData`.

use super::{js_default_sort, js_sort, js_str_lt, locale_cmp, num_ord, Bounds, LaneModel, Layout};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone)]
struct EdgeRef {
    id: String,
    src: String,
    dst: String,
    /// Index of the layout edge (`ref`).
    r: usize,
}

#[derive(Debug, Clone, Default)]
struct GNode {
    is_group: bool,
    is_dummy: bool,
    width: f64,
    height: f64,
}

#[derive(Debug, Clone, Default)]
struct Graph {
    nodes: Vec<String>,
    edges: Vec<EdgeRef>,
    /// `nodeById`, in insertion order.
    order: Vec<String>,
    by_id: HashMap<String, GNode>,
}

impl Graph {
    fn insert(&mut self, id: String, node: GNode) {
        if self.by_id.insert(id.clone(), node).is_none() {
            self.order.push(id);
        }
    }
    fn is_group(&self, id: &str) -> bool {
        self.by_id.get(id).is_some_and(|n| n.is_group)
    }
}

fn to_graph_view(layout: &Layout) -> Graph {
    let mut g = Graph::default();
    for n in layout.nodes.iter().filter(|n| !n.is_edge_label) {
        g.insert(
            n.id.clone(),
            GNode {
                is_group: n.is_group,
                is_dummy: false,
                width: n.width.unwrap_or(0.0),
                height: n.height.unwrap_or(0.0),
            },
        );
    }
    for (i, e) in layout.edges.iter().enumerate() {
        if e.is_layout_only || e.start.is_empty() || e.end.is_empty() || e.start == e.end {
            continue;
        }
        g.edges.push(EdgeRef {
            id: e.id.clone(),
            src: e.start.clone(),
            dst: e.end.clone(),
            r: i,
        });
    }
    let all: Vec<_> = layout.nodes.iter().filter(|n| !n.is_edge_label).collect();
    let mut nodes: Vec<String> = all
        .iter()
        .filter(|n| n.is_group)
        .rev()
        .map(|n| n.id.clone())
        .collect();
    nodes.extend(all.iter().filter(|n| !n.is_group).map(|n| n.id.clone()));
    g.nodes = nodes;
    g
}

fn normalize(g: &Graph) -> Graph {
    let mut seen = HashSet::new();
    let mut edges = Vec::new();
    for e in &g.edges {
        if !g.by_id.contains_key(&e.src) || !g.by_id.contains_key(&e.dst) {
            continue;
        }
        let key = format!("{}:{}->{}", e.id, e.src, e.dst);
        if seen.insert(key) {
            edges.push(e.clone());
        }
    }
    Graph {
        nodes: g.order.clone(),
        edges,
        order: g.order.clone(),
        by_id: g.by_id.clone(),
    }
}

fn in_degrees(g: &Graph) -> Vec<(String, i64)> {
    let mut indeg: Vec<(String, i64)> = Vec::new();
    let mut pos: HashMap<String, usize> = HashMap::new();
    for v in &g.nodes {
        if !pos.contains_key(v) {
            pos.insert(v.clone(), indeg.len());
            indeg.push((v.clone(), 0));
        }
    }
    for e in &g.edges {
        match pos.get(&e.dst) {
            Some(&i) => indeg[i].1 += 1,
            None => {
                pos.insert(e.dst.clone(), indeg.len());
                indeg.push((e.dst.clone(), 1));
            }
        }
    }
    indeg
}

fn sorted_successors(g: &Graph) -> HashMap<String, Vec<String>> {
    let mut succ: HashMap<String, Vec<String>> = HashMap::new();
    for v in &g.nodes {
        succ.insert(v.clone(), Vec::new());
    }
    for e in &g.edges {
        succ.entry(e.src.clone()).or_default().push(e.dst.clone());
    }
    for s in succ.values_mut() {
        js_sort(s, |a, b| locale_cmp(a, b));
    }
    succ
}

fn sorted_zero_in_degree(g: &Graph, indeg: &[(String, i64)]) -> Vec<String> {
    let mut sorted: Vec<String> = indeg
        .iter()
        .filter(|(_, d)| *d == 0)
        .map(|(id, _)| id.clone())
        .collect();
    js_sort(&mut sorted, |a, b| locale_cmp(a, b));
    let linked: HashSet<&str> = g
        .edges
        .iter()
        .flat_map(|e| [e.src.as_str(), e.dst.as_str()])
        .collect();
    let unconnected_test = |id: &str| !linked.contains(id) && !g.is_group(id);
    let unconnected: Vec<String> = indeg
        .iter()
        .filter(|(id, d)| *d == 0 && unconnected_test(id))
        .map(|(id, _)| id.clone())
        .collect();
    let mut next = 0;
    sorted
        .into_iter()
        .map(|id| {
            if unconnected_test(&id) {
                next += 1;
                unconnected[next - 1].clone()
            } else {
                id
            }
        })
        .collect()
}

fn topo_sort_if_acyclic(g: &Graph) -> Option<Vec<String>> {
    let mut indeg_v = in_degrees(g);
    let mut queue = sorted_zero_in_degree(g, &indeg_v);
    let pos: HashMap<String, usize> = indeg_v
        .iter()
        .enumerate()
        .map(|(i, (id, _))| (id.clone(), i))
        .collect();
    let adj = sorted_successors(g);
    let mut order = Vec::new();
    while !queue.is_empty() {
        let u = queue.remove(0);
        order.push(u.clone());
        for v in adj.get(&u).into_iter().flatten() {
            let i = pos[v];
            indeg_v[i].1 -= 1;
            if indeg_v[i].1 == 0 {
                let mut k = 0;
                while k < queue.len() && js_str_lt(&queue[k], v) {
                    k += 1;
                }
                queue.insert(k, v.clone());
            }
        }
    }
    (order.len() == g.nodes.len()).then_some(order)
}

fn topo_sort_by_generation_if_acyclic(g: &Graph) -> Option<Vec<String>> {
    let mut indeg_v = in_degrees(g);
    let pos: HashMap<String, usize> = indeg_v
        .iter()
        .enumerate()
        .map(|(i, (id, _))| (id.clone(), i))
        .collect();
    let adj = sorted_successors(g);
    let mut frontier = sorted_zero_in_degree(g, &indeg_v);
    let mut order = Vec::new();
    while !frontier.is_empty() {
        let mut next = Vec::new();
        for u in &frontier {
            order.push(u.clone());
            for v in adj.get(u).into_iter().flatten() {
                let i = pos[v];
                indeg_v[i].1 -= 1;
                if indeg_v[i].1 == 0 {
                    next.push(v.clone());
                }
            }
        }
        js_sort(&mut next, |a, b| locale_cmp(a, b));
        frontier = next;
    }
    (order.len() == g.nodes.len()).then_some(order)
}

fn remove_cycles(g: &Graph) -> Graph {
    let gn = normalize(g);
    let mut adj: HashMap<String, Vec<usize>> = HashMap::new();
    for v in &gn.nodes {
        adj.insert(v.clone(), Vec::new());
    }
    for (i, e) in gn.edges.iter().enumerate() {
        adj.entry(e.src.clone()).or_default().push(i);
    }
    for list in adj.values_mut() {
        js_sort(list, |&a, &b| {
            let (a, b) = (&gn.edges[a], &gn.edges[b]);
            if a.dst == b.dst {
                locale_cmp(&a.id, &b.id)
            } else {
                locale_cmp(&a.dst, &b.dst)
            }
        });
    }
    let mut color: HashMap<String, u8> = gn.nodes.iter().map(|v| (v.clone(), 0)).collect();
    let mut reversed: HashSet<String> = HashSet::new();
    fn dfs(
        u: &str,
        gn: &Graph,
        adj: &HashMap<String, Vec<usize>>,
        color: &mut HashMap<String, u8>,
        reversed: &mut HashSet<String>,
    ) {
        color.insert(u.to_string(), 1);
        for &i in adj.get(u).into_iter().flatten() {
            let e = &gn.edges[i];
            match color.get(&e.dst).copied().unwrap_or(0) {
                0 => dfs(&e.dst, gn, adj, color, reversed),
                1 => {
                    reversed.insert(format!("{}:{}->{}", e.id, e.src, e.dst));
                }
                _ => {}
            }
        }
        color.insert(u.to_string(), 2);
    }
    let indeg: HashMap<String, i64> = in_degrees(&gn).into_iter().collect();
    let seeds: Vec<String> = gn
        .nodes
        .iter()
        .filter(|v| indeg.get(*v).copied().unwrap_or(0) == 0)
        .chain(
            gn.nodes
                .iter()
                .filter(|v| indeg.get(*v).copied().unwrap_or(0) != 0),
        )
        .cloned()
        .collect();
    for v in &seeds {
        if color.get(v).copied().unwrap_or(0) == 0 {
            dfs(v, &gn, &adj, &mut color, &mut reversed);
        }
    }
    let edges = gn
        .edges
        .iter()
        .map(|e| {
            if reversed.contains(&format!("{}:{}->{}", e.id, e.src, e.dst)) {
                EdgeRef {
                    id: e.id.clone(),
                    src: e.dst.clone(),
                    dst: e.src.clone(),
                    r: e.r,
                }
            } else {
                e.clone()
            }
        })
        .collect();
    Graph {
        nodes: gn.nodes.clone(),
        edges,
        order: gn.order.clone(),
        by_id: gn.by_id.clone(),
    }
}

/// `createTopLaneResolver`: a node's lane, `None` outside lanes (and for
/// lanes and dummies).
struct TopLane {
    map: HashMap<String, Option<String>>,
}

impl TopLane {
    fn new(g: &Graph, model: &LaneModel) -> Self {
        TopLane {
            map: g
                .nodes
                .iter()
                .map(|id| (id.clone(), model.lane_id_of(id)))
                .collect(),
        }
    }
    fn of(&self, id: &str) -> Option<String> {
        self.map.get(id).cloned().flatten()
    }
}

struct Layering {
    layers: Vec<Vec<String>>,
    rank: HashMap<String, i64>,
}

fn assign_layers_lane_aware_compact(g0: &Graph, model: &LaneModel, lr: bool) -> Layering {
    let g = normalize(g0);
    let order = if lr {
        topo_sort_by_generation_if_acyclic(&g)
    } else {
        topo_sort_if_acyclic(&g)
    }
    .unwrap_or_else(|| {
        let mut v = g.nodes.clone();
        js_default_sort(&mut v);
        v
    });
    let top = TopLane::new(&g, model);
    let lane_of = |id: &str| top.of(id).unwrap_or_else(|| id.to_string());
    let mut rank: HashMap<String, i64> = HashMap::new();
    let mut next_free: HashMap<String, i64> = HashMap::new();
    for v in &order {
        if g.is_group(v) {
            continue;
        }
        let mut base = 0;
        for e in g.edges.iter().filter(|e| &e.dst == v) {
            let ru = rank.get(&e.src).copied().unwrap_or(0);
            let w = i64::from(lane_of(&e.src) == lane_of(v));
            base = base.max(ru + w);
        }
        let lane = lane_of(v);
        let nf = next_free.get(&lane).copied().unwrap_or(0);
        let l = base.max(nf);
        rank.insert(v.clone(), l);
        next_free.insert(lane, l + 1);
    }
    let layers = layers_from_ranks(&g, &order, &rank, true);
    Layering { layers, rank }
}

/// `assignLayers_Gravity`, used when cross-lane links count for ranks:
/// longest-path ranks relaxed towards the average of their neighbours.
/// Mermaid first reorders the longest-path ranks to reduce crossings
/// (`optimizeRanksByCrossings`); that step is not ported.
fn assign_layers_gravity(g0: &Graph, model: &LaneModel) -> Layering {
    let g = normalize(g0);
    let order = topo_sort_if_acyclic(&g).unwrap_or_else(|| {
        let mut v = g.nodes.clone();
        js_default_sort(&mut v);
        v
    });
    // `assignLayers_LongestPath` without the lane filter, compacting a node
    // with one incoming link from another lane onto its source's rank
    // (`compactSingleInput`).
    let top_lane = TopLane::new(&g, model);
    let mut rank: HashMap<String, i64> = HashMap::new();
    for v in &order {
        let inc: Vec<&EdgeRef> = g.edges.iter().filter(|e| &e.dst == v).collect();
        let r = match inc.as_slice() {
            [] => 0,
            [e] => {
                let ru = rank.get(&e.src).copied().unwrap_or(0);
                if top_lane.of(&e.src) != top_lane.of(v) {
                    ru
                } else {
                    ru + 1
                }
            }
            _ => inc
                .iter()
                .map(|e| rank.get(&e.src).copied().unwrap_or(0) + 1)
                .max()
                .unwrap_or(0),
        };
        rank.insert(v.clone(), r);
    }
    let mut preds: HashMap<String, Vec<String>> = HashMap::new();
    let mut succs: HashMap<String, Vec<String>> = HashMap::new();
    for e in &g.edges {
        succs.entry(e.src.clone()).or_default().push(e.dst.clone());
        preds.entry(e.dst.clone()).or_default().push(e.src.clone());
    }
    let none: Vec<String> = Vec::new();
    let rev: Vec<String> = order.iter().rev().cloned().collect();
    let r = |rank: &HashMap<String, i64>, id: &str| rank.get(id).copied().unwrap_or(0);
    let relax = |rank: &mut HashMap<String, i64>, nodes: &[String]| -> bool {
        let mut changed = false;
        for v in nodes {
            let ps = preds.get(v).unwrap_or(&none);
            let ss = succs.get(v).unwrap_or(&none);
            if ps.is_empty() && ss.is_empty() {
                continue;
            }
            let own = r(rank, v) as f64;
            let pred_avg = if ps.is_empty() {
                own
            } else {
                ps.iter().map(|u| (r(rank, u) + 1) as f64).sum::<f64>() / ps.len() as f64
            };
            let succ_avg = if ss.is_empty() {
                own
            } else {
                ss.iter().map(|w| (r(rank, w) - 1) as f64).sum::<f64>() / ss.len() as f64
            };
            let desired = js_round((pred_avg + succ_avg) / 2.0) as i64;
            let lb = ps.iter().map(|u| r(rank, u) + 1).fold(0, i64::max);
            let ub = if ss.is_empty() {
                lb.max(desired)
            } else {
                ss.iter().map(|w| r(rank, w) - 1).fold(i64::MAX, i64::min)
            };
            let clamped = desired.max(lb).min(ub);
            if clamped != r(rank, v) {
                rank.insert(v.clone(), clamped);
                changed = true;
            }
        }
        changed
    };
    for _ in 0..8 {
        let forward = relax(&mut rank, &order);
        let backward = relax(&mut rank, &rev);
        if !forward && !backward {
            break;
        }
    }
    for v in &order {
        let lb = preds
            .get(v)
            .unwrap_or(&none)
            .iter()
            .map(|u| r(&rank, u) + 1)
            .fold(0, i64::max);
        if r(&rank, v) < lb {
            rank.insert(v.clone(), lb);
        }
    }
    for v in &rev {
        let ss = succs.get(v).unwrap_or(&none);
        if !ss.is_empty() {
            let ub = ss.iter().map(|w| r(&rank, w) - 1).fold(i64::MAX, i64::min);
            if r(&rank, v) > ub {
                rank.insert(v.clone(), ub);
            }
        }
    }
    let layers = layers_from_ranks(&g, &order, &rank, false);
    Layering { layers, rank }
}

/// `buildLayersFromRanks`; `skip_groups` leaves the groups out.
fn layers_from_ranks(
    g: &Graph,
    order: &[String],
    rank: &HashMap<String, i64>,
    skip_groups: bool,
) -> Vec<Vec<String>> {
    let mut max_rank = 0;
    for v in &g.nodes {
        if skip_groups && g.is_group(v) {
            continue;
        }
        max_rank = max_rank.max(rank.get(v).copied().unwrap_or(0));
    }
    let mut layers = vec![Vec::new(); max_rank as usize + 1];
    for v in order {
        if skip_groups && g.is_group(v) {
            continue;
        }
        let r = rank.get(v).copied().unwrap_or(0).max(0) as usize;
        layers[r].push(v.clone());
    }
    layers
}

fn make_proper_layering(layering: &mut Layering, g0: &Graph) -> Graph {
    let g = normalize(g0);
    let mut by = g.clone();
    let mut dummies: Vec<String> = Vec::new();
    let mut edges_sorted = g.edges.clone();
    js_sort(&mut edges_sorted, |a, b| {
        if a.id == b.id {
            if a.src == b.src {
                locale_cmp(&a.dst, &b.dst)
            } else {
                locale_cmp(&a.src, &b.src)
            }
        } else {
            locale_cmp(&a.id, &b.id)
        }
    });
    let mut new_edges = Vec::new();
    for e in edges_sorted {
        let ru = layering.rank.get(&e.src).copied().unwrap_or(0);
        let rv = layering.rank.get(&e.dst).copied().unwrap_or(0);
        if rv - ru <= 1 {
            new_edges.push(e);
            continue;
        }
        let mut prev = e.src.clone();
        let mut k = 0;
        for l in (ru + 1)..rv {
            let id = format!("placeholder-{}", dummies.len());
            by.insert(
                id.clone(),
                GNode {
                    is_dummy: true,
                    ..GNode::default()
                },
            );
            dummies.push(id.clone());
            while layering.layers.len() as i64 <= l {
                layering.layers.push(Vec::new());
            }
            layering.layers[l as usize].push(id.clone());
            layering.rank.insert(id.clone(), l);
            new_edges.push(EdgeRef {
                id: format!("{}#{}", e.id, k),
                src: prev,
                dst: id.clone(),
                r: e.r,
            });
            prev = id;
            k += 1;
        }
        let last = rv - ru - 2;
        new_edges.push(EdgeRef {
            id: format!("{}#{}", e.id, (last + 1).max(0)),
            src: prev,
            dst: e.dst.clone(),
            r: e.r,
        });
    }
    let mut nodes = g.nodes.clone();
    nodes.extend(dummies);
    Graph {
        nodes,
        edges: new_edges,
        order: by.order,
        by_id: by.by_id,
    }
}

fn layer_index(layer: &[String]) -> HashMap<String, usize> {
    let mut m = HashMap::new();
    for (i, id) in layer.iter().enumerate() {
        m.insert(id.clone(), i);
    }
    m
}

fn count_inversions(values: &mut [usize]) -> usize {
    fn count(v: &mut [usize], tmp: &mut [usize], left: usize, right: usize) -> usize {
        if right - left <= 1 {
            return 0;
        }
        let mid = (left + right) >> 1;
        let mut inv = count(v, tmp, left, mid) + count(v, tmp, mid, right);
        let (mut i, mut j, mut k) = (left, mid, left);
        while i < mid || j < right {
            if j >= right || (i < mid && v[i] <= v[j]) {
                tmp[k] = v[i];
                i += 1;
            } else {
                tmp[k] = v[j];
                j += 1;
                inv += mid - i;
            }
            k += 1;
        }
        v[left..right].copy_from_slice(&tmp[left..right]);
        inv
    }
    let mut tmp = vec![0; values.len()];
    let n = values.len();
    count(values, &mut tmp, 0, n)
}

fn crossings_between(upper: &[String], lower: &[String], edges: &[&EdgeRef]) -> usize {
    let ui = layer_index(upper);
    let li = layer_index(lower);
    let mut pairs: Vec<(usize, usize)> = Vec::new();
    for e in edges {
        if let (Some(&u), Some(&v)) = (ui.get(&e.src), li.get(&e.dst)) {
            pairs.push((u, v));
        }
    }
    pairs.sort();
    let mut vs: Vec<usize> = pairs.into_iter().map(|p| p.1).collect();
    count_inversions(&mut vs)
}

fn median(values: &[f64]) -> f64 {
    let n = values.len();
    if n == 0 {
        return f64::INFINITY;
    }
    let mut a = values.to_vec();
    js_sort(&mut a, |x, y| num_ord(x - y));
    if n % 2 == 1 {
        a[(n - 1) / 2]
    } else {
        0.5 * (a[n / 2 - 1] + a[n / 2])
    }
}

fn barycenter(values: &[f64]) -> f64 {
    if values.is_empty() {
        return f64::INFINITY;
    }
    values.iter().sum::<f64>() / values.len() as f64
}

fn sort_by_heuristic(
    nodes: &[String],
    positions: &HashMap<String, Vec<f64>>,
    current: &HashMap<String, usize>,
) -> Vec<String> {
    let mut out = nodes.to_vec();
    let empty = Vec::new();
    js_sort(&mut out, |a, b| {
        let sa = median(positions.get(a).unwrap_or(&empty));
        let sb = median(positions.get(b).unwrap_or(&empty));
        if sa == sb {
            let ia = current.get(a).copied().unwrap_or(0);
            let ib = current.get(b).copied().unwrap_or(0);
            return if ia != ib {
                ia.cmp(&ib)
            } else {
                locale_cmp(a, b)
            };
        }
        if !sa.is_finite() {
            return Ordering::Greater;
        }
        if !sb.is_finite() {
            return Ordering::Less;
        }
        num_ord(sa - sb)
    });
    out
}

fn reorder_layer(
    fixed: &[String],
    target: &[String],
    edges: &[EdgeRef],
    down: bool,
    top: &TopLane,
    lane_order: &[String],
) -> Vec<String> {
    let fixed_index = layer_index(fixed);
    let curr = layer_index(target);
    let mut positions: HashMap<String, Vec<f64>> =
        target.iter().map(|v| (v.clone(), Vec::new())).collect();
    for e in edges {
        if down {
            if let (Some(&i), true) = (fixed_index.get(&e.src), positions.contains_key(&e.dst)) {
                positions.get_mut(&e.dst).unwrap().push(i as f64);
            }
        } else if let (Some(&i), true) = (fixed_index.get(&e.dst), positions.contains_key(&e.src)) {
            positions.get_mut(&e.src).unwrap().push(i as f64);
        }
    }
    if lane_order.is_empty() {
        return sort_by_heuristic(target, &positions, &curr);
    }
    let mut by_lane: Vec<(Option<String>, Vec<String>)> = Vec::new();
    for id in target {
        let lane = top.of(id);
        match by_lane.iter_mut().find(|(l, _)| *l == lane) {
            Some((_, v)) => v.push(id.clone()),
            None => by_lane.push((lane, vec![id.clone()])),
        }
    }
    let mut result = Vec::new();
    for lane in lane_order {
        if let Some((_, nodes)) = by_lane.iter().find(|(l, _)| l.as_deref() == Some(lane)) {
            if !nodes.is_empty() {
                result.extend(sort_by_heuristic(nodes, &positions, &curr));
            }
        }
    }
    if let Some((_, nulls)) = by_lane.iter().find(|(l, _)| l.is_none()) {
        let empty = Vec::new();
        for nid in sort_by_heuristic(nulls, &positions, &curr) {
            let bc = barycenter(positions.get(&nid).unwrap_or(&empty));
            let mut best = result.len();
            if bc.is_finite() {
                for (i, rid) in result.iter().enumerate() {
                    let rbc = barycenter(positions.get(rid).unwrap_or(&empty));
                    if bc < rbc {
                        best = i;
                        break;
                    }
                }
            }
            result.insert(best, nid);
        }
    }
    result
}

fn transpose_improve(
    upper: &[String],
    current: &[String],
    edges: &[EdgeRef],
    next: Option<&[String]>,
    top: &TopLane,
) -> Vec<String> {
    let mut best = current.to_vec();
    let upper_set: HashSet<&String> = upper.iter().collect();
    let layer_set: HashSet<&String> = current.iter().collect();
    let edges_in: Vec<&EdgeRef> = edges
        .iter()
        .filter(|e| upper_set.contains(&e.src) && layer_set.contains(&e.dst))
        .collect();
    let edges_out: Option<Vec<&EdgeRef>> = next.map(|n| {
        let ns: HashSet<&String> = n.iter().collect();
        edges
            .iter()
            .filter(|e| layer_set.contains(&e.src) && ns.contains(&e.dst))
            .collect()
    });
    let score = |order: &[String]| -> usize {
        let mut s = crossings_between(upper, order, &edges_in);
        if let (Some(out), Some(n)) = (&edges_out, next) {
            s += crossings_between(order, n, out);
        }
        s
    };
    // Swapping two neighbours only changes the crossings between their own
    // edges, so each swap is scored from the positions of those edges'
    // other ends instead of recounting the layer (same totals).
    let upper_index = layer_index(upper);
    let next_index = next.map(layer_index);
    let mut ends: HashMap<&String, (Vec<usize>, Vec<usize>)> = current
        .iter()
        .map(|id| (id, (Vec::new(), Vec::new())))
        .collect();
    for e in &edges_in {
        if let (Some(&u), Some(entry)) = (upper_index.get(&e.src), ends.get_mut(&e.dst)) {
            entry.0.push(u);
        }
    }
    if let (Some(out), Some(index)) = (&edges_out, &next_index) {
        for e in out {
            if let (Some(&v), Some(entry)) = (index.get(&e.dst), ends.get_mut(&e.src)) {
                entry.1.push(v);
            }
        }
    }
    // Crossings between the edges of `left` and `right`, `left` first.
    let pair_crossings = |left: &String, right: &String| -> usize {
        let (l, r) = (&ends[left], &ends[right]);
        let mut n = 0;
        for (a, b) in [(&l.0, &r.0), (&l.1, &r.1)] {
            for &x in a {
                n += b.iter().filter(|&&y| x > y).count();
            }
        }
        n
    };
    let lane_of: HashMap<String, Option<String>> =
        current.iter().map(|id| (id.clone(), top.of(id))).collect();
    let mut improved = true;
    let mut best_score = score(&best);
    while improved {
        improved = false;
        let mut i = 0;
        while i + 1 < best.len() {
            if lane_of.get(&best[i]) != lane_of.get(&best[i + 1]) {
                i += 1;
                continue;
            }
            let prev = best_score;
            let s = prev - pair_crossings(&best[i], &best[i + 1])
                + pair_crossings(&best[i + 1], &best[i]);
            if s < prev {
                best.swap(i, i + 1);
                best_score = s;
                improved = true;
            }
            i += 1;
        }
    }
    best
}

fn top_lane_order(layout: &Layout, model: &LaneModel) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut lanes: Vec<String> = Vec::new();
    for n in &layout.nodes {
        if model.is_lane(&n.id) && seen.insert(n.id.clone()) {
            lanes.push(n.id.clone());
        }
    }
    lanes.reverse();
    lanes
}

fn order_layers(
    layers0: &[Vec<String>],
    g: &Graph,
    top: &TopLane,
    lane_order: &[String],
) -> Vec<Vec<String>> {
    let mut layers = layers0.to_vec();
    for _ in 0..3 {
        for i in 1..layers.len() {
            layers[i] = reorder_layer(&layers[i - 1], &layers[i], &g.edges, true, top, lane_order);
            let next = layers.get(i + 1).cloned();
            layers[i] =
                transpose_improve(&layers[i - 1], &layers[i], &g.edges, next.as_deref(), top);
        }
        let mut i = layers.len() as i64 - 2;
        while i >= 0 {
            let k = i as usize;
            layers[k] = reorder_layer(&layers[k + 1], &layers[k], &g.edges, false, top, lane_order);
            let next = if k >= 1 {
                Some(layers[k - 1].clone())
            } else {
                None
            };
            layers[k] =
                transpose_improve(&layers[k + 1], &layers[k], &g.edges, next.as_deref(), top);
            i -= 1;
        }
    }
    layers
}

/// `flowAxisStretch`.
pub(super) fn flow_axis_stretch<'a>(nodes: impl Iterator<Item = &'a super::LNode>) -> f64 {
    let mut count = 0usize;
    let (mut tw, mut th) = (0.0, 0.0);
    for n in nodes.filter(|n| !n.is_group && !n.is_edge_label) {
        count += 1;
        tw += n.width.unwrap_or(0.0);
        th += n.height.unwrap_or(0.0);
    }
    if count == 0 {
        return 1.0;
    }
    let aw = tw / count as f64;
    let ah = th / count as f64;
    if ah > 0.0 {
        (aw / ah).max(1.0)
    } else {
        1.0
    }
}

const EDGE_LABEL_CLEARANCE: f64 = 16.0;

struct RowLabel {
    label: String,
    rank: usize,
    lane: Option<String>,
    before: bool,
}

struct GapLabel {
    label: String,
    start: String,
    end: String,
    gap: usize,
    crosses: bool,
}

fn lane_key(l: &Option<String>) -> String {
    l.clone().unwrap_or_else(|| "null".into())
}

#[allow(clippy::too_many_lines)]
fn assign_coordinates(
    layers: &[Vec<String>],
    g: &Graph,
    layout: &Layout,
    model: &LaneModel,
    lane_order_global: &[String],
) -> (HashMap<String, f64>, HashMap<String, f64>) {
    let layer_gap = layout.layer_gap;
    let node_gap = layout.node_gap;
    let lane_gap = node_gap * 2.0;
    let horizontal = layout.direction == "LR" || layout.direction == "RL";
    let mut x: HashMap<String, f64> = HashMap::new();
    let mut y: HashMap<String, f64> = HashMap::new();
    let labels: HashMap<&str, &super::LNode> = layout
        .nodes
        .iter()
        .filter(|n| n.is_edge_label)
        .map(|n| (n.id.as_str(), n))
        .collect();
    let width = |id: &str| -> f64 {
        if let Some(n) = labels.get(id) {
            return n.width.unwrap_or(0.0);
        }
        g.by_id.get(id).map_or(0.0, |n| n.width)
    };
    let height = |id: &str| -> f64 {
        if let Some(n) = labels.get(id) {
            return n.height.unwrap_or(0.0);
        }
        g.by_id.get(id).map_or(0.0, |n| n.height)
    };
    let top_node = TopLane::new(g, model);
    let mut label_lane: HashMap<String, Option<String>> = HashMap::new();
    let mut used: HashSet<Option<String>> = HashSet::new();
    for layer in layers {
        for id in layer {
            used.insert(top_node.of(id));
        }
    }
    let has_null = used.contains(&None);
    let lanes_used: Vec<String> = lane_order_global
        .iter()
        .filter(|l| used.contains(&Some((*l).clone())))
        .cloned()
        .collect();
    let mut columns: Vec<Option<String>> = Vec::new();
    if has_null {
        columns.push(None);
    }
    columns.extend(lanes_used.iter().cloned().map(Some));
    let mut rank_of: HashMap<String, usize> = HashMap::new();
    for (li, layer) in layers.iter().enumerate() {
        for id in layer {
            rank_of.insert(id.clone(), li);
        }
    }
    let mut row_labels: Vec<RowLabel> = Vec::new();
    let mut gap_labels: Vec<GapLabel> = Vec::new();
    let mut unranked: Vec<(String, String)> = Vec::new();
    for e in &layout.edges {
        let Some(label) = &e.label_node_id else {
            continue;
        };
        if !labels.contains_key(label.as_str()) {
            continue;
        }
        let rs = rank_of.get(&e.start).copied();
        let rt = rank_of.get(&e.end).copied();
        let (Some(rs), Some(rt)) = (rs, rt) else {
            unranked.push((
                label.clone(),
                if rs.is_none() {
                    e.end.clone()
                } else {
                    e.start.clone()
                },
            ));
            continue;
        };
        label_lane.insert(label.clone(), top_node.of(&e.end));
        if rs == rt {
            let column = |id: &str| {
                let l = top_node.of(id);
                columns
                    .iter()
                    .position(|c| *c == l)
                    .map_or(-1, |p| p as i64)
            };
            row_labels.push(RowLabel {
                label: label.clone(),
                rank: rt,
                lane: top_node.of(&e.end),
                before: e.start != e.end && column(&e.start) < column(&e.end),
            });
            continue;
        }
        let lo = rs.min(rt);
        let hi = rs.max(rt);
        gap_labels.push(GapLabel {
            label: label.clone(),
            start: e.start.clone(),
            end: e.end.clone(),
            gap: lo + (hi - lo - 1) / 2,
            crosses: top_node.of(&e.start) != top_node.of(&e.end),
        });
    }
    let top_lane_of = |id: &str| -> Option<String> {
        match label_lane.get(id) {
            Some(l) => l.clone(),
            None => top_node.of(id),
        }
    };
    let mut layer_heights: Vec<f64> = layers
        .iter()
        .map(|l| l.iter().fold(0.0, |m: f64, v| m.max(height(v))))
        .collect();
    for r in &row_labels {
        layer_heights[r.rank] = layer_heights[r.rank].max(height(&r.label));
    }
    let mut extra: Vec<f64> = vec![0.0; layers.len()];
    if horizontal {
        for i in 0..layers.len().saturating_sub(1) {
            let this_w = layers[i].iter().fold(0.0, |m: f64, v| m.max(width(v)));
            let next_w = layers[i + 1].iter().fold(0.0, |m: f64, v| m.max(width(v)));
            let normal = layer_heights[i] / 2.0 + layer_heights[i + 1] / 2.0;
            let required = (this_w + next_w) / 2.0;
            extra[i] = (required - normal - layer_gap).max(0.0);
        }
    }
    let stretch = if horizontal {
        flow_axis_stretch(layout.nodes.iter())
    } else {
        1.0
    };
    let mut need: Vec<f64> = vec![0.0; layers.len()];
    for l in &gap_labels {
        let extent = if horizontal {
            width(&l.label)
        } else {
            height(&l.label)
        };
        let n = (extent + 2.0 * EDGE_LABEL_CLEARANCE) / stretch;
        need[l.gap] = need[l.gap].max(n);
    }
    for (gap, n) in need.iter().enumerate() {
        extra[gap] += n;
    }
    let mut lane_width: HashMap<String, f64> = HashMap::new();
    for l in &lanes_used {
        lane_width.insert(l.clone(), 0.0);
    }
    if has_null {
        lane_width.insert("null".into(), 0.0);
    }
    for layer in layers {
        let mut per_lane: Vec<(String, Vec<String>)> = Vec::new();
        let mut nulls: Vec<String> = Vec::new();
        for id in layer {
            match top_lane_of(id) {
                None => nulls.push(id.clone()),
                Some(l) => match per_lane.iter_mut().find(|(k, _)| *k == l) {
                    Some((_, v)) => v.push(id.clone()),
                    None => per_lane.push((l, vec![id.clone()])),
                },
            }
        }
        for (l, ids) in &per_lane {
            let total = ids.iter().map(|id| width(id)).sum::<f64>()
                + node_gap * (ids.len().max(1) - 1) as f64;
            let cur = lane_width.get(l).copied().unwrap_or(0.0);
            lane_width.insert(l.clone(), cur.max(total));
        }
        if has_null && !nulls.is_empty() {
            let total = nulls.iter().map(|id| width(id)).sum::<f64>()
                + node_gap * (nulls.len().max(1) - 1) as f64;
            let cur = lane_width.get("null").copied().unwrap_or(0.0);
            lane_width.insert("null".into(), cur.max(total));
        }
    }
    let mut gap_groups: Vec<(String, Vec<usize>)> = Vec::new();
    for (i, l) in gap_labels.iter().enumerate() {
        let key = format!("{}:{}", l.gap, lane_key(&top_lane_of(&l.label)));
        match gap_groups.iter_mut().find(|(k, _)| *k == key) {
            Some((_, v)) => v.push(i),
            None => gap_groups.push((key, vec![i])),
        }
    }
    for (_, group) in &gap_groups {
        if let Some(l) = top_lane_of(&gap_labels[group[0]].label) {
            let mut span = 0.0;
            for (i, &k) in group.iter().enumerate() {
                span += width(&gap_labels[k].label) + if i > 0 { node_gap } else { 0.0 };
            }
            let cur = lane_width.get(&l).copied().unwrap_or(0.0);
            lane_width.insert(l, cur.max(span));
        }
    }
    let row_key = |r: usize, lane: &Option<String>, before: bool| {
        format!(
            "{}:{}:{}",
            r,
            lane_key(lane),
            if before { "before" } else { "after" }
        )
    };
    let mut row_spans: HashMap<String, f64> = HashMap::new();
    for r in &row_labels {
        let k = row_key(r.rank, &r.lane, r.before);
        let cur = row_spans.get(&k).copied().unwrap_or(0.0);
        row_spans.insert(k, cur + node_gap + width(&r.label));
    }
    for r in &row_labels {
        let mut nodes_width = 0.0;
        let mut i = 0;
        for id in layers[r.rank].iter().filter(|id| top_lane_of(id) == r.lane) {
            nodes_width += width(id) + if i > 0 { node_gap } else { 0.0 };
            i += 1;
        }
        let span = |before| {
            row_spans
                .get(&row_key(r.rank, &r.lane, before))
                .copied()
                .unwrap_or(0.0)
        };
        let side = span(true).max(span(false));
        let key = lane_key(&r.lane);
        let cur = lane_width.get(&key).copied().unwrap_or(0.0);
        lane_width.insert(key, cur.max(nodes_width + 2.0 * side));
    }
    let mut center_x: HashMap<Option<String>, f64> = HashMap::new();
    {
        let widths: Vec<f64> = columns
            .iter()
            .map(|l| lane_width.get(&lane_key(l)).copied().unwrap_or(0.0))
            .collect();
        let total = widths.iter().sum::<f64>() + lane_gap * (columns.len().max(1) - 1) as f64;
        let mut cursor = -total / 2.0;
        for (i, l) in columns.iter().enumerate() {
            let w = widths[i];
            center_x.insert(l.clone(), cursor + w / 2.0);
            cursor += w;
            if i < columns.len() - 1 {
                cursor += lane_gap;
            }
        }
    }
    let mut gap_center_y: Vec<f64> = vec![0.0; layers.len()];
    let mut y_offset = 0.0;
    for (li, layer) in layers.iter().enumerate() {
        let layer_h = layer_heights[li];
        let mut by_lane: Vec<(Option<String>, Vec<String>)> = Vec::new();
        for id in layer {
            let lane = top_lane_of(id);
            match by_lane.iter_mut().find(|(l, _)| *l == lane) {
                Some((_, v)) => v.push(id.clone()),
                None => by_lane.push((lane, vec![id.clone()])),
            }
        }
        for l in &columns {
            let Some((_, nodes)) = by_lane.iter().find(|(k, _)| k == l) else {
                continue;
            };
            if nodes.is_empty() {
                continue;
            }
            let cx = center_x[l];
            if nodes.len() == 1 {
                x.insert(nodes[0].clone(), cx);
                y.insert(nodes[0].clone(), y_offset + layer_h / 2.0);
            } else {
                let widths: Vec<f64> = nodes.iter().map(|id| width(id)).collect();
                let total = widths.iter().sum::<f64>() + node_gap * (nodes.len() - 1) as f64;
                let mut start = cx - total / 2.0;
                for (i, id) in nodes.iter().enumerate() {
                    let w = widths[i];
                    x.insert(id.clone(), start + w / 2.0);
                    y.insert(id.clone(), y_offset + layer_h / 2.0);
                    start += w + node_gap;
                }
            }
        }
        let gap_size = layer_gap + extra[li];
        gap_center_y[li] = y_offset + layer_h + gap_size / 2.0;
        y_offset += layer_h + gap_size;
    }
    let mut row_edge: HashMap<String, f64> = HashMap::new();
    for r in &row_labels {
        let key = row_key(r.rank, &r.lane, r.before);
        if !row_edge.contains_key(&key) {
            let edges: Vec<f64> = layers[r.rank]
                .iter()
                .filter(|id| top_lane_of(id) == r.lane)
                .map(|id| {
                    let xv = x.get(id).copied().unwrap_or(f64::NAN);
                    if r.before {
                        xv - width(id) / 2.0
                    } else {
                        xv + width(id) / 2.0
                    }
                })
                .collect();
            let v = if r.before {
                edges.iter().fold(f64::INFINITY, |a, &b| js_min(a, b))
            } else {
                edges.iter().fold(f64::NEG_INFINITY, |a, &b| js_max(a, b))
            };
            row_edge.insert(key.clone(), v);
        }
        let w = width(&r.label);
        let sign = if r.before { -1.0 } else { 1.0 };
        let at = row_edge[&key] + sign * (node_gap + w / 2.0);
        x.insert(r.label.clone(), at);
        let first = layers[r.rank]
            .iter()
            .find(|id| top_lane_of(id) == r.lane)
            .and_then(|id| y.get(id).copied())
            .unwrap_or(f64::NAN);
        y.insert(r.label.clone(), first);
        row_edge.insert(key, at + sign * (w / 2.0));
    }
    for (_, group) in &gap_groups {
        let wanted: Vec<f64> = group
            .iter()
            .map(|&k| {
                let l = &gap_labels[k];
                if l.crosses {
                    x.get(&l.end).copied().unwrap_or(f64::NAN)
                } else {
                    (x.get(&l.start).copied().unwrap_or(0.0)
                        + x.get(&l.end).copied().unwrap_or(0.0))
                        / 2.0
                }
            })
            .collect();
        let mut order: Vec<usize> = (0..group.len()).collect();
        js_sort(&mut order, |&a, &b| {
            let d = wanted[a] - wanted[b];
            if d != 0.0 && !d.is_nan() {
                num_ord(d)
            } else {
                a.cmp(&b)
            }
        });
        let mut placed = vec![0.0; group.len()];
        let mut right = f64::NEG_INFINITY;
        for &i in &order {
            let w = width(&gap_labels[group[i]].label);
            placed[i] = js_max(wanted[i], right + node_gap + w / 2.0);
            right = placed[i] + w / 2.0;
        }
        let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
        let shift = mean(&wanted) - mean(&placed);
        for (i, &k) in group.iter().enumerate() {
            let l = &gap_labels[k];
            x.insert(l.label.clone(), placed[i] + shift);
            y.insert(l.label.clone(), gap_center_y[l.gap]);
        }
    }
    for (label, near) in &unranked {
        let xv = x.get(near).copied().unwrap_or(0.0);
        let yv = y.get(near).copied().unwrap_or(0.0);
        x.insert(label.clone(), xv);
        y.insert(label.clone(), yv);
    }
    // Dummies sit halfway between the ends of their edge.
    let mut by_ref: Vec<(usize, Vec<&EdgeRef>)> = Vec::new();
    for e in &g.edges {
        match by_ref.iter_mut().find(|(r, _)| *r == e.r) {
            Some((_, v)) => v.push(e),
            None => by_ref.push((e.r, vec![e])),
        }
    }
    for (r, chain) in &by_ref {
        let re = &layout.edges[*r];
        let mid = js_round(
            (x.get(&re.start).copied().unwrap_or(0.0) + x.get(&re.end).copied().unwrap_or(0.0))
                / 2.0,
        );
        let mut involved: Vec<&String> = Vec::new();
        for e in chain {
            for v in [&e.src, &e.dst] {
                if !involved.contains(&v) {
                    involved.push(v);
                }
            }
        }
        for v in involved {
            if *v == re.start || *v == re.end {
                continue;
            }
            if g.by_id.get(v).is_some_and(|n| n.is_dummy) {
                x.insert(v.clone(), mid);
            }
        }
    }
    (x, y)
}

pub(super) fn js_round(v: f64) -> f64 {
    (v + 0.5).floor()
}

/// `Math.min` of two numbers (NaN wins).
pub(super) fn js_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.min(b)
    }
}

/// `Math.max` of two numbers (NaN wins).
pub(super) fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}

const TOP_LANE_TITLE_BAND_HEIGHT: f64 = 21.0;
const MIN_TOP_LANE_HORIZONTAL_PADDING: f64 = 20.0;

fn top_lane_pad(lane: &super::LNode) -> f64 {
    lane.padding
        .unwrap_or(MIN_TOP_LANE_HORIZONTAL_PADDING)
        .max(MIN_TOP_LANE_HORIZONTAL_PADDING)
}

fn assign_top_lane_title_rect(lane: &mut super::LNode) {
    let (Some(x), Some(y), Some(w), Some(h), Some(ct)) = (
        lane.x,
        lane.y,
        lane.width,
        lane.height,
        lane.swimlane_content_top,
    ) else {
        lane.group_title_rect = None;
        return;
    };
    if ![x, y, w, h, ct].iter().all(|v| v.is_finite()) || w <= 0.0 || h <= 0.0 {
        lane.group_title_rect = None;
        return;
    }
    let top = y - h / 2.0;
    let header_bottom = ct.min(y + h / 2.0);
    let title_h = TOP_LANE_TITLE_BAND_HEIGHT.min((header_bottom - top).max(0.0));
    let bottom = top + title_h;
    if bottom <= top {
        lane.group_title_rect = None;
        return;
    }
    lane.group_title_rect = Some(Bounds {
        left: x - w / 2.0,
        right: x + w / 2.0,
        top,
        bottom,
    });
}

#[allow(clippy::too_many_lines)]
fn write_back(
    layout: &mut Layout,
    layers: &[Vec<String>],
    x: &HashMap<String, f64>,
    y: &HashMap<String, f64>,
    g: &Graph,
) {
    let idx = layout.index();
    for (li, layer) in layers.iter().enumerate() {
        for (oi, id) in layer.iter().enumerate() {
            if !g.by_id.contains_key(id) || g.by_id[id].is_dummy {
                continue;
            }
            let Some(&i) = idx.get(id) else { continue };
            let node = &mut layout.nodes[i];
            node.x = Some(x.get(id).copied().unwrap_or(oi as f64 * layout.node_gap));
            node.y = Some(y.get(id).copied().unwrap_or(li as f64 * layout.layer_gap));
        }
    }
    for n in &mut layout.nodes {
        if n.is_edge_label {
            if let (Some(&xv), Some(&yv)) = (x.get(&n.id), y.get(&n.id)) {
                n.x = Some(xv);
                n.y = Some(yv);
            }
        }
    }
    // Groups, deepest first.
    let depth_of = |i: usize, nodes: &[super::LNode]| {
        let mut d = 0;
        let mut seen = HashSet::new();
        seen.insert(nodes[i].id.clone());
        let mut p = nodes[i].parent_id.clone();
        while let Some(pid) = p {
            if seen.contains(&pid) {
                break;
            }
            seen.insert(pid.clone());
            d += 1;
            p = idx.get(&pid).and_then(|&k| nodes[k].parent_id.clone());
        }
        d
    };
    let mut groups: Vec<(usize, usize)> = layout
        .nodes
        .iter()
        .enumerate()
        .filter(|(_, n)| n.is_group)
        .map(|(i, _)| (i, depth_of(i, &layout.nodes)))
        .collect();
    js_sort(&mut groups, |a, b| b.1.cmp(&a.1));
    let model = LaneModel::new(&layout.nodes);
    let mut bounds_by: HashMap<String, (f64, f64, f64, f64)> = HashMap::new();
    let mut top_level: Vec<usize> = Vec::new();
    for &(gi, _) in &groups {
        let gid = layout.nodes[gi].id.clone();
        if model.is_lane(&gid) {
            top_level.push(gi);
        }
        let (mut min_x, mut max_x, mut min_y, mut max_y) = (
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
        );
        for child in layout
            .nodes
            .iter()
            .filter(|n| n.parent_id.as_deref() == Some(gid.as_str()))
        {
            let cx = child.x.or_else(|| x.get(&child.id).copied());
            let cy = child.y.or_else(|| y.get(&child.id).copied());
            let cw = child.width.unwrap_or(0.0);
            let ch = child.height.unwrap_or(0.0);
            if let (Some(cx), Some(cy)) = (cx, cy) {
                if !child.is_edge_label {
                    min_x = js_min(min_x, cx - cw / 2.0);
                    max_x = js_max(max_x, cx + cw / 2.0);
                }
                min_y = js_min(min_y, cy - ch / 2.0);
                max_y = js_max(max_y, cy + ch / 2.0);
            }
        }
        let group = &mut layout.nodes[gi];
        if min_x == f64::INFINITY || min_y == f64::INFINITY {
            group.x = Some(group.x.unwrap_or(0.0));
            group.y = Some(group.y.unwrap_or(0.0));
            group.width = Some(group.width.unwrap_or(0.0));
            group.height = Some(group.height.unwrap_or(0.0));
        } else {
            let pad = group.padding.unwrap_or(20.0);
            let hpad = if group.parent_id.is_some() {
                pad
            } else {
                2.0 * top_lane_pad(group)
            };
            group.x = Some((min_x + max_x) / 2.0);
            group.y = Some((min_y + max_y) / 2.0);
            group.width = Some((max_x - min_x).max(0.0) + hpad);
            group.height = Some((max_y - min_y).max(0.0) + pad);
            bounds_by.insert(gid, (min_x, max_x, min_y, max_y));
        }
    }
    if top_level.is_empty() || bounds_by.is_empty() {
        return;
    }
    let (mut gmin, mut gmax) = (f64::INFINITY, f64::NEG_INFINITY);
    let mut max_pad: f64 = 0.0;
    for &li in &top_level {
        let lane = &layout.nodes[li];
        let pad = lane.padding.unwrap_or(20.0);
        if pad > max_pad {
            max_pad = pad;
        }
        if let Some(b) = bounds_by.get(&lane.id) {
            gmin = js_min(gmin, b.2);
            gmax = js_max(gmax, b.3);
        }
    }
    if gmin == f64::INFINITY || gmax == f64::NEG_INFINITY {
        return;
    }
    let content_h = (gmax - gmin).max(0.0);
    let vmargin = max_pad.max(36.0);
    let lane_h = content_h + 2.0 * vmargin;
    let center_y = (gmin + gmax) / 2.0;
    for &li in &top_level {
        let lane = &mut layout.nodes[li];
        lane.y = Some(center_y);
        lane.height = Some(lane_h);
        lane.swimlane_content_top = Some(gmin);
    }
    let mut sorted = top_level.clone();
    js_sort(&mut sorted, |&a, &b| {
        num_ord(layout.nodes[a].x.unwrap_or(0.0) - layout.nodes[b].x.unwrap_or(0.0))
    });
    let mut ids: Vec<String> = Vec::new();
    let mut centers: Vec<f64> = Vec::new();
    let mut base: Vec<f64> = Vec::new();
    for &li in &sorted {
        let lane = &layout.nodes[li];
        let Some(b) = bounds_by.get(&lane.id) else {
            continue;
        };
        ids.push(lane.id.clone());
        centers.push((b.0 + b.1) / 2.0);
        base.push((b.1 - b.0).max(0.0) + 2.0 * top_lane_pad(lane));
    }
    let count = ids.len();
    if count == 0 {
        return;
    }
    let mut widths: HashMap<String, f64> = HashMap::new();
    if count == 1 {
        widths.insert(ids[0].clone(), base[0]);
    } else {
        let d: Vec<f64> = (0..count - 1)
            .map(|i| centers[i + 1] - centers[i])
            .collect();
        let mut u = vec![0.0; count];
        for i in 0..count - 1 {
            u[i + 1] = 2.0 * d[i] - u[i];
        }
        let mut lower: f64 = 0.0;
        let mut upper = f64::INFINITY;
        for i in 0..count {
            if i % 2 == 0 {
                lower = lower.max(base[i] - u[i]);
            } else {
                upper = upper.min(u[i] - base[i]);
            }
        }
        let xx = if lower <= upper {
            (lower + upper) / 2.0
        } else {
            lower
        };
        for i in 0..count {
            let w = u[i] + if i % 2 == 0 { xx } else { -xx };
            widths.insert(ids[i].clone(), base[i].max(w));
        }
    }
    for &li in &top_level {
        let lane = &mut layout.nodes[li];
        if let Some(&w) = widths.get(&lane.id) {
            lane.width = Some(w);
        }
        assign_top_lane_title_rect(lane);
    }
}

/// `sugiyamaLayout` followed by `writeBackToLayoutData`.
pub(super) fn layout(layout: &mut Layout) {
    let g = to_graph_view(layout);
    let model = LaneModel::new(&layout.nodes);
    let g0 = normalize(&g);
    let acyclic = remove_cycles(&g0);
    let lr = layout.direction == "LR";
    let mut layering = if layout.ignore_cross_lane_edges {
        assign_layers_lane_aware_compact(&acyclic, &model, lr)
    } else {
        assign_layers_gravity(&acyclic, &model)
    };
    let gd = make_proper_layering(&mut layering, &acyclic);
    let top = TopLane::new(&gd, &model);
    let source_order = top_lane_order(layout, &model);
    let lane_order = if layout.automatic_lane_ordering {
        lane_ordering::optimize_top_lane_order(layout, &g0, &model, source_order)
    } else {
        source_order
    };
    let ordered = order_layers(&layering.layers, &gd, &top, &lane_order);
    let (x, y) = assign_coordinates(&ordered, &gd, layout, &model, &lane_order);
    write_back(layout, &ordered, &x, &y, &g);
}

/// `laneOrdering.ts`: `optimizeTopLaneOrder`, the lane order that keeps
/// linked lanes close, from a greedy pass over the source order and over
/// seeded shuffles of it.
mod lane_ordering {
    use super::{Graph, LaneModel, Layout};
    use std::collections::HashMap;

    const RESTARTS: u32 = 8;

    fn hash_string(input: &str) -> u32 {
        let mut hash: u32 = 2_166_136_261;
        for unit in input.encode_utf16() {
            hash ^= u32::from(unit);
            hash = hash.wrapping_mul(16_777_619);
        }
        hash
    }

    fn mulberry32(seed: u32) -> impl FnMut() -> f64 {
        let mut state = seed;
        move || {
            state = state.wrapping_add(0x6d2b_79f5);
            let mut t = state;
            t = (t ^ (t >> 15)).wrapping_mul(t | 1);
            t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
            f64::from(t ^ (t >> 14)) / 4_294_967_296.0
        }
    }

    fn shuffle(order: &[String], seed: u32) -> Vec<String> {
        let mut out = order.to_vec();
        let mut random = mulberry32(seed);
        for i in (1..out.len()).rev() {
            let j = (random() * (i + 1) as f64).floor() as usize;
            out.swap(i, j);
        }
        out
    }

    struct Weighted {
        a: String,
        b: String,
        weight: u32,
    }

    fn cost(order: &[String], weights: &[Weighted]) -> u64 {
        let position: HashMap<&str, usize> = order
            .iter()
            .enumerate()
            .map(|(i, l)| (l.as_str(), i))
            .collect();
        weights
            .iter()
            .filter_map(|w| {
                let (a, b) = (position.get(w.a.as_str())?, position.get(w.b.as_str())?);
                Some(u64::from(w.weight) * a.abs_diff(*b) as u64)
            })
            .sum()
    }

    fn source_distance(order: &[String], source: &HashMap<&str, usize>) -> usize {
        order
            .iter()
            .enumerate()
            .map(|(i, l)| i.abs_diff(source.get(l.as_str()).copied().unwrap_or(i)))
            .sum()
    }

    fn greedy(start: Vec<String>, weights: &[Weighted]) -> (Vec<String>, u64) {
        let mut order = start;
        let mut c = cost(&order, weights);
        let mut changed = true;
        let mut sweeps = 0;
        let max_sweeps = order.len().max(1);
        while changed && sweeps < max_sweeps {
            changed = false;
            sweeps += 1;
            for i in 0..order.len().saturating_sub(1) {
                order.swap(i, i + 1);
                let next = cost(&order, weights);
                if next < c {
                    c = next;
                    changed = true;
                } else {
                    order.swap(i, i + 1);
                }
            }
        }
        (order, c)
    }

    pub(in super::super) fn optimize_top_lane_order(
        layout: &Layout,
        g: &Graph,
        model: &LaneModel,
        source_order: Vec<String>,
    ) -> Vec<String> {
        if source_order.len() < 2 {
            return source_order;
        }
        let source: HashMap<&str, usize> = source_order
            .iter()
            .enumerate()
            .map(|(i, l)| (l.as_str(), i))
            .collect();
        let top_lane = |id: &str| {
            if g.nodes.iter().any(|n| n == id) {
                model.lane_id_of(id)
            } else {
                None
            }
        };
        // `buildWeightedLaneEdges`, in the order pairs first appear.
        let mut weights: Vec<Weighted> = Vec::new();
        for e in &layout.edges {
            if e.is_layout_only || e.start.is_empty() || e.end.is_empty() {
                continue;
            }
            if !g.by_id.contains_key(&e.start) || !g.by_id.contains_key(&e.end) {
                continue;
            }
            let (Some(la), Some(lb)) = (top_lane(&e.start), top_lane(&e.end)) else {
                continue;
            };
            if la == lb {
                continue;
            }
            let (Some(&ia), Some(&ib)) = (source.get(la.as_str()), source.get(lb.as_str())) else {
                continue;
            };
            let (a, b) = if ia <= ib { (la, lb) } else { (lb, la) };
            match weights.iter_mut().find(|w| w.a == a && w.b == b) {
                Some(w) => w.weight += 1,
                None => weights.push(Weighted { a, b, weight: 1 }),
            }
        }
        if weights.is_empty() {
            return source_order;
        }
        let (order, c) = greedy(source_order.clone(), &weights);
        let mut best = (source_distance(&order, &source), order, c);
        // `seedForRestart`'s signature: the pairs sorted with `localeCompare`.
        let mut sorted: Vec<&Weighted> = weights.iter().collect();
        super::super::js_sort(&mut sorted, |x, y| {
            if x.a == y.a {
                super::super::locale_cmp(&x.b, &y.b)
            } else {
                super::super::locale_cmp(&x.a, &y.a)
            }
        });
        let signature: Vec<String> = sorted
            .iter()
            .map(|w| format!("{}:{}:{}", w.a, w.b, w.weight))
            .collect();
        let prefix = format!("{}#{}#", source_order.join("|"), signature.join("|"));
        for i in 0..RESTARTS {
            let seed = hash_string(&format!("{prefix}{i}"));
            let (order, c) = greedy(shuffle(&source_order, seed), &weights);
            let d = source_distance(&order, &source);
            if c < best.2 || (c == best.2 && d < best.0) {
                best = (d, order, c);
            }
        }
        best.1
    }
}
