//! dagre's `layout.js` and the small passes it runs: acyclic, nesting
//! graph, normalize, parent dummy chains, border segments and the
//! coordinate system.

use super::graph::{EdgeObj, Graph};
use super::jsmap::{Id, JsMap};
use super::{jmax, jmin, lmax, lmin};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Point {
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Dummy {
    Edge,
    EdgeLabel,
    EdgeProxy,
    Border,
    Root,
    SelfEdge,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BorderType {
    Left,
    Right,
}

#[derive(Clone, Debug)]
pub(crate) struct NodeLabel {
    pub width: f64,
    pub height: f64,
    pub x: f64,
    pub y: f64,
    pub rank: Option<f64>,
    pub order: Option<f64>,
    pub dummy: Option<Dummy>,
    pub border_top: Option<Id>,
    pub border_bottom: Option<Id>,
    pub min_rank: Option<f64>,
    pub max_rank: Option<f64>,
    pub border_left: Option<Vec<Option<Id>>>,
    pub border_right: Option<Vec<Option<Id>>>,
    pub border_type: Option<BorderType>,
    /// The first dummy of a chain holds the label of the edge it replaces.
    pub edge_label: Option<Box<EdgeLabel>>,
    pub edge_obj: Option<EdgeObj>,
    pub labelpos: Option<String>,
    /// Edge proxies and self edge dummies: their edge.
    pub e: Option<EdgeObj>,
    pub self_edges: Vec<(EdgeObj, EdgeLabel)>,
    /// Self edge dummies: the self edge's label.
    pub label: Option<Box<EdgeLabel>>,
}

impl Default for NodeLabel {
    fn default() -> Self {
        NodeLabel {
            width: 0.0,
            height: 0.0,
            x: f64::NAN,
            y: f64::NAN,
            rank: None,
            order: None,
            dummy: None,
            border_top: None,
            border_bottom: None,
            min_rank: None,
            max_rank: None,
            border_left: None,
            border_right: None,
            border_type: None,
            edge_label: None,
            edge_obj: None,
            labelpos: None,
            e: None,
            self_edges: Vec::new(),
            label: None,
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct EdgeLabel {
    pub minlen: f64,
    pub weight: f64,
    pub width: f64,
    pub height: f64,
    pub labeloffset: f64,
    pub labelpos: Option<String>,
    pub points: Option<Vec<Point>>,
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub reversed: bool,
    pub forward_name: Option<Id>,
    pub label_rank: Option<f64>,
    pub nesting_edge: bool,
}

impl EdgeLabel {
    fn weight_only(weight: f64) -> Self {
        EdgeLabel {
            minlen: f64::NAN,
            weight,
            width: f64::NAN,
            height: f64::NAN,
            labeloffset: f64::NAN,
            labelpos: None,
            points: None,
            x: None,
            y: None,
            reversed: false,
            forward_name: None,
            label_rank: None,
            nesting_edge: false,
        }
    }

    fn nesting(weight: f64, minlen: f64, nesting_edge: bool) -> Self {
        EdgeLabel {
            minlen,
            nesting_edge,
            ..Self::weight_only(weight)
        }
    }
}

fn default_edge() -> EdgeLabel {
    EdgeLabel::weight_only(f64::NAN)
}

/// The graph attributes dagre reads, after `Number()` conversion.
/// `None` is a missing key; `Some(NaN)` a key set to `undefined`.
#[derive(Clone, Debug, Default)]
pub(crate) struct GraphAttrs {
    pub nodesep: Option<f64>,
    pub edgesep: Option<f64>,
    pub ranksep: Option<f64>,
    pub marginx: Option<f64>,
    pub marginy: Option<f64>,
    pub rankdir: Option<String>,
    pub align: Option<String>,
    pub ranker: Option<String>,
    pub acyclicer: Option<String>,
}

/// The edge attributes dagre reads, as for [`GraphAttrs`].
#[derive(Clone, Debug, Default)]
pub(crate) struct EdgeAttrs {
    pub minlen: Option<f64>,
    pub weight: Option<f64>,
    pub width: Option<f64>,
    pub height: Option<f64>,
    pub labeloffset: Option<f64>,
    pub labelpos: Option<String>,
}

/// What dagre writes back on an input edge.
#[derive(Clone, Debug)]
pub(crate) struct EdgeResult {
    pub points: Vec<Point>,
    /// The label center, for edges with a label.
    pub label: Option<Point>,
}

/// An input graph node label.
pub(crate) trait InputNode {
    /// `width` and `height`, as for [`GraphAttrs`]; `None` for an
    /// `undefined` label.
    fn size(&self) -> Option<(Option<f64>, Option<f64>)>;
    /// Sets `x`, `y`, and the size of compound nodes.
    fn set_layout(&mut self, x: f64, y: f64, size: Option<(f64, f64)>);
}

/// An input graph edge label.
pub(crate) trait InputEdge {
    fn attrs(&self) -> EdgeAttrs;
    fn set_layout(&mut self, result: EdgeResult);
}

#[derive(Clone, Debug)]
pub(crate) struct GraphLabel {
    pub nodesep: f64,
    pub edgesep: f64,
    pub ranksep: f64,
    pub marginx: Option<f64>,
    pub marginy: Option<f64>,
    pub rankdir: String,
    pub align: Option<String>,
    pub ranker: Option<String>,
    pub acyclicer: Option<String>,
    pub nesting_root: Option<Id>,
    pub node_rank_factor: f64,
    pub dummy_chains: Vec<Id>,
    pub width: f64,
    pub height: f64,
}

pub(crate) type LGraph = Graph<NodeLabel, EdgeLabel>;

/// The layout graph, its label and lodash's `uniqueId` counter.
pub(crate) struct L {
    pub g: LGraph,
    pub gl: GraphLabel,
    pub counter: u64,
}

impl L {
    pub fn unique_id(&mut self, prefix: &str) -> Id {
        self.counter += 1;
        Id::from(format!("{prefix}{}", self.counter))
    }

    /// `util.addDummyNode`.
    pub fn add_dummy_node(&mut self, dummy: Dummy, mut attrs: NodeLabel, prefix: &str) -> Id {
        let v = loop {
            let v = self.unique_id(prefix);
            if !self.g.has_node(&v) {
                break v;
            }
        };
        attrs.dummy = Some(dummy);
        self.g.set_node(&v, attrs);
        v
    }

    /// `util.addBorderNode`.
    fn add_border_node(&mut self, prefix: &str) -> Id {
        self.add_dummy_node(Dummy::Border, NodeLabel::default(), prefix)
    }

    pub fn is_compound_node(&self, v: &str) -> bool {
        self.g.child_count(v) > 0
    }
}

fn truthy(x: f64) -> bool {
    x != 0.0 && !x.is_nan()
}

/// `util.buildLayerMatrix`.
pub(crate) fn build_layer_matrix<N, E>(
    g: &Graph<N, E>,
    label: impl Fn(&N) -> &NodeLabel,
) -> Vec<Vec<Id>> {
    let max = lmax(g.node_iter().map(|(_, n)| label(n).rank));
    let len = max.map_or(0, |m| (m + 1.0).max(0.0) as usize);
    let mut layers: Vec<Vec<Option<Id>>> = vec![Vec::new(); len];
    for (v, n) in g.node_iter() {
        let n = label(n);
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

/// `util.maxRank`.
pub(crate) fn max_rank(g: &LGraph) -> Option<f64> {
    lmax(g.node_iter().map(|(_, n)| n.rank))
}

/// Lays out `input` the way dagre's `layout(g)` does. `counter` is
/// lodash's `uniqueId` counter, which names the dummy nodes.
pub(crate) fn layout<N: InputNode, E: InputEdge>(
    input: &mut Graph<N, E>,
    attrs: &GraphAttrs,
    counter: &mut u64,
) -> Result<(f64, f64), String> {
    let mut l = build_layout_graph(input, attrs, *counter);
    run_layout(&mut l)?;
    *counter = l.counter;
    update_input_graph(input, &l);
    Ok((l.gl.width, l.gl.height))
}

fn build_layout_graph<N: InputNode, E: InputEdge>(
    input: &Graph<N, E>,
    attrs: &GraphAttrs,
    counter: u64,
) -> L {
    let mut g: LGraph = Graph::new(true, true, true, |_| NodeLabel::default(), default_edge);
    let gl = GraphLabel {
        nodesep: attrs.nodesep.unwrap_or(50.0),
        edgesep: attrs.edgesep.unwrap_or(20.0),
        ranksep: attrs.ranksep.unwrap_or(50.0),
        marginx: attrs.marginx,
        marginy: attrs.marginy,
        rankdir: attrs.rankdir.clone().unwrap_or_else(|| "tb".into()),
        align: attrs.align.clone(),
        ranker: attrs.ranker.clone(),
        acyclicer: attrs.acyclicer.clone(),
        nesting_root: None,
        node_rank_factor: f64::NAN,
        dummy_chains: Vec::new(),
        width: f64::NAN,
        height: f64::NAN,
    };
    for v in input.nodes() {
        let (w, h) = input.n(&v).size().unwrap_or((None, None));
        g.set_node(
            &v,
            NodeLabel {
                width: w.unwrap_or(0.0),
                height: h.unwrap_or(0.0),
                ..NodeLabel::default()
            },
        );
        let p = input.parent(&v);
        g.set_parent(&v, p.as_ref());
    }
    for e in input.edges() {
        let a = input.e(&e).attrs();
        g.set_edge_obj(
            &e,
            Some(EdgeLabel {
                minlen: a.minlen.unwrap_or(1.0),
                weight: a.weight.unwrap_or(1.0),
                width: a.width.unwrap_or(0.0),
                height: a.height.unwrap_or(0.0),
                labeloffset: a.labeloffset.unwrap_or(10.0),
                labelpos: Some(a.labelpos.unwrap_or_else(|| "r".into())),
                ..default_edge()
            }),
        );
    }
    L { g, gl, counter }
}

fn update_input_graph<N: InputNode, E: InputEdge>(input: &mut Graph<N, E>, l: &L) {
    for v in input.nodes() {
        let ll = l.g.n(&v);
        let size = l.is_compound_node(&v).then_some((ll.width, ll.height));
        input.n_mut(&v).set_layout(ll.x, ll.y, size);
    }
    for e in input.edges() {
        let ll = l.g.e(&e);
        let label = ll.x.map(|x| Point {
            x,
            y: ll.y.unwrap_or(f64::NAN),
        });
        input.e_mut(&e).set_layout(EdgeResult {
            points: ll.points.clone().unwrap_or_default(),
            label,
        });
    }
}

fn run_layout(l: &mut L) -> Result<(), String> {
    make_space_for_edge_labels(l);
    remove_self_edges(l);
    acyclic_run(l);
    nesting_graph_run(l);
    super::rank::rank(l);
    inject_edge_label_proxies(l);
    remove_empty_ranks(l);
    nesting_graph_cleanup(l);
    normalize_ranks(l);
    assign_rank_min_max(l);
    remove_edge_label_proxies(l);
    normalize_run(l);
    parent_dummy_chains(l);
    add_border_segments(l);
    super::order::order(l);
    insert_self_edges(l);
    coordinate_adjust(l);
    super::position::position(l);
    position_self_edges(l);
    remove_border_nodes(l);
    normalize_undo(l);
    fixup_edge_label_coords(l);
    coordinate_undo(l);
    translate_graph(l);
    assign_node_intersects(l)?;
    reverse_points_for_reversed_edges(l);
    acyclic_undo(l);
    Ok(())
}

fn make_space_for_edge_labels(l: &mut L) {
    l.gl.ranksep /= 2.0;
    let tb = l.gl.rankdir == "TB" || l.gl.rankdir == "BT";
    for e in l.g.edges() {
        let edge = l.g.e_mut(&e);
        edge.minlen *= 2.0;
        if edge.labelpos.as_deref().unwrap_or("").to_lowercase() != "c" {
            if tb {
                edge.width += edge.labeloffset;
            } else {
                edge.height += edge.labeloffset;
            }
        }
    }
}

fn remove_self_edges(l: &mut L) {
    for e in l.g.edges() {
        if e.v == e.w {
            let label = l.g.remove_edge(&e).unwrap();
            l.g.n_mut(&e.v).self_edges.push((e, label));
        }
    }
}

fn acyclic_run(l: &mut L) {
    let fas = if l.gl.acyclicer.as_deref() == Some("greedy") {
        greedy_fas(&l.g)
    } else {
        dfs_fas(&l.g)
    };
    for e in fas {
        let Some(mut label) = l.g.remove_edge(&e) else {
            continue;
        };
        label.forward_name = e.name.clone();
        label.reversed = true;
        let name = l.unique_id("rev");
        l.g.set_edge(&e.w, &e.v, Some(&name), Some(label));
    }
}

fn dfs_fas(g: &LGraph) -> Vec<EdgeObj> {
    fn dfs(
        g: &LGraph,
        v: &Id,
        visited: &mut JsMap<()>,
        stack: &mut JsMap<()>,
        fas: &mut Vec<EdgeObj>,
    ) {
        if visited.contains_key(v) {
            return;
        }
        visited.insert(v.clone(), ());
        stack.insert(v.clone(), ());
        for e in g.out_edges(v, None) {
            if stack.contains_key(&e.w) {
                fas.push(e);
            } else {
                dfs(g, &e.w, visited, stack, fas);
            }
        }
        stack.remove(v);
    }
    let mut fas = Vec::new();
    let mut visited = JsMap::new();
    let mut stack = JsMap::new();
    for v in g.nodes() {
        dfs(g, &v, &mut visited, &mut stack, &mut fas);
    }
    fas
}

/// `greedyFAS` with edge weights.
fn greedy_fas(g: &LGraph) -> Vec<EdgeObj> {
    if g.node_count() <= 1 {
        return Vec::new();
    }
    #[derive(Clone)]
    struct Entry {
        in_: f64,
        out: f64,
        list: Option<usize>,
    }
    let mut fg: Graph<(), f64> = Graph::new(true, false, false, |_| (), || f64::NAN);
    let mut entries: std::collections::HashMap<Id, Entry> = Default::default();
    for v in g.nodes() {
        fg.set_node(&v, ());
        entries.insert(
            v.clone(),
            Entry {
                in_: 0.0,
                out: 0.0,
                list: None,
            },
        );
    }
    let (mut max_in, mut max_out) = (0.0f64, 0.0f64);
    for e in g.edges() {
        let prev = fg.edge_vw(&e.v, &e.w, None).copied().unwrap_or(0.0);
        let weight = g.e(&e).weight;
        fg.set_edge(&e.v, &e.w, None, Some(prev + weight));
        let ev = entries.get_mut(&e.v).unwrap();
        ev.out += weight;
        max_out = jmax(max_out, ev.out);
        let ew = entries.get_mut(&e.w).unwrap();
        ew.in_ += weight;
        max_in = jmax(max_in, ew.in_);
    }
    let nb = (max_out + max_in + 3.0) as usize;
    let mut buckets: Vec<std::collections::VecDeque<Id>> = vec![Default::default(); nb];
    let zero = max_in + 1.0;
    fn assign(
        buckets: &mut [std::collections::VecDeque<Id>],
        entries: &mut std::collections::HashMap<Id, Entry>,
        zero: f64,
        v: &Id,
    ) {
        let e = entries.get_mut(v).unwrap();
        let b = if !truthy(e.out) {
            0
        } else if !truthy(e.in_) {
            buckets.len() - 1
        } else {
            (e.out - e.in_ + zero) as usize
        };
        if let Some(old) = e.list {
            if let Some(p) = buckets[old].iter().position(|x| x == v) {
                buckets[old].remove(p);
            }
        }
        e.list = Some(b);
        buckets[b].push_front(v.clone());
    }
    fn dequeue(
        buckets: &mut [std::collections::VecDeque<Id>],
        entries: &mut std::collections::HashMap<Id, Entry>,
        b: usize,
    ) -> Option<Id> {
        let v = buckets[b].pop_back()?;
        entries.get_mut(&v).unwrap().list = None;
        Some(v)
    }
    for v in fg.nodes() {
        assign(&mut buckets, &mut entries, zero, &v);
    }
    let remove = |fg: &mut Graph<(), f64>,
                  buckets: &mut [std::collections::VecDeque<Id>],
                  entries: &mut std::collections::HashMap<Id, Entry>,
                  v: &Id,
                  collect: bool|
     -> Vec<(Id, Id)> {
        let mut results = Vec::new();
        for edge in fg.in_edges(v, None) {
            let weight = *fg.e(&edge);
            if collect {
                results.push((edge.v.clone(), edge.w.clone()));
            }
            entries.get_mut(&edge.v).unwrap().out -= weight;
            assign(buckets, entries, zero, &edge.v);
        }
        for edge in fg.out_edges(v, None) {
            let weight = *fg.e(&edge);
            entries.get_mut(&edge.w).unwrap().in_ -= weight;
            assign(buckets, entries, zero, &edge.w);
        }
        fg.remove_node(v);
        results
    };
    let mut results: Vec<(Id, Id)> = Vec::new();
    let last = buckets.len() - 1;
    while fg.node_count() > 0 {
        while let Some(v) = dequeue(&mut buckets, &mut entries, 0) {
            remove(&mut fg, &mut buckets, &mut entries, &v, false);
        }
        while let Some(v) = dequeue(&mut buckets, &mut entries, last) {
            remove(&mut fg, &mut buckets, &mut entries, &v, false);
        }
        if fg.node_count() > 0 {
            for i in (1..last).rev() {
                if let Some(v) = dequeue(&mut buckets, &mut entries, i) {
                    results.extend(remove(&mut fg, &mut buckets, &mut entries, &v, true));
                    break;
                }
            }
        }
    }
    results
        .into_iter()
        .flat_map(|(v, w)| g.out_edges(&v, Some(&w)))
        .collect()
}

fn acyclic_undo(l: &mut L) {
    for e in l.g.edges() {
        if l.g.e(&e).reversed {
            let mut label = l.g.remove_edge(&e).unwrap();
            let forward = label.forward_name.take();
            label.reversed = false;
            l.g.set_edge(&e.w, &e.v, forward.as_ref(), Some(label));
        }
    }
}

fn nesting_graph_run(l: &mut L) {
    let root = l.add_dummy_node(Dummy::Root, NodeLabel::default(), "_root");
    let depths = tree_depths(&l.g);
    let height = lmax(depths.values().map(|&d| Some(d))).unwrap_or(f64::NAN) - 1.0;
    let node_sep = 2.0 * height + 1.0;
    l.gl.nesting_root = Some(root.clone());
    for e in l.g.edges() {
        l.g.e_mut(&e).minlen *= node_sep;
    }
    let weight = l.g.edge_iter().fold(0.0, |acc, (_, e)| acc + e.weight) + 1.0;
    for child in l.g.children(None) {
        nesting_dfs(l, &root, node_sep, weight, height, &depths, &child);
    }
    l.gl.node_rank_factor = node_sep;
}

fn nesting_dfs(
    l: &mut L,
    root: &Id,
    node_sep: f64,
    weight: f64,
    height: f64,
    depths: &JsMap<f64>,
    v: &Id,
) {
    let children = l.g.children(Some(v));
    if children.is_empty() {
        if v != root {
            l.g.set_edge(
                root,
                v,
                None,
                Some(EdgeLabel::nesting(0.0, node_sep, false)),
            );
        }
        return;
    }
    let top = l.add_border_node("_bt");
    let bottom = l.add_border_node("_bb");
    l.g.set_parent(&top, Some(v));
    l.g.n_mut(v).border_top = Some(top.clone());
    l.g.set_parent(&bottom, Some(v));
    l.g.n_mut(v).border_bottom = Some(bottom.clone());
    let depth_v = depths.get(v).copied().unwrap_or(f64::NAN);
    for child in children {
        nesting_dfs(l, root, node_sep, weight, height, depths, &child);
        let cn = l.g.n(&child);
        let child_top = cn.border_top.clone().unwrap_or_else(|| child.clone());
        let child_bottom = cn.border_bottom.clone().unwrap_or_else(|| child.clone());
        let this_weight = if cn.border_top.is_some() {
            weight
        } else {
            2.0 * weight
        };
        let minlen = if child_top != child_bottom {
            1.0
        } else {
            height - depth_v + 1.0
        };
        l.g.set_edge(
            &top,
            &child_top,
            None,
            Some(EdgeLabel::nesting(this_weight, minlen, true)),
        );
        l.g.set_edge(
            &child_bottom,
            &bottom,
            None,
            Some(EdgeLabel::nesting(this_weight, minlen, true)),
        );
    }
    if l.g.parent(v).is_none() {
        l.g.set_edge(
            root,
            &top,
            None,
            Some(EdgeLabel::nesting(0.0, height + depth_v, false)),
        );
    }
}

fn tree_depths(g: &LGraph) -> JsMap<f64> {
    fn dfs(g: &LGraph, v: &Id, depth: f64, depths: &mut JsMap<f64>) {
        for child in g.children(Some(v)) {
            dfs(g, &child, depth + 1.0, depths);
        }
        depths.insert(v.clone(), depth);
    }
    let mut depths = JsMap::new();
    for v in g.children(None) {
        dfs(g, &v, 1.0, &mut depths);
    }
    depths
}

fn nesting_graph_cleanup(l: &mut L) {
    if let Some(root) = l.gl.nesting_root.take() {
        l.g.remove_node(&root);
    }
    for e in l.g.edges() {
        if l.g.e(&e).nesting_edge {
            l.g.remove_edge(&e);
        }
    }
}

fn inject_edge_label_proxies(l: &mut L) {
    for e in l.g.edges() {
        let edge = l.g.e(&e);
        if truthy(edge.width) && truthy(edge.height) {
            let v = l.g.n(&e.v).rank.unwrap_or(f64::NAN);
            let w = l.g.n(&e.w).rank.unwrap_or(f64::NAN);
            let label = NodeLabel {
                rank: Some((w - v) / 2.0 + v),
                e: Some(e.clone()),
                ..NodeLabel::default()
            };
            l.add_dummy_node(Dummy::EdgeProxy, label, "_ep");
        }
    }
}

/// An array index for a JavaScript number, if it is one.
fn index_of(x: f64) -> Option<usize> {
    (x >= 0.0 && x.fract() == 0.0 && x < 4294967295.0).then_some(x as usize)
}

fn remove_empty_ranks(l: &mut L) {
    let offset = lmin(l.g.node_iter().map(|(_, n)| n.rank)).unwrap_or(f64::NAN);
    let mut layers: Vec<Option<Vec<Id>>> = Vec::new();
    for (v, n) in l.g.node_iter() {
        let Some(i) = index_of(n.rank.unwrap_or(f64::NAN) - offset) else {
            continue;
        };
        if layers.len() <= i {
            layers.resize(i + 1, None);
        }
        layers[i].get_or_insert_with(Vec::new).push(v.clone());
    }
    let mut delta = 0.0;
    let factor = l.gl.node_rank_factor;
    for (i, vs) in layers.iter().enumerate() {
        if vs.is_none() && (i as f64 % factor) != 0.0 {
            delta -= 1.0;
        } else if delta != 0.0 {
            for v in vs.iter().flatten() {
                let n = l.g.n_mut(v);
                n.rank = Some(n.rank.unwrap_or(f64::NAN) + delta);
            }
        }
    }
}

fn normalize_ranks(l: &mut L) {
    let min = lmin(l.g.node_iter().map(|(_, n)| n.rank)).unwrap_or(f64::NAN);
    for v in l.g.nodes() {
        let n = l.g.n_mut(&v);
        if let Some(r) = n.rank {
            n.rank = Some(r - min);
        }
    }
}

fn assign_rank_min_max(l: &mut L) {
    for v in l.g.nodes() {
        let n = l.g.n(&v);
        if let (Some(t), Some(b)) = (n.border_top.clone(), n.border_bottom.clone()) {
            let min = l.g.n(&t).rank;
            let max = l.g.n(&b).rank;
            let n = l.g.n_mut(&v);
            n.min_rank = min;
            n.max_rank = max;
        }
    }
}

fn remove_edge_label_proxies(l: &mut L) {
    for v in l.g.nodes() {
        let n = l.g.n(&v);
        if n.dummy == Some(Dummy::EdgeProxy) {
            let (e, rank) = (n.e.clone().unwrap(), n.rank);
            l.g.e_mut(&e).label_rank = rank;
            l.g.remove_node(&v);
        }
    }
}

fn normalize_run(l: &mut L) {
    l.gl.dummy_chains.clear();
    for e in l.g.edges() {
        normalize_edge(l, &e);
    }
}

fn normalize_edge(l: &mut L, e: &EdgeObj) {
    let mut v = e.v.clone();
    let mut v_rank = l.g.n(&v).rank.unwrap_or(f64::NAN);
    let w = e.w.clone();
    let w_rank = l.g.n(&w).rank.unwrap_or(f64::NAN);
    let name = e.name.clone();
    if w_rank == v_rank + 1.0 {
        return;
    }
    let mut label = l.g.remove_edge(e).unwrap();
    let label_rank = label.label_rank;
    let weight = label.weight;
    let mut head: Option<Id> = None;
    v_rank += 1.0;
    while v_rank < w_rank {
        label.points = Some(Vec::new());
        let mut attrs = NodeLabel {
            edge_obj: Some(e.clone()),
            rank: Some(v_rank),
            ..NodeLabel::default()
        };
        let is_label = Some(v_rank) == label_rank;
        if is_label {
            attrs.width = label.width;
            attrs.height = label.height;
            attrs.labelpos = label.labelpos.clone();
        }
        let dummy = l.add_dummy_node(
            if is_label {
                Dummy::EdgeLabel
            } else {
                Dummy::Edge
            },
            attrs,
            "_d",
        );
        l.g.set_edge(
            &v,
            &dummy,
            name.as_ref(),
            Some(EdgeLabel::weight_only(weight)),
        );
        if head.is_none() {
            l.gl.dummy_chains.push(dummy.clone());
            head = Some(dummy.clone());
        }
        v = dummy;
        v_rank += 1.0;
    }
    l.g.set_edge(&v, &w, name.as_ref(), Some(EdgeLabel::weight_only(weight)));
    if let Some(h) = head {
        l.g.n_mut(&h).edge_label = Some(Box::new(label));
    }
}

fn normalize_undo(l: &mut L) {
    for v in l.gl.dummy_chains.clone() {
        let Some(node) = l.g.node(&v) else { continue };
        let mut orig = (**node.edge_label.as_ref().unwrap()).clone();
        let edge_obj = node.edge_obj.clone().unwrap();
        let mut chain = Vec::new();
        let mut cur = v.clone();
        while let Some(n) = l.g.node(&cur).filter(|n| n.dummy.is_some()) {
            let points = orig.points.get_or_insert_with(Vec::new);
            points.push(Point { x: n.x, y: n.y });
            if n.dummy == Some(Dummy::EdgeLabel) {
                orig.x = Some(n.x);
                orig.y = Some(n.y);
                orig.width = n.width;
                orig.height = n.height;
            }
            chain.push(cur.clone());
            match l.g.first_successor(&cur) {
                Some(w) => cur = w,
                None => break,
            }
        }
        l.g.set_edge_obj(&edge_obj, Some(orig));
        for d in chain {
            l.g.remove_node(&d);
        }
    }
}

fn parent_dummy_chains(l: &mut L) {
    let nums = postorder_nums(&l.g);
    for head in l.gl.dummy_chains.clone() {
        let edge_obj = l.g.n(&head).edge_obj.clone().unwrap();
        let (path, lca) = find_path(&l.g, &nums, &edge_obj.v, &edge_obj.w);
        let mut path_idx = 0;
        let mut ascending = true;
        let mut v = head;
        while v != edge_obj.w {
            let rank = l.g.n(&v).rank.unwrap_or(f64::NAN);
            let mut path_v = path.get(path_idx).cloned().flatten();
            if ascending {
                loop {
                    path_v = path.get(path_idx).cloned().flatten();
                    if path_v == lca {
                        break;
                    }
                    let max = path_v.as_ref().and_then(|p| l.g.n(p).max_rank);
                    if max.is_some_and(|m| m < rank) {
                        path_idx += 1;
                    } else {
                        break;
                    }
                }
                if path_v == lca {
                    ascending = false;
                }
            }
            if !ascending {
                while path_idx + 1 < path.len() {
                    let next = path[path_idx + 1].clone();
                    let min = next.as_ref().and_then(|p| l.g.n(p).min_rank);
                    if min.is_some_and(|m| m <= rank) {
                        path_idx += 1;
                    } else {
                        break;
                    }
                }
                path_v = path.get(path_idx).cloned().flatten();
            }
            l.g.set_parent(&v, path_v.as_ref());
            match l.g.first_successor(&v) {
                Some(w) => v = w,
                None => break,
            }
        }
    }
}

fn find_path(
    g: &LGraph,
    nums: &std::collections::HashMap<Id, (f64, f64)>,
    v: &Id,
    w: &Id,
) -> (Vec<Option<Id>>, Option<Id>) {
    let (vl, vm) = nums[v];
    let (wl, wm) = nums[w];
    let low = vl.min(wl);
    let lim = vm.max(wm);
    let mut v_path = Vec::new();
    let mut parent = Some(v.clone());
    loop {
        parent = parent.and_then(|p| g.parent(&p));
        v_path.push(parent.clone());
        match &parent {
            Some(p) => {
                let (pl, pm) = nums[p];
                if !(pl > low || lim > pm) {
                    break;
                }
            }
            None => break,
        }
    }
    let lca = parent;
    let mut w_path = Vec::new();
    let mut parent = Some(w.clone());
    loop {
        parent = parent.and_then(|p| g.parent(&p));
        if parent == lca {
            break;
        }
        w_path.push(parent.clone());
        if parent.is_none() {
            break;
        }
    }
    w_path.reverse();
    v_path.extend(w_path);
    (v_path, lca)
}

fn postorder_nums(g: &LGraph) -> std::collections::HashMap<Id, (f64, f64)> {
    fn dfs(g: &LGraph, v: &Id, lim: &mut f64, out: &mut std::collections::HashMap<Id, (f64, f64)>) {
        let low = *lim;
        for c in g.children(Some(v)) {
            dfs(g, &c, lim, out);
        }
        out.insert(v.clone(), (low, *lim));
        *lim += 1.0;
    }
    let mut out = Default::default();
    let mut lim = 0.0;
    for v in g.children(None) {
        dfs(g, &v, &mut lim, &mut out);
    }
    out
}

fn add_border_segments(l: &mut L) {
    fn dfs(l: &mut L, v: &Id) {
        for c in l.g.children(Some(v)) {
            dfs(l, &c);
        }
        let n = l.g.n(v);
        if let (Some(min), Some(max)) = (n.min_rank, n.max_rank) {
            let len = index_of(max + 1.0).unwrap_or(0);
            l.g.n_mut(v).border_left = Some(vec![None; len]);
            l.g.n_mut(v).border_right = Some(vec![None; len]);
            let mut rank = min;
            while rank < max + 1.0 {
                add_border(l, BorderType::Left, "_bl", v, rank);
                add_border(l, BorderType::Right, "_br", v, rank);
                rank += 1.0;
            }
        }
    }
    fn add_border(l: &mut L, side: BorderType, prefix: &str, sg: &Id, rank: f64) {
        let label = NodeLabel {
            rank: Some(rank),
            border_type: Some(side),
            ..NodeLabel::default()
        };
        let r = rank as usize;
        let list = |n: &NodeLabel| match side {
            BorderType::Left => n.border_left.clone().unwrap_or_default(),
            BorderType::Right => n.border_right.clone().unwrap_or_default(),
        };
        let prev = r
            .checked_sub(1)
            .and_then(|p| list(l.g.n(sg)).get(p).cloned().flatten());
        let curr = l.add_dummy_node(Dummy::Border, label, prefix);
        let n = l.g.n_mut(sg);
        let arr = match side {
            BorderType::Left => n.border_left.get_or_insert_with(Vec::new),
            BorderType::Right => n.border_right.get_or_insert_with(Vec::new),
        };
        if arr.len() <= r {
            arr.resize(r + 1, None);
        }
        arr[r] = Some(curr.clone());
        l.g.set_parent(&curr, Some(sg));
        if let Some(prev) = prev {
            l.g.set_edge(&prev, &curr, None, Some(EdgeLabel::weight_only(1.0)));
        }
    }
    for v in l.g.children(None) {
        dfs(l, &v);
    }
}

fn insert_self_edges(l: &mut L) {
    let layers = build_layer_matrix(&l.g, |n| n);
    for layer in layers {
        let mut shift = 0.0;
        for (i, v) in layer.iter().enumerate() {
            let i = i as f64;
            let node = l.g.n_mut(v);
            node.order = Some(i + shift);
            let rank = node.rank;
            let self_edges = std::mem::take(&mut node.self_edges);
            for (e, label) in self_edges {
                shift += 1.0;
                let attrs = NodeLabel {
                    width: label.width,
                    height: label.height,
                    rank,
                    order: Some(i + shift),
                    e: Some(e),
                    label: Some(Box::new(label)),
                    ..NodeLabel::default()
                };
                l.add_dummy_node(Dummy::SelfEdge, attrs, "_se");
            }
        }
    }
}

fn position_self_edges(l: &mut L) {
    for v in l.g.nodes() {
        let node = l.g.n(&v);
        if node.dummy != Some(Dummy::SelfEdge) {
            continue;
        }
        let e = node.e.clone().unwrap();
        let (nx, ny) = (node.x, node.y);
        let self_node = l.g.n(&e.v);
        let x = self_node.x + self_node.width / 2.0;
        let y = self_node.y;
        let dx = nx - x;
        let dy = self_node.height / 2.0;
        let mut label = *l.g.n_mut(&v).label.take().unwrap();
        label.points = Some(vec![
            Point {
                x: x + (2.0 * dx) / 3.0,
                y: y - dy,
            },
            Point {
                x: x + (5.0 * dx) / 6.0,
                y: y - dy,
            },
            Point { x: x + dx, y },
            Point {
                x: x + (5.0 * dx) / 6.0,
                y: y + dy,
            },
            Point {
                x: x + (2.0 * dx) / 3.0,
                y: y + dy,
            },
        ]);
        label.x = Some(nx);
        label.y = Some(ny);
        l.g.set_edge_obj(&e, Some(label));
        l.g.remove_node(&v);
    }
}

fn remove_border_nodes(l: &mut L) {
    for v in l.g.nodes() {
        if !l.is_compound_node(&v) {
            continue;
        }
        let n = l.g.n(&v);
        let last =
            |a: &Option<Vec<Option<Id>>>| a.as_ref().and_then(|a| a.last().cloned().flatten());
        let (Some(t), Some(b), Some(lf), Some(rt)) = (
            n.border_top.clone(),
            n.border_bottom.clone(),
            last(&n.border_left),
            last(&n.border_right),
        ) else {
            continue;
        };
        let (t, b, lf, rt) = (l.g.n(&t).y, l.g.n(&b).y, l.g.n(&lf).x, l.g.n(&rt).x);
        let n = l.g.n_mut(&v);
        n.width = (rt - lf).abs();
        n.height = (b - t).abs();
        n.x = lf + n.width / 2.0;
        n.y = t + n.height / 2.0;
    }
    for v in l.g.nodes() {
        if l.g.n(&v).dummy == Some(Dummy::Border) {
            l.g.remove_node(&v);
        }
    }
}

fn fixup_edge_label_coords(l: &mut L) {
    for e in l.g.edges() {
        let edge = l.g.e_mut(&e);
        let Some(x) = edge.x else { continue };
        let pos = edge.labelpos.as_deref();
        if pos == Some("l") || pos == Some("r") {
            edge.width -= edge.labeloffset;
        }
        match pos {
            Some("l") => edge.x = Some(x - (edge.width / 2.0 + edge.labeloffset)),
            Some("r") => edge.x = Some(x + (edge.width / 2.0 + edge.labeloffset)),
            _ => {}
        }
    }
}

fn swap_width_height(l: &mut L) {
    for v in l.g.nodes() {
        let n = l.g.n_mut(&v);
        std::mem::swap(&mut n.width, &mut n.height);
    }
    for e in l.g.edges() {
        let ed = l.g.e_mut(&e);
        std::mem::swap(&mut ed.width, &mut ed.height);
    }
}

fn coordinate_adjust(l: &mut L) {
    let d = l.gl.rankdir.to_lowercase();
    if d == "lr" || d == "rl" {
        swap_width_height(l);
    }
}

fn coordinate_undo(l: &mut L) {
    let d = l.gl.rankdir.to_lowercase();
    if d == "bt" || d == "rl" {
        for v in l.g.nodes() {
            let n = l.g.n_mut(&v);
            n.y = -n.y;
        }
        for e in l.g.edges() {
            let ed = l.g.e_mut(&e);
            for p in ed.points.iter_mut().flatten() {
                p.y = -p.y;
            }
            if let Some(y) = ed.y {
                ed.y = Some(-y);
            }
        }
    }
    if d == "lr" || d == "rl" {
        for v in l.g.nodes() {
            let n = l.g.n_mut(&v);
            std::mem::swap(&mut n.x, &mut n.y);
        }
        for e in l.g.edges() {
            let ed = l.g.e_mut(&e);
            for p in ed.points.iter_mut().flatten() {
                std::mem::swap(&mut p.x, &mut p.y);
            }
            if let Some(x) = ed.x {
                ed.x = Some(ed.y.unwrap_or(f64::NAN));
                ed.y = Some(x);
            }
        }
        swap_width_height(l);
    }
}

fn translate_graph(l: &mut L) {
    let (mut min_x, mut max_x, mut min_y, mut max_y) = (f64::INFINITY, 0.0, f64::INFINITY, 0.0);
    let or0 = |m: Option<f64>| m.filter(|&m| truthy(m)).unwrap_or(0.0);
    let margin_x = or0(l.gl.marginx);
    let margin_y = or0(l.gl.marginy);
    let mut extremes = |x: f64, y: f64, w: f64, h: f64| {
        min_x = jmin(min_x, x - w / 2.0);
        max_x = jmax(max_x, x + w / 2.0);
        min_y = jmin(min_y, y - h / 2.0);
        max_y = jmax(max_y, y + h / 2.0);
    };
    for (_, n) in l.g.node_iter() {
        extremes(n.x, n.y, n.width, n.height);
    }
    for (_, e) in l.g.edge_iter() {
        if let Some(x) = e.x {
            extremes(x, e.y.unwrap_or(f64::NAN), e.width, e.height);
        }
    }
    min_x -= margin_x;
    min_y -= margin_y;
    for v in l.g.nodes() {
        let n = l.g.n_mut(&v);
        n.x -= min_x;
        n.y -= min_y;
    }
    for e in l.g.edges() {
        let ed = l.g.e_mut(&e);
        for p in ed.points.iter_mut().flatten() {
            p.x -= min_x;
            p.y -= min_y;
        }
        if let Some(x) = ed.x {
            ed.x = Some(x - min_x);
        }
        if let Some(y) = ed.y {
            ed.y = Some(y - min_y);
        }
    }
    l.gl.width = max_x - min_x + margin_x;
    l.gl.height = max_y - min_y + margin_y;
}

/// `util.intersectRect`.
fn intersect_rect(rect: &NodeLabel, point: Point) -> Result<Point, String> {
    let (x, y) = (rect.x, rect.y);
    let dx = point.x - x;
    let dy = point.y - y;
    let mut w = rect.width / 2.0;
    let mut h = rect.height / 2.0;
    if !truthy(dx) && !truthy(dy) {
        return Err("Not possible to find intersection inside of the rectangle".into());
    }
    let (sx, sy);
    if dy.abs() * w > dx.abs() * h {
        if dy < 0.0 {
            h = -h;
        }
        sx = (h * dx) / dy;
        sy = h;
    } else {
        if dx < 0.0 {
            w = -w;
        }
        sx = w;
        sy = (w * dy) / dx;
    }
    Ok(Point {
        x: x + sx,
        y: y + sy,
    })
}

fn assign_node_intersects(l: &mut L) -> Result<(), String> {
    for e in l.g.edges() {
        let nv = l.g.n(&e.v);
        let nw = l.g.n(&e.w);
        let edge = l.g.e(&e);
        let (p1, p2, mut points) = match &edge.points {
            None => (
                Point { x: nw.x, y: nw.y },
                Point { x: nv.x, y: nv.y },
                Vec::new(),
            ),
            Some(p) => {
                let (Some(&a), Some(&b)) = (p.first(), p.last()) else {
                    return Err("dagre: empty edge points".into());
                };
                (a, b, p.clone())
            }
        };
        let start = intersect_rect(nv, p1)?;
        let end = intersect_rect(nw, p2)?;
        points.insert(0, start);
        points.push(end);
        l.g.e_mut(&e).points = Some(points);
    }
    Ok(())
}

fn reverse_points_for_reversed_edges(l: &mut L) {
    for e in l.g.edges() {
        let ed = l.g.e_mut(&e);
        if ed.reversed {
            if let Some(p) = ed.points.as_mut() {
                p.reverse();
            }
        }
    }
}
