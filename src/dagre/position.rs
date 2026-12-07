//! dagre's `position`: y by layer, x by Brandes and Köpf.

use std::collections::{HashMap, HashSet};

use super::graph::Graph;
use super::jsmap::Id;
use super::layout::{BorderType, Dummy, NodeLabel, L};
use super::{jmax, jmin, lmax, lmin, lmin_by, sort_by_num};

/// `util.asNonCompoundGraph`, without labels: they stay in the layout graph.
type SGraph = Graph<(), ()>;

pub(crate) fn position(l: &mut L) {
    let mut g: SGraph = Graph::new(true, l.g.is_multigraph(), false, |_| (), || ());
    for v in l.g.nodes() {
        if !l.is_compound_node(&v) {
            g.set_node(&v, ());
        }
    }
    for e in l.g.edges() {
        g.set_edge_obj(&e, Some(()));
    }
    position_y(l, &g);
    let xs = position_x(l, &g);
    for (v, x) in xs {
        if let Some(n) = l.g.node_mut(&v) {
            n.x = x;
        }
    }
}

fn layer_matrix(l: &L, g: &SGraph) -> Vec<Vec<Id>> {
    let max = lmax(g.node_iter().map(|(v, _)| l.g.node(v).and_then(|n| n.rank)));
    let len = max.map_or(0, |m| (m + 1.0).max(0.0) as usize);
    let mut layers: Vec<Vec<Option<Id>>> = vec![Vec::new(); len];
    for (v, _) in g.node_iter() {
        let Some(n) = l.g.node(v) else { continue };
        if let (Some(r), Some(o)) = (n.rank, n.order) {
            let (r, o) = (r as usize, o as usize);
            if r < len {
                let layer = &mut layers[r];
                if layer.len() <= o {
                    layer.resize(o + 1, None);
                }
                layer[o] = Some(v.clone());
            }
        }
    }
    layers
        .into_iter()
        .map(|l| l.into_iter().flatten().collect())
        .collect()
}

fn position_y(l: &mut L, g: &SGraph) {
    let layering = layer_matrix(l, g);
    let rank_sep = l.gl.ranksep;
    let mut prev_y = 0.0;
    for layer in layering {
        let max_height = lmax(layer.iter().map(|v| Some(l.g.n(v).height))).unwrap_or(f64::NAN);
        for v in &layer {
            l.g.n_mut(v).y = prev_y + max_height / 2.0;
        }
        prev_y += max_height + rank_sep;
    }
}

type Conflicts = HashSet<(Id, Id)>;

fn add_conflict(c: &mut Conflicts, v: &Id, w: &Id) {
    let (v, w) = if v > w { (w, v) } else { (v, w) };
    c.insert((v.clone(), w.clone()));
}

fn has_conflict(c: &Conflicts, v: &Id, w: &Id) -> bool {
    let (v, w) = if v > w { (w, v) } else { (v, w) };
    c.contains(&(v.clone(), w.clone()))
}

fn node<'a>(l: &'a L, v: &str) -> &'a NodeLabel {
    l.g.n(v)
}

fn order(l: &L, v: &str) -> f64 {
    node(l, v).order.unwrap_or(f64::NAN)
}

fn find_type1_conflicts(l: &L, g: &SGraph, layering: &[Vec<Id>], c: &mut Conflicts) {
    for pair in layering.windows(2) {
        let (prev, layer) = (&pair[0], &pair[1]);
        let mut k0 = 0.0;
        let mut scan_pos = 0;
        let prev_len = prev.len() as f64;
        let last = layer.last();
        for (i, v) in layer.iter().enumerate() {
            let w = find_other_inner_segment_node(l, g, v);
            let k1 = w.as_ref().map_or(prev_len, |w| order(l, w));
            if w.is_some() || Some(v) == last {
                for scan in &layer[scan_pos..=i] {
                    for u in g.predecessors(scan) {
                        let ul = node(l, &u);
                        let u_pos = ul.order.unwrap_or(f64::NAN);
                        if (u_pos < k0 || k1 < u_pos)
                            && !(ul.dummy.is_some() && node(l, scan).dummy.is_some())
                        {
                            add_conflict(c, &u, scan);
                        }
                    }
                }
                scan_pos = i + 1;
                k0 = k1;
            }
        }
    }
}

fn find_type2_conflicts(l: &L, g: &SGraph, layering: &[Vec<Id>], c: &mut Conflicts) {
    let scan = |c: &mut Conflicts,
                south: &[Id],
                from: usize,
                to: usize,
                prev: Option<f64>,
                next: Option<f64>| {
        let idx: Vec<usize> = if from <= to {
            (from..to).collect()
        } else {
            ((to + 1)..=from).rev().collect()
        };
        for i in idx {
            let v = &south[i];
            if node(l, v).dummy.is_some() {
                for u in g.predecessors(v) {
                    let un = node(l, &u);
                    let o = un.order.unwrap_or(f64::NAN);
                    if un.dummy.is_some()
                        && (prev.is_some_and(|p| o < p) || next.is_some_and(|n| o > n))
                    {
                        add_conflict(c, &u, v);
                    }
                }
            }
        }
    };
    for pair in layering.windows(2) {
        let (north, south) = (&pair[0], &pair[1]);
        let mut prev_north_pos = Some(-1.0);
        let mut next_north_pos: Option<f64> = None;
        let mut south_pos = 0;
        for (look, v) in south.iter().enumerate() {
            if node(l, v).dummy == Some(Dummy::Border) {
                if let Some(p) = g.first_predecessor(v) {
                    next_north_pos = Some(order(l, &p));
                    scan(c, south, south_pos, look, prev_north_pos, next_north_pos);
                    south_pos = look;
                    prev_north_pos = next_north_pos;
                }
            }
            scan(
                c,
                south,
                south_pos,
                south.len(),
                next_north_pos,
                Some(north.len() as f64),
            );
        }
    }
}

fn find_other_inner_segment_node(l: &L, g: &SGraph, v: &Id) -> Option<Id> {
    if node(l, v).dummy.is_some() {
        g.predecessors(v)
            .into_iter()
            .find(|u| node(l, u).dummy.is_some())
    } else {
        None
    }
}

struct Alignment {
    root: HashMap<Id, Id>,
    align: Vec<(Id, Id)>,
}

fn vertical_alignment(
    g: &SGraph,
    layering: &[Vec<Id>],
    conflicts: &Conflicts,
    up: bool,
) -> Alignment {
    let mut root: HashMap<Id, Id> = HashMap::new();
    let mut align: HashMap<Id, Id> = HashMap::new();
    let mut pos: HashMap<Id, f64> = HashMap::new();
    let mut keys: Vec<Id> = Vec::new();
    for layer in layering {
        for (o, v) in layer.iter().enumerate() {
            root.insert(v.clone(), v.clone());
            if align.insert(v.clone(), v.clone()).is_none() {
                keys.push(v.clone());
            }
            pos.insert(v.clone(), o as f64);
        }
    }
    let p = |w: &Id| pos.get(w).copied().unwrap_or(f64::NAN);
    for layer in layering {
        let mut prev_idx = -1.0;
        for v in layer {
            let mut ws = if up {
                g.predecessors(v)
            } else {
                g.successors(v)
            };
            if ws.is_empty() {
                continue;
            }
            sort_by_num(&mut ws, |w| p(w));
            let mp = (ws.len() as f64 - 1.0) / 2.0;
            let (lo, hi) = (mp.floor() as usize, mp.ceil() as usize);
            for w in &ws[lo..=hi] {
                if align[v] == *v && prev_idx < p(w) && !has_conflict(conflicts, v, w) {
                    align.insert(w.clone(), v.clone());
                    let rw = root[w].clone();
                    root.insert(v.clone(), rw.clone());
                    align.insert(v.clone(), rw);
                    prev_idx = p(w);
                }
            }
        }
    }
    Alignment {
        root,
        align: keys
            .into_iter()
            .map(|k| {
                let a = align[&k].clone();
                (k, a)
            })
            .collect(),
    }
}

fn horizontal_compaction(
    l: &L,
    layering: &[Vec<Id>],
    root: &HashMap<Id, Id>,
    align: &[(Id, Id)],
    reverse_sep: bool,
) -> HashMap<Id, f64> {
    let mut xs: HashMap<Id, f64> = HashMap::new();
    let block = build_block_graph(l, layering, root, reverse_sep);
    let border_type = if reverse_sep {
        BorderType::Left
    } else {
        BorderType::Right
    };
    let get = |xs: &HashMap<Id, f64>, v: &str| xs.get(v).copied().unwrap_or(f64::NAN);

    // pass 1
    let mut stack = block.nodes();
    let mut visited: HashSet<Id> = HashSet::new();
    while let Some(elem) = stack.pop() {
        if visited.contains(&elem) {
            let x = block
                .in_edges(&elem, None)
                .iter()
                .fold(0.0, |acc, e| jmax(acc, get(&xs, &e.v) + *block.e(e)));
            xs.insert(elem, x);
        } else {
            visited.insert(elem.clone());
            stack.push(elem.clone());
            stack.extend(block.predecessors(&elem));
        }
    }
    // pass 2
    let mut stack = block.nodes();
    let mut visited: HashSet<Id> = HashSet::new();
    while let Some(elem) = stack.pop() {
        if visited.contains(&elem) {
            let min = block
                .out_edges(&elem, None)
                .iter()
                .fold(f64::INFINITY, |acc, e| {
                    jmin(acc, get(&xs, &e.w) - *block.e(e))
                });
            let n = node(l, &elem);
            if min != f64::INFINITY && n.border_type != Some(border_type) {
                let x = jmax(get(&xs, &elem), min);
                xs.insert(elem, x);
            }
        } else {
            visited.insert(elem.clone());
            stack.push(elem.clone());
            stack.extend(block.successors(&elem));
        }
    }
    for (v, _) in align {
        let x = get(&xs, &root[v]);
        xs.insert(v.clone(), x);
    }
    xs
}

fn build_block_graph(
    l: &L,
    layering: &[Vec<Id>],
    root: &HashMap<Id, Id>,
    reverse_sep: bool,
) -> Graph<(), f64> {
    let mut bg: Graph<(), f64> = Graph::new(true, false, false, |_| (), || f64::NAN);
    for layer in layering {
        let mut u: Option<&Id> = None;
        for v in layer {
            let v_root = &root[v];
            bg.ensure_node(v_root);
            if let Some(u) = u {
                let u_root = &root[u];
                let prev = bg.edge_vw(u_root, v_root, None).copied();
                let prev = prev.filter(|&p| p != 0.0 && !p.is_nan()).unwrap_or(0.0);
                let s = sep(l, v, u, reverse_sep);
                bg.set_edge(u_root, v_root, None, Some(jmax(s, prev)));
            }
            u = Some(v);
        }
    }
    bg
}

fn sep(l: &L, v: &str, w: &str, reverse_sep: bool) -> f64 {
    let (node_sep, edge_sep) = (l.gl.nodesep, l.gl.edgesep);
    let vl = node(l, v);
    let wl = node(l, w);
    let mut sum = 0.0;
    sum += vl.width / 2.0;
    let mut delta = f64::NAN;
    if let Some(p) = &vl.labelpos {
        match p.to_lowercase().as_str() {
            "l" => delta = -vl.width / 2.0,
            "r" => delta = vl.width / 2.0,
            _ => {}
        }
    }
    if delta != 0.0 && !delta.is_nan() {
        sum += if reverse_sep { delta } else { -delta };
    }
    sum += (if vl.dummy.is_some() {
        edge_sep
    } else {
        node_sep
    }) / 2.0;
    sum += (if wl.dummy.is_some() {
        edge_sep
    } else {
        node_sep
    }) / 2.0;
    sum += wl.width / 2.0;
    let mut delta: f64 = 0.0;
    if let Some(p) = &wl.labelpos {
        match p.to_lowercase().as_str() {
            "l" => delta = wl.width / 2.0,
            "r" => delta = -wl.width / 2.0,
            _ => {}
        }
    }
    if delta != 0.0 && !delta.is_nan() {
        sum += if reverse_sep { delta } else { -delta };
    }
    sum
}

fn position_x(l: &L, g: &SGraph) -> HashMap<Id, f64> {
    let layering = layer_matrix(l, g);
    let mut conflicts = Conflicts::new();
    find_type1_conflicts(l, g, &layering, &mut conflicts);
    find_type2_conflicts(l, g, &layering, &mut conflicts);
    let mut xss: Vec<(&str, HashMap<Id, f64>)> = Vec::new();
    for vert in ["u", "d"] {
        let mut adjusted: Vec<Vec<Id>> = if vert == "u" {
            layering.clone()
        } else {
            layering.iter().rev().cloned().collect()
        };
        for horiz in ["l", "r"] {
            if horiz == "r" {
                adjusted = adjusted
                    .iter()
                    .map(|inner| inner.iter().rev().cloned().collect())
                    .collect();
            }
            let a = vertical_alignment(g, &adjusted, &conflicts, vert == "u");
            let mut xs = horizontal_compaction(l, &adjusted, &a.root, &a.align, horiz == "r");
            if horiz == "r" {
                for x in xs.values_mut() {
                    *x = -*x;
                }
            }
            xss.push((
                if vert == "u" {
                    if horiz == "l" {
                        "ul"
                    } else {
                        "ur"
                    }
                } else if horiz == "l" {
                    "dl"
                } else {
                    "dr"
                },
                xs,
            ));
        }
    }
    // findSmallestWidthAlignment
    let widths: Vec<usize> = (0..xss.len()).collect();
    let smallest = lmin_by(widths, |&k| {
        let mut max = f64::NEG_INFINITY;
        let mut min = f64::INFINITY;
        for (v, &x) in &xss[k].1 {
            let half = node(l, v).width / 2.0;
            max = jmax(x + half, max);
            min = jmin(x - half, min);
        }
        Some(max - min)
    });
    // alignCoordinates
    if let Some(s) = smallest {
        let align_min = lmin(xss[s].1.values().map(|&x| Some(x))).unwrap_or(f64::NAN);
        let align_max = lmax(xss[s].1.values().map(|&x| Some(x))).unwrap_or(f64::NAN);
        #[allow(clippy::needless_range_loop)]
        for k in 0..xss.len() {
            if k == s {
                continue;
            }
            let horiz_l = xss[k].0.ends_with('l');
            let vals = xss[k].1.values().map(|&x| Some(x));
            let delta = if horiz_l {
                align_min - lmin(vals).unwrap_or(f64::NAN)
            } else {
                align_max - lmax(vals).unwrap_or(f64::NAN)
            };
            if delta != 0.0 && !delta.is_nan() {
                for x in xss[k].1.values_mut() {
                    *x += delta;
                }
            }
        }
    }
    // balance
    let align =
        l.gl.align
            .as_deref()
            .filter(|a| !a.is_empty())
            .map(str::to_lowercase);
    let ul = &xss[0].1;
    let mut out = HashMap::new();
    for v in ul.keys() {
        let x = match &align {
            Some(a) => xss
                .iter()
                .find(|(k, _)| *k == a.as_str())
                .and_then(|(_, xs)| xs.get(v).copied())
                .unwrap_or(f64::NAN),
            None => {
                let mut vals: Vec<f64> = xss
                    .iter()
                    .map(|(_, xs)| xs.get(v).copied().unwrap_or(f64::NAN))
                    .collect();
                sort_by_num(&mut vals, |&x| x);
                (vals[1] + vals[2]) / 2.0
            }
        };
        out.insert(v.clone(), x);
    }
    out
}
