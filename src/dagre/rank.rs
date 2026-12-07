//! dagre's ranking: longest path, feasible tree and network simplex.

use std::collections::{HashMap, HashSet};

use super::graph::{EdgeObj, Graph};
use super::jsmap::Id;
use super::layout::L;
use super::{jmax, lmin, lmin_by};

#[derive(Clone, Copy, Debug)]
pub(crate) struct Wm {
    pub weight: f64,
    pub minlen: f64,
}

type RGraph = Graph<(), Wm>;
type Ranks = HashMap<Id, f64>;

#[derive(Clone, Debug, Default)]
struct TNode {
    low: f64,
    lim: f64,
    parent: Option<Id>,
}

#[derive(Clone, Debug, Default)]
struct TEdge {
    cutvalue: Option<f64>,
}

type Tree = Graph<TNode, TEdge>;

fn no_wm() -> Wm {
    Wm {
        weight: f64::NAN,
        minlen: f64::NAN,
    }
}

/// `rank(util.asNonCompoundGraph(g))`.
pub(crate) fn rank(l: &mut L) {
    let mut g: RGraph = Graph::new(true, l.g.is_multigraph(), false, |_| (), no_wm);
    for v in l.g.nodes() {
        if !l.is_compound_node(&v) {
            g.set_node(&v, ());
        }
    }
    let edges: Vec<(EdgeObj, Wm)> =
        l.g.edge_iter()
            .map(|(e, lab)| {
                (
                    e.clone(),
                    Wm {
                        weight: lab.weight,
                        minlen: lab.minlen,
                    },
                )
            })
            .collect();
    for (e, wm) in edges {
        g.set_edge_obj(&e, Some(wm));
    }
    let mut ranks: Ranks = HashMap::new();
    for v in g.nodes() {
        if let Some(r) = l.g.node(&v).and_then(|n| n.rank) {
            ranks.insert(v, r);
        }
    }
    match l.gl.ranker.as_deref() {
        Some("tight-tree") => {
            longest_path(&g, &mut ranks);
            feasible_tree(&g, &mut ranks);
        }
        Some("longest-path") => longest_path(&g, &mut ranks),
        _ => network_simplex(&g, &mut ranks),
    }
    for v in g.nodes() {
        if let Some(n) = l.g.node_mut(&v) {
            n.rank = ranks.get(&v).copied();
        }
    }
}

fn longest_path(g: &RGraph, ranks: &mut Ranks) {
    fn dfs(g: &RGraph, v: &Id, visited: &mut HashSet<Id>, ranks: &mut Ranks) -> f64 {
        if visited.contains(v) {
            return ranks.get(v).copied().unwrap_or(f64::NAN);
        }
        visited.insert(v.clone());
        let vals: Vec<Option<f64>> = g
            .out_edges(v, None)
            .iter()
            .map(|e| Some(dfs(g, &e.w, visited, ranks) - g.e(e).minlen))
            .collect();
        let mut rank = lmin(vals).unwrap_or(0.0);
        if rank == f64::INFINITY {
            rank = 0.0;
        }
        ranks.insert(v.clone(), rank);
        rank
    }
    let mut visited = HashSet::new();
    for v in g.sources() {
        dfs(g, &v, &mut visited, ranks);
    }
}

fn rank_of(ranks: &Ranks, v: &str) -> f64 {
    ranks.get(v).copied().unwrap_or(f64::NAN)
}

fn slack(g: &RGraph, ranks: &Ranks, e: &EdgeObj) -> f64 {
    rank_of(ranks, &e.w) - rank_of(ranks, &e.v) - g.e(e).minlen
}

fn feasible_tree(g: &RGraph, ranks: &mut Ranks) -> Tree {
    let mut t: Tree = Graph::new(false, false, false, |_| TNode::default(), TEdge::default);
    let start = g
        .nodes()
        .into_iter()
        .next()
        .unwrap_or_else(|| Id::from("undefined"));
    let size = g.node_count();
    t.set_node(&start, TNode::default());
    while tight_tree(&mut t, g, ranks) < size {
        let Some(edge) = find_min_slack_edge(&t, g, ranks) else {
            break;
        };
        let s = slack(g, ranks, &edge);
        let delta = if t.has_node(&edge.v) { s } else { -s };
        for v in t.nodes() {
            if let Some(r) = ranks.get_mut(&v) {
                *r += delta;
            } else {
                ranks.insert(v, f64::NAN);
            }
        }
    }
    t
}

fn tight_tree(t: &mut Tree, g: &RGraph, ranks: &Ranks) -> usize {
    fn dfs(t: &mut Tree, g: &RGraph, ranks: &Ranks, v: &Id) {
        for e in g.node_edges(v) {
            let w = if *v == e.v { e.w.clone() } else { e.v.clone() };
            let s = slack(g, ranks, &e);
            if !t.has_node(&w) && (s == 0.0 || s.is_nan()) {
                t.set_node(&w, TNode::default());
                t.set_edge(v, &w, None, Some(TEdge::default()));
                dfs(t, g, ranks, &w);
            }
        }
    }
    for v in t.nodes() {
        dfs(t, g, ranks, &v);
    }
    t.node_count()
}

fn find_min_slack_edge(t: &Tree, g: &RGraph, ranks: &Ranks) -> Option<EdgeObj> {
    lmin_by(g.edges(), |e| {
        (t.has_node(&e.v) != t.has_node(&e.w)).then(|| slack(g, ranks, e))
    })
}

fn simplify(g: &RGraph) -> RGraph {
    let mut s: RGraph = Graph::new(true, false, false, |_| (), no_wm);
    for v in g.nodes() {
        s.set_node(&v, ());
    }
    for (e, label) in g.edge_iter() {
        let prev = s.edge_vw(&e.v, &e.w, None).copied().unwrap_or(Wm {
            weight: 0.0,
            minlen: 1.0,
        });
        s.set_edge(
            &e.v,
            &e.w,
            None,
            Some(Wm {
                weight: prev.weight + label.weight,
                minlen: jmax(prev.minlen, label.minlen),
            }),
        );
    }
    s
}

fn network_simplex(g: &RGraph, ranks: &mut Ranks) {
    let g = simplify(g);
    longest_path(&g, ranks);
    let mut t = feasible_tree(&g, ranks);
    init_low_lim_values(&mut t);
    init_cut_values(&mut t, &g);
    while let Some(e) = leave_edge(&t) {
        let Some(f) = enter_edge(&t, &g, ranks, &e) else {
            break;
        };
        t.remove_edge_vw(&e.v, &e.w, None);
        t.set_edge(&f.v, &f.w, None, Some(TEdge::default()));
        init_low_lim_values(&mut t);
        init_cut_values(&mut t, &g);
        update_ranks(&t, &g, ranks);
    }
}

fn dfs_order(t: &Tree, roots: &[Id], post: bool) -> Vec<Id> {
    fn go(t: &Tree, v: &Id, post: bool, visited: &mut HashSet<Id>, acc: &mut Vec<Id>) {
        if !visited.insert(v.clone()) {
            return;
        }
        if !post {
            acc.push(v.clone());
        }
        for w in t.neighbors(v) {
            go(t, &w, post, visited, acc);
        }
        if post {
            acc.push(v.clone());
        }
    }
    let mut visited = HashSet::new();
    let mut acc = Vec::new();
    for v in roots {
        go(t, v, post, &mut visited, &mut acc);
    }
    acc
}

fn init_cut_values(t: &mut Tree, g: &RGraph) {
    let mut vs = dfs_order(t, &t.nodes(), true);
    vs.pop();
    for v in vs {
        let parent = t.n(&v).parent.clone().unwrap();
        let cut = calc_cut_value(t, g, &v);
        t.edge_vw_mut(&v, &parent, None).unwrap().cutvalue = Some(cut);
    }
}

fn calc_cut_value(t: &Tree, g: &RGraph, child: &Id) -> f64 {
    let parent = t.n(child).parent.clone().unwrap();
    let mut child_is_tail = true;
    let graph_edge = match g.edge_vw(child, &parent, None) {
        Some(e) => e,
        None => {
            child_is_tail = false;
            g.edge_vw(&parent, child, None).unwrap()
        }
    };
    let mut cut = graph_edge.weight;
    for e in g.node_edges(child) {
        let is_out = e.v == *child;
        let other = if is_out { &e.w } else { &e.v };
        if *other != parent {
            let points_to_head = is_out == child_is_tail;
            let ow = g.e(&e).weight;
            cut += if points_to_head { ow } else { -ow };
            if t.has_edge(child, other, None) {
                let ocv = t
                    .edge_vw(child, other, None)
                    .and_then(|x| x.cutvalue)
                    .unwrap_or(f64::NAN);
                cut += if points_to_head { -ocv } else { ocv };
            }
        }
    }
    cut
}

fn init_low_lim_values(t: &mut Tree) {
    fn dfs(
        t: &mut Tree,
        visited: &mut HashSet<Id>,
        mut next_lim: f64,
        v: &Id,
        parent: Option<&Id>,
    ) -> f64 {
        let low = next_lim;
        visited.insert(v.clone());
        for w in t.neighbors(v) {
            if !visited.contains(&w) {
                next_lim = dfs(t, visited, next_lim, &w, Some(v));
            }
        }
        let label = t.n_mut(v);
        label.low = low;
        label.lim = next_lim;
        next_lim += 1.0;
        label.parent = parent.filter(|p| !p.is_empty()).cloned();
        next_lim
    }
    let Some(root) = t.nodes().into_iter().next() else {
        return;
    };
    let mut visited = HashSet::new();
    dfs(t, &mut visited, 1.0, &root, None);
}

fn leave_edge(t: &Tree) -> Option<EdgeObj> {
    t.edge_iter()
        .find(|(_, l)| l.cutvalue.is_some_and(|c| c < 0.0))
        .map(|(e, _)| e.clone())
}

fn is_descendant(v: &TNode, root: &TNode) -> bool {
    root.low <= v.lim && v.lim <= root.lim
}

fn enter_edge(t: &Tree, g: &RGraph, ranks: &Ranks, edge: &EdgeObj) -> Option<EdgeObj> {
    let (mut v, mut w) = (&edge.v, &edge.w);
    if !g.has_edge(v, w, None) {
        std::mem::swap(&mut v, &mut w);
    }
    let vl = t.n(v);
    let wl = t.n(w);
    let (tail, flip) = if vl.lim > wl.lim {
        (wl, true)
    } else {
        (vl, false)
    };
    let candidates: Vec<EdgeObj> = g
        .edges()
        .into_iter()
        .filter(|e| {
            flip == is_descendant(t.n(&e.v), tail) && flip != is_descendant(t.n(&e.w), tail)
        })
        .collect();
    lmin_by(candidates, |e| Some(slack(g, ranks, e)))
}

fn update_ranks(t: &Tree, g: &RGraph, ranks: &mut Ranks) {
    let Some(root) = t.nodes().into_iter().next() else {
        return;
    };
    let vs = dfs_order(t, &[root], false);
    for v in vs.into_iter().skip(1) {
        let parent = t.n(&v).parent.clone().unwrap();
        let (edge, flipped) = match g.edge_vw(&v, &parent, None) {
            Some(e) => (e, false),
            None => (g.edge_vw(&parent, &v, None).unwrap(), true),
        };
        let r = rank_of(ranks, &parent) + if flipped { edge.minlen } else { -edge.minlen };
        ranks.insert(v, r);
    }
}
