//! dagre's `order`: layer sweeps with barycenters, subgraph constraints
//! and crossing counts.

use std::collections::{HashMap, HashSet};

use super::graph::Graph;
use super::jsmap::{Id, JsMap};
use super::layout::{build_layer_matrix, max_rank, LGraph, L};
use super::{sort_by_num, v8_sort};

#[derive(Clone, Debug)]
enum LgNode {
    /// A node of the layout graph, sharing its label.
    Main,
    /// A subgraph spanning the layer: its border nodes there.
    Sub { bl: Option<Id>, br: Option<Id> },
}

struct LayerGraph {
    g: Graph<LgNode, f64>,
    root: Id,
}

#[derive(Clone, Copy)]
enum Rel {
    In,
    Out,
}

fn truthy(x: f64) -> bool {
    x != 0.0 && !x.is_nan()
}

pub(crate) fn order(l: &mut L) {
    let max = max_rank(&l.g).unwrap_or(f64::NAN);
    let mut down = Vec::new();
    let mut r = 1.0;
    while r < max + 1.0 {
        down.push(build_layer_graph(l, r, Rel::In));
        r += 1.0;
    }
    let mut up = Vec::new();
    let mut r = max - 1.0;
    while r > -1.0 {
        up.push(build_layer_graph(l, r, Rel::Out));
        r -= 1.0;
    }
    let layering = init_order(&l.g);
    assign_order(&mut l.g, &layering);
    let mut best_cc = f64::INFINITY;
    let mut best: Option<Vec<Vec<Id>>> = None;
    let mut i = 0;
    let mut last_best = 0;
    while last_best < 4 {
        let lgs = if i % 2 == 1 { &down } else { &up };
        sweep_layer_graphs(&mut l.g, lgs, i % 4 >= 2);
        let layering = build_layer_matrix(&l.g, |n| n);
        let cc = cross_count(&l.g, &layering);
        if cc < best_cc {
            last_best = 0;
            best = Some(layering);
            best_cc = cc;
        }
        i += 1;
        last_best += 1;
    }
    if let Some(best) = best {
        assign_order(&mut l.g, &best);
    }
}

fn assign_order(g: &mut LGraph, layering: &[Vec<Id>]) {
    for layer in layering {
        for (i, v) in layer.iter().enumerate() {
            g.n_mut(v).order = Some(i as f64);
        }
    }
}

fn build_layer_graph(l: &mut L, rank: f64, rel: Rel) -> LayerGraph {
    let root = loop {
        let v = l.unique_id("_root");
        if !l.g.has_node(&v) {
            break v;
        }
    };
    let mut res: Graph<LgNode, f64> = Graph::new(true, false, true, |_| LgNode::Main, || f64::NAN);
    for v in l.g.nodes() {
        let node = l.g.n(&v);
        let in_rank = node.rank == Some(rank)
            || (node.min_rank.is_some_and(|m| m <= rank)
                && node.max_rank.is_some_and(|m| rank <= m));
        if !in_rank {
            continue;
        }
        res.ensure_node(&v);
        let parent = l.g.parent(&v);
        res.set_parent(&v, Some(parent.as_ref().unwrap_or(&root)));
        let edges = match rel {
            Rel::In => l.g.in_edges(&v, None),
            Rel::Out => l.g.out_edges(&v, None),
        };
        for e in edges {
            let u = if e.v == v { &e.w } else { &e.v };
            let prev = res.edge_vw(u, &v, None).copied().unwrap_or(0.0);
            res.set_edge(u, &v, None, Some(l.g.e(&e).weight + prev));
        }
        if node.min_rank.is_some() {
            let at = |a: &Option<Vec<Option<Id>>>| {
                a.as_ref()
                    .and_then(|a| a.get(rank as usize).cloned().flatten())
            };
            let label = LgNode::Sub {
                bl: at(&node.border_left),
                br: at(&node.border_right),
            };
            res.set_node(&v, label);
        }
    }
    LayerGraph { g: res, root }
}

fn init_order(g: &LGraph) -> Vec<Vec<Id>> {
    let mut simple: Vec<Id> = g
        .nodes()
        .into_iter()
        .filter(|v| g.child_count(v) == 0)
        .collect();
    let max = super::lmax(simple.iter().map(|v| g.n(v).rank)).unwrap_or(-1.0);
    let mut layers: Vec<Vec<Id>> = vec![Vec::new(); (max + 1.0).max(0.0) as usize];
    sort_by_num(&mut simple, |v| g.n(v).rank.unwrap_or(f64::NAN));
    let mut visited: HashSet<Id> = HashSet::new();
    for start in simple {
        // A depth-first walk over successors, in preorder.
        let mut stack: Vec<(Id, Vec<Id>, usize)> = Vec::new();
        if visited.insert(start.clone()) {
            push_layer(g, &mut layers, &start);
            let s = g.successors(&start);
            stack.push((start, s, 0));
        }
        while let Some(top) = stack.last_mut() {
            if top.2 >= top.1.len() {
                stack.pop();
                continue;
            }
            let w = top.1[top.2].clone();
            top.2 += 1;
            if visited.insert(w.clone()) {
                push_layer(g, &mut layers, &w);
                let s = g.successors(&w);
                stack.push((w, s, 0));
            }
        }
    }
    layers
}

fn push_layer(g: &LGraph, layers: &mut Vec<Vec<Id>>, v: &Id) {
    let r = g.n(v).rank.unwrap_or(f64::NAN);
    if r >= 0.0 && r.fract() == 0.0 {
        let r = r as usize;
        if layers.len() <= r {
            layers.resize(r + 1, Vec::new());
        }
        layers[r].push(v.clone());
    }
}

fn sweep_layer_graphs(g: &mut LGraph, lgs: &[LayerGraph], bias_right: bool) {
    let mut cg: Graph<(), ()> = Graph::new(true, false, false, |_| (), || ());
    for lg in lgs {
        let sorted = sort_subgraph(&lg.g, g, &lg.root, &mut cg, bias_right);
        for (i, v) in sorted.vs.iter().enumerate() {
            if let Some(LgNode::Main) = lg.g.node(v) {
                if let Some(n) = g.node_mut(v) {
                    n.order = Some(i as f64);
                }
            }
        }
        add_subgraph_constraints(&lg.g, &mut cg, &sorted.vs);
    }
}

#[derive(Clone, Debug)]
struct SortResult {
    vs: Vec<Id>,
    barycenter: Option<f64>,
    weight: Option<f64>,
}

#[derive(Clone, Debug)]
struct Bary {
    v: Id,
    barycenter: Option<f64>,
    weight: Option<f64>,
}

fn order_of(lg: &Graph<LgNode, f64>, g: &LGraph, v: &str) -> f64 {
    match lg.node(v) {
        Some(LgNode::Main) => g.node(v).and_then(|n| n.order).unwrap_or(f64::NAN),
        _ => f64::NAN,
    }
}

fn sort_subgraph(
    lg: &Graph<LgNode, f64>,
    g: &LGraph,
    v: &Id,
    cg: &mut Graph<(), ()>,
    bias_right: bool,
) -> SortResult {
    let mut movable = lg.children(Some(v));
    let (bl, br) = match lg.node(v) {
        Some(LgNode::Sub { bl, br }) => (bl.clone(), br.clone()),
        _ => (None, None),
    };
    if bl.is_some() {
        movable.retain(|w| Some(w) != bl.as_ref() && Some(w) != br.as_ref());
    }
    let mut barycenters = barycenter(lg, g, &movable);
    let mut subgraphs: HashMap<Id, SortResult> = HashMap::new();
    for entry in barycenters.iter_mut() {
        if lg.child_count(&entry.v) > 0 {
            let r = sort_subgraph(lg, g, &entry.v, cg, bias_right);
            if let Some(ob) = r.barycenter {
                let ow = r.weight.unwrap_or(f64::NAN);
                match entry.barycenter {
                    Some(tb) => {
                        let tw = entry.weight.unwrap_or(f64::NAN);
                        entry.barycenter = Some((tb * tw + ob * ow) / (tw + ow));
                        entry.weight = Some(tw + ow);
                    }
                    None => {
                        entry.barycenter = Some(ob);
                        entry.weight = r.weight;
                    }
                }
            }
            subgraphs.insert(entry.v.clone(), r);
        }
    }
    let mut entries = resolve_conflicts(&barycenters, cg);
    for entry in entries.iter_mut() {
        entry.vs = entry
            .vs
            .iter()
            .flat_map(|v| match subgraphs.get(v) {
                Some(r) => r.vs.clone(),
                None => vec![v.clone()],
            })
            .collect();
    }
    let mut result = sort(entries, bias_right);
    if let Some(bl) = bl {
        let mut vs = vec![bl.clone()];
        vs.append(&mut result.vs);
        vs.extend(br.clone());
        result.vs = vs;
        if let Some(blp) = lg.first_predecessor(&bl) {
            let bl_order = order_of(lg, g, &blp);
            let br_order = br
                .as_ref()
                .and_then(|br| lg.first_predecessor(br))
                .map_or(f64::NAN, |p| order_of(lg, g, &p));
            if result.barycenter.is_none() {
                result.barycenter = Some(0.0);
                result.weight = Some(0.0);
            }
            let (b, w) = (
                result.barycenter.unwrap(),
                result.weight.unwrap_or(f64::NAN),
            );
            result.barycenter = Some((b * w + bl_order + br_order) / (w + 2.0));
            result.weight = Some(w + 2.0);
        }
    }
    result
}

fn barycenter(lg: &Graph<LgNode, f64>, g: &LGraph, movable: &[Id]) -> Vec<Bary> {
    movable
        .iter()
        .map(|v| {
            let in_v = lg.in_edges(v, None);
            if in_v.is_empty() {
                return Bary {
                    v: v.clone(),
                    barycenter: None,
                    weight: None,
                };
            }
            let (mut sum, mut weight) = (0.0, 0.0);
            for e in &in_v {
                let w = *lg.e(e);
                sum += w * order_of(lg, g, &e.v);
                weight += w;
            }
            Bary {
                v: v.clone(),
                barycenter: Some(sum / weight),
                weight: Some(weight),
            }
        })
        .collect()
}

#[derive(Clone, Debug)]
struct Entry {
    vs: Vec<Id>,
    i: f64,
    barycenter: Option<f64>,
    weight: Option<f64>,
}

fn resolve_conflicts(entries: &[Bary], cg: &Graph<(), ()>) -> Vec<Entry> {
    struct C {
        indegree: i64,
        in_: Vec<usize>,
        out: Vec<usize>,
        e: Entry,
        merged: bool,
    }
    let mut arena: Vec<C> = Vec::new();
    let mut mapped: JsMap<usize> = JsMap::new();
    for (i, entry) in entries.iter().enumerate() {
        let c = C {
            indegree: 0,
            in_: Vec::new(),
            out: Vec::new(),
            e: Entry {
                vs: vec![entry.v.clone()],
                i: i as f64,
                barycenter: entry.barycenter,
                weight: entry.barycenter.and(entry.weight),
            },
            merged: false,
        };
        if let Some(&k) = mapped.get(&entry.v) {
            arena[k] = c;
        } else {
            mapped.insert(entry.v.clone(), arena.len());
            arena.push(c);
        }
    }
    for (e, _) in cg.edge_iter() {
        if let (Some(&v), Some(&w)) = (mapped.get(&e.v), mapped.get(&e.w)) {
            arena[w].indegree += 1;
            arena[v].out.push(w);
        }
    }
    let mut source_set: Vec<usize> = mapped
        .values()
        .copied()
        .filter(|&k| arena[k].indegree == 0)
        .collect();
    let mut order = Vec::new();
    while let Some(ei) = source_set.pop() {
        order.push(ei);
        arena[ei].in_.reverse();
        for ui in arena[ei].in_.clone() {
            if arena[ui].merged {
                continue;
            }
            let (ub, vb) = (arena[ui].e.barycenter, arena[ei].e.barycenter);
            let merge = match (ub, vb) {
                (Some(u), Some(v)) => u >= v,
                _ => true,
            };
            if merge {
                // mergeEntries(target = ei, source = ui)
                let (mut sum, mut weight) = (0.0, 0.0);
                let t = &arena[ei].e;
                if let Some(tw) = t.weight.filter(|&w| truthy(w)) {
                    sum += t.barycenter.unwrap_or(f64::NAN) * tw;
                    weight += tw;
                }
                let s = &arena[ui].e;
                if let Some(sw) = s.weight.filter(|&w| truthy(w)) {
                    sum += s.barycenter.unwrap_or(f64::NAN) * sw;
                    weight += sw;
                }
                let mut vs = arena[ui].e.vs.clone();
                vs.extend(arena[ei].e.vs.iter().cloned());
                let si = arena[ui].e.i;
                let t = &mut arena[ei].e;
                t.vs = vs;
                t.barycenter = Some(sum / weight);
                t.weight = Some(weight);
                t.i = super::jmin(si, t.i);
                arena[ui].merged = true;
            }
        }
        for wi in arena[ei].out.clone() {
            arena[wi].in_.push(ei);
            arena[wi].indegree -= 1;
            if arena[wi].indegree == 0 {
                source_set.push(wi);
            }
        }
    }
    order
        .into_iter()
        .filter(|&k| !arena[k].merged)
        .map(|k| arena[k].e.clone())
        .collect()
}

fn sort(entries: Vec<Entry>, bias_right: bool) -> SortResult {
    let (mut sortable, mut unsortable): (Vec<Entry>, Vec<Entry>) =
        entries.into_iter().partition(|e| e.barycenter.is_some());
    sort_by_num(&mut unsortable, |e| -e.i);
    v8_sort(&mut sortable, |v, w| {
        let (a, b) = (v.barycenter.unwrap(), w.barycenter.unwrap());
        if a < b {
            -1.0
        } else if a > b {
            1.0
        } else if bias_right {
            w.i - v.i
        } else {
            v.i - w.i
        }
    });
    let mut vs: Vec<Id> = Vec::new();
    let (mut sum, mut weight) = (0.0, 0.0);
    let mut index = 0.0;
    let consume = |vs: &mut Vec<Id>, unsortable: &mut Vec<Entry>, mut index: f64| {
        while let Some(last) = unsortable.last() {
            if last.i > index {
                break;
            }
            let last = unsortable.pop().unwrap();
            vs.extend(last.vs);
            index += 1.0;
        }
        index
    };
    index = consume(&mut vs, &mut unsortable, index);
    for entry in sortable {
        index += entry.vs.len() as f64;
        let b = entry.barycenter.unwrap();
        let w = entry.weight.unwrap_or(f64::NAN);
        vs.extend(entry.vs);
        sum += b * w;
        weight += w;
        index = consume(&mut vs, &mut unsortable, index);
    }
    let mut result = SortResult {
        vs,
        barycenter: None,
        weight: None,
    };
    if truthy(weight) {
        result.barycenter = Some(sum / weight);
        result.weight = Some(weight);
    }
    result
}

fn add_subgraph_constraints(lg: &Graph<LgNode, f64>, cg: &mut Graph<(), ()>, vs: &[Id]) {
    let mut prev: HashMap<Id, Id> = HashMap::new();
    let mut root_prev: Option<Id> = None;
    'outer: for v in vs {
        let mut child = lg.parent(v);
        while let Some(c) = child {
            let parent = lg.parent(&c);
            let prev_child = match &parent {
                Some(p) => prev.insert(p.clone(), c.clone()),
                None => root_prev.replace(c.clone()),
            };
            if let Some(pc) = prev_child {
                if pc != c {
                    cg.set_edge(&pc, &c, None, None);
                    continue 'outer;
                }
            }
            child = parent;
        }
    }
}

fn cross_count(g: &LGraph, layering: &[Vec<Id>]) -> f64 {
    let mut cc = 0.0;
    for i in 1..layering.len() {
        cc += two_layer_cross_count(g, &layering[i - 1], &layering[i]);
    }
    cc
}

fn two_layer_cross_count(g: &LGraph, north: &[Id], south: &[Id]) -> f64 {
    let south_pos: HashMap<&Id, usize> = south.iter().enumerate().map(|(i, v)| (v, i)).collect();
    let mut entries: Vec<(f64, f64)> = Vec::new();
    for v in north {
        let mut es: Vec<(f64, f64)> = g
            .out_edges(v, None)
            .iter()
            .map(|e| {
                (
                    south_pos.get(&e.w).map_or(f64::NAN, |&p| p as f64),
                    g.e(e).weight,
                )
            })
            .collect();
        sort_by_num(&mut es, |e| e.0);
        entries.extend(es);
    }
    let mut first = 1usize;
    while first < south.len() {
        first <<= 1;
    }
    let size = 2 * first - 1;
    first -= 1;
    let mut tree = vec![0.0f64; size];
    let mut cc = 0.0;
    for (pos, w) in entries {
        if pos.is_nan() {
            continue;
        }
        let mut index = pos as usize + first;
        tree[index] += w;
        let mut sum = 0.0;
        while index > 0 {
            if index % 2 == 1 {
                sum += tree[index + 1];
            }
            index = (index - 1) >> 1;
            tree[index] += w;
        }
        cc += w * sum;
    }
    cc
}
