//! The phases' graph view and helpers: `helpers.ts` (`toGraphView`), `phase0.helpers.ts`,
//! `phase2.options.ts` and `phase1.cycles.ts`.

use std::collections::VecDeque;
use std::rc::Rc;

use super::lanes::LaneModel;
use super::{by_code_unit, js_lt, js_sort, Data};
use crate::grid::hash::{HashMap, HashSet};

/// A node id in the phases (shared, so the many maps and lists clone it cheaply).
pub(crate) type Id = Rc<str>;

/// What `nodeById` holds for an id: a data node, or a placeholder (`isDummy`, no size).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GNode {
    Data(usize),
    Dummy,
}

/// A graph edge: `{ id, src, dst, ref }`, `ref` being the data edge's index.
#[derive(Clone, Debug)]
pub(crate) struct GEdge {
    pub id: Id,
    pub src: Id,
    pub dst: Id,
    pub rf: usize,
}

/// `GraphLike`. `keys` is `nodeById`'s insertion order, which `normalizeGraph` turns into
/// the node list.
#[derive(Clone, Debug, Default)]
pub(crate) struct Graph {
    pub nodes: Vec<Id>,
    pub edges: Vec<GEdge>,
    pub node_by_id: HashMap<Id, GNode>,
    pub keys: Vec<Id>,
}

/// Each node's layer (`rankOf`).
pub(crate) type Ranks = HashMap<Id, i64>;

/// The phases' coordinates (`{ x, y }` records).
#[derive(Clone, Debug, Default)]
pub(crate) struct Coords {
    pub x: HashMap<Id, f64>,
    pub y: HashMap<Id, f64>,
}

impl Graph {
    /// `toGraphView`.
    pub fn view(data: &Data) -> Graph {
        let mut node_by_id: HashMap<Id, GNode> =
            HashMap::with_capacity_and_hasher(data.nodes.len(), Default::default());
        let mut keys: Vec<Id> = Vec::with_capacity(data.nodes.len());
        for (i, n) in data.nodes.iter().enumerate() {
            if n.is_edge_label {
                continue;
            }
            if let Some(slot) = node_by_id.get_mut(n.id.as_str()) {
                *slot = GNode::Data(i);
            } else {
                let id: Id = n.id.as_str().into();
                keys.push(id.clone());
                node_by_id.insert(id, GNode::Data(i));
            }
        }
        let intern = |s: &str| -> Id {
            node_by_id
                .get_key_value(s)
                .map_or_else(|| Rc::from(s), |(k, _)| k.clone())
        };
        let mut edges = Vec::new();
        for (i, e) in data.edges.iter().enumerate() {
            if e.start.is_empty() || e.end.is_empty() || e.is_layout_only || e.start == e.end {
                continue;
            }
            edges.push(GEdge {
                id: e.id.as_str().into(),
                src: intern(&e.start),
                dst: intern(&e.end),
                rf: i,
            });
        }
        let mut nodes: Vec<Id> = Vec::with_capacity(keys.len());
        let all: Vec<usize> = (0..data.nodes.len())
            .filter(|&i| !data.nodes[i].is_edge_label)
            .collect();
        for &i in all.iter().rev() {
            if data.nodes[i].is_group {
                nodes.push(intern(&data.nodes[i].id));
            }
        }
        for &i in &all {
            if !data.nodes[i].is_group {
                nodes.push(intern(&data.nodes[i].id));
            }
        }
        Graph {
            nodes,
            edges,
            node_by_id,
            keys,
        }
    }

    /// `normalizeGraph`: the nodes in `nodeById` order, the edges between known nodes once.
    pub fn normalize(&self) -> Graph {
        let mut seen: HashSet<String> =
            HashSet::with_capacity_and_hasher(self.edges.len(), Default::default());
        let mut edges = Vec::with_capacity(self.edges.len());
        for e in &self.edges {
            if !self.node_by_id.contains_key(&e.src) || !self.node_by_id.contains_key(&e.dst) {
                continue;
            }
            if seen.insert(format!("{}:{}->{}", e.id, e.src, e.dst)) {
                edges.push(e.clone());
            }
        }
        Graph {
            nodes: self.keys.clone(),
            edges,
            node_by_id: self.node_by_id.clone(),
            keys: self.keys.clone(),
        }
    }

    pub fn is_group(&self, data: &Data, id: &str) -> bool {
        matches!(self.node_by_id.get(id), Some(GNode::Data(i)) if data.nodes[*i].is_group)
    }

    pub fn is_dummy(&self, data: &Data, id: &str) -> bool {
        match self.node_by_id.get(id) {
            Some(GNode::Dummy) => true,
            Some(GNode::Data(i)) => data.nodes[*i].is_dummy,
            None => false,
        }
    }

    /// The data node behind `id`, if any.
    pub fn data_node<'a>(&self, data: &'a Data, id: &str) -> Option<&'a super::Node> {
        match self.node_by_id.get(id) {
            Some(GNode::Data(i)) => Some(&data.nodes[*i]),
            _ => None,
        }
    }

    /// The edges into each node (`incoming`), in edge order.
    pub fn incoming_index(&self) -> HashMap<Id, Vec<usize>> {
        let mut m: HashMap<Id, Vec<usize>> =
            HashMap::with_capacity_and_hasher(self.nodes.len(), Default::default());
        for (i, e) in self.edges.iter().enumerate() {
            m.entry(e.dst.clone()).or_default().push(i);
        }
        m
    }

    /// The edges out of each node (`outgoing`), in edge order.
    pub fn outgoing_index(&self) -> HashMap<Id, Vec<usize>> {
        let mut m: HashMap<Id, Vec<usize>> =
            HashMap::with_capacity_and_hasher(self.nodes.len(), Default::default());
        for (i, e) in self.edges.iter().enumerate() {
            m.entry(e.src.clone()).or_default().push(i);
        }
        m
    }
}

/// `createTopLaneResolver` / `buildTopLaneMap`: each graph node's lane.
pub(crate) struct TopLanes {
    map: HashMap<Id, Option<Id>>,
}

impl TopLanes {
    pub fn new(g: &Graph, data: &Data) -> TopLanes {
        let model = LaneModel::new(&data.nodes);
        let mut lane_ids: HashMap<&str, Id> = HashMap::default();
        let mut map = HashMap::with_capacity_and_hasher(g.nodes.len(), Default::default());
        for id in &g.nodes {
            let lane = model
                .lane_id_of(id)
                .map(|l| lane_ids.entry(l).or_insert_with(|| Rc::from(l)).clone());
            map.insert(id.clone(), lane);
        }
        TopLanes { map }
    }

    pub fn of(&self, id: &str) -> Option<&Id> {
        self.map.get(id).and_then(|l| l.as_ref())
    }
}

/// `buildTopLaneOrder`: the lanes, last declared first (groups come reversed).
pub(crate) fn build_top_lane_order(data: &Data) -> Vec<String> {
    let model = LaneModel::new(&data.nodes);
    let mut seen = HashSet::default();
    let mut ids: Vec<String> = Vec::new();
    for n in &data.nodes {
        if model.is_lane(&n.id) && seen.insert(n.id.as_str()) {
            ids.push(n.id.clone());
        }
    }
    ids.reverse();
    ids
}

/// `resolveTopLaneOrder`.
pub(crate) fn resolve_top_lane_order(data: &Data, preferred: Option<&[String]>) -> Vec<String> {
    let source = build_top_lane_order(data);
    let Some(preferred) = preferred.filter(|p| !p.is_empty()) else {
        return source;
    };
    let source_ids: HashSet<&str> = source.iter().map(String::as_str).collect();
    let mut seen: HashSet<&str> = HashSet::default();
    let mut resolved = Vec::new();
    for lane in preferred {
        if !source_ids.contains(lane.as_str()) || !seen.insert(lane.as_str()) {
            continue;
        }
        resolved.push(lane.clone());
    }
    for lane in &source {
        if !seen.contains(lane.as_str()) {
            resolved.push(lane.clone());
        }
    }
    resolved
}

/// `buildSuccessorMap`, sorted by code unit (`buildSortedSuccessorMap`).
fn sorted_successors(g: &Graph) -> HashMap<Id, Vec<Id>> {
    let mut succs: HashMap<Id, Vec<Id>> =
        HashMap::with_capacity_and_hasher(g.nodes.len(), Default::default());
    for v in &g.nodes {
        succs.insert(v.clone(), Vec::new());
    }
    for e in &g.edges {
        succs.entry(e.src.clone()).or_default().push(e.dst.clone());
    }
    for list in succs.values_mut() {
        js_sort(list, |a, b| by_code_unit(a, b));
    }
    succs
}

/// `buildInDegreeMap`, in node order.
fn in_degrees(g: &Graph) -> (Vec<Id>, HashMap<Id, i64>) {
    let mut order: Vec<Id> = Vec::with_capacity(g.nodes.len());
    let mut indeg: HashMap<Id, i64> =
        HashMap::with_capacity_and_hasher(g.nodes.len(), Default::default());
    for v in &g.nodes {
        if indeg.insert(v.clone(), 0).is_none() {
            order.push(v.clone());
        }
    }
    for e in &g.edges {
        if !indeg.contains_key(&e.dst) {
            order.push(e.dst.clone());
        }
        *indeg.entry(e.dst.clone()).or_insert(0) += 1;
    }
    (order, indeg)
}

/// `sortedZeroInDegreeNodes`.
fn sorted_zero_in_degree(
    g: &Graph,
    data: &Data,
    order: &[Id],
    indeg: &HashMap<Id, i64>,
) -> Vec<Id> {
    let mut sorted: Vec<Id> = order.iter().filter(|v| indeg[*v] == 0).cloned().collect();
    js_sort(&mut sorted, |a, b| by_code_unit(a, b));
    let mut linked: HashSet<&str> =
        HashSet::with_capacity_and_hasher(g.edges.len() * 2, Default::default());
    for e in &g.edges {
        linked.insert(&e.src);
        linked.insert(&e.dst);
    }
    let unconnected_of = |id: &str| !linked.contains(id) && !g.is_group(data, id);
    let unconnected: Vec<Id> = order
        .iter()
        .filter(|v| indeg[*v] == 0 && unconnected_of(v))
        .cloned()
        .collect();
    let mut next = 0;
    sorted
        .into_iter()
        .map(|id| {
            if unconnected_of(&id) {
                next += 1;
                unconnected[next - 1].clone()
            } else {
                id
            }
        })
        .collect()
}

/// `topoSortIfAcyclic`: Kahn's order, the ready nodes kept sorted by code unit.
pub(crate) fn topo_sort_if_acyclic(g: &Graph, data: &Data) -> Option<Vec<Id>> {
    let (order0, mut indeg) = in_degrees(g);
    let mut queue: VecDeque<Id> = sorted_zero_in_degree(g, data, &order0, &indeg).into();
    let adj = sorted_successors(g);
    let mut order = Vec::with_capacity(g.nodes.len());
    while let Some(u) = queue.pop_front() {
        if let Some(list) = adj.get(&u) {
            for v in list {
                let d = indeg.entry(v.clone()).or_insert(0);
                *d -= 1;
                if *d == 0 {
                    let mut i = 0;
                    while i < queue.len() && js_lt(&queue[i], v) {
                        i += 1;
                    }
                    queue.insert(i, v.clone());
                }
            }
        }
        order.push(u);
    }
    (order.len() == g.nodes.len()).then_some(order)
}

/// `topoSortByGenerationIfAcyclic` (`phase2.laneAwareCompact.ts`).
pub(crate) fn topo_sort_by_generation(g: &Graph, data: &Data) -> Option<Vec<Id>> {
    let (order0, mut indeg) = in_degrees(g);
    let adj = sorted_successors(g);
    let mut frontier = sorted_zero_in_degree(g, data, &order0, &indeg);
    let mut order = Vec::with_capacity(g.nodes.len());
    while !frontier.is_empty() {
        let mut next = Vec::new();
        for u in frontier {
            if let Some(list) = adj.get(&u) {
                for v in list {
                    let d = indeg.entry(v.clone()).or_insert(0);
                    *d -= 1;
                    if *d == 0 {
                        next.push(v.clone());
                    }
                }
            }
            order.push(u);
        }
        js_sort(&mut next, |a, b| by_code_unit(a, b));
        frontier = next;
    }
    (order.len() == g.nodes.len()).then_some(order)
}

/// `[...g.nodes].sort()`.
pub(crate) fn sorted_nodes(g: &Graph) -> Vec<Id> {
    let mut v = g.nodes.clone();
    js_sort(&mut v, |a, b| by_code_unit(a, b));
    v
}

/// `buildLayersFromRanks`.
pub(crate) fn layers_from_ranks(
    g: &Graph,
    data: &Data,
    order: &[Id],
    rank_of: &Ranks,
    skip_groups: bool,
) -> Vec<Vec<Id>> {
    let mut max_rank = 0;
    for v in &g.nodes {
        if skip_groups && g.is_group(data, v) {
            continue;
        }
        max_rank = max_rank.max(rank_of.get(v).copied().unwrap_or(0));
    }
    let mut layers: Vec<Vec<Id>> = vec![Vec::new(); max_rank as usize + 1];
    for v in order {
        if skip_groups && g.is_group(data, v) {
            continue;
        }
        let r = rank_of.get(v).copied().unwrap_or(0).max(0) as usize;
        if r < layers.len() {
            layers[r].push(v.clone());
        }
    }
    layers
}

/// `countInversions`.
pub(crate) fn count_inversions(values: &mut [i64]) -> i64 {
    fn count(values: &mut [i64], tmp: &mut [i64]) -> i64 {
        let n = values.len();
        if n <= 1 {
            return 0;
        }
        let mid = n >> 1;
        let mut inv = {
            let (a, b) = values.split_at_mut(mid);
            let (ta, tb) = tmp.split_at_mut(mid);
            count(a, ta) + count(b, tb)
        };
        let (mut i, mut j, mut k) = (0, mid, 0);
        while i < mid || j < n {
            if j >= n || (i < mid && values[i] <= values[j]) {
                tmp[k] = values[i];
                i += 1;
            } else {
                tmp[k] = values[j];
                j += 1;
                inv += (mid - i) as i64;
            }
            k += 1;
        }
        values.copy_from_slice(&tmp[..n]);
        inv
    }
    let mut tmp = vec![0; values.len()];
    count(values, &mut tmp)
}

/// `removeCycles_DFS`: reverses the edges a depth-first walk finds closing a cycle.
pub(crate) fn remove_cycles(g0: &Graph) -> Graph {
    let gn = g0.normalize();
    let mut adj: HashMap<Id, Vec<usize>> =
        HashMap::with_capacity_and_hasher(gn.nodes.len(), Default::default());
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
                by_code_unit(&a.id, &b.id)
            } else {
                by_code_unit(&a.dst, &b.dst)
            }
        });
    }
    let mut color: HashMap<Id, u8> = gn.nodes.iter().map(|v| (v.clone(), 0)).collect();
    let mut indeg: HashMap<&str, i64> = HashMap::default();
    for e in &gn.edges {
        *indeg.entry(&e.dst).or_insert(0) += 1;
    }
    let deg = |v: &str| indeg.get(v).copied().unwrap_or(0);
    let seeds: Vec<Id> = gn
        .nodes
        .iter()
        .filter(|v| deg(v) == 0)
        .chain(gn.nodes.iter().filter(|v| deg(v) != 0))
        .cloned()
        .collect();
    let mut reversed: HashSet<usize> = HashSet::default();
    let empty: Vec<usize> = Vec::new();
    for seed in seeds {
        if color.get(&seed).copied().unwrap_or(0) != 0 {
            continue;
        }
        color.insert(seed.clone(), 1);
        let mut stack: Vec<(Id, usize)> = vec![(seed, 0)];
        while let Some((u, k)) = stack.last().cloned() {
            let list = adj.get(&u).unwrap_or(&empty);
            if k >= list.len() {
                color.insert(u, 2);
                stack.pop();
                continue;
            }
            stack.last_mut().expect("frame").1 += 1;
            let e = list[k];
            let v = gn.edges[e].dst.clone();
            match color.get(&v).copied().unwrap_or(0) {
                0 => {
                    color.insert(v.clone(), 1);
                    stack.push((v, 0));
                }
                1 => {
                    reversed.insert(e);
                }
                _ => {}
            }
        }
    }
    let keys: HashSet<String> = reversed
        .iter()
        .map(|&i| {
            let e = &gn.edges[i];
            format!("{}:{}->{}", e.id, e.src, e.dst)
        })
        .collect();
    let edges = gn
        .edges
        .iter()
        .map(|e| {
            if !keys.is_empty() && keys.contains(&format!("{}:{}->{}", e.id, e.src, e.dst)) {
                GEdge {
                    id: e.id.clone(),
                    src: e.dst.clone(),
                    dst: e.src.clone(),
                    rf: e.rf,
                }
            } else {
                e.clone()
            }
        })
        .collect();
    Graph {
        nodes: gn.nodes.clone(),
        edges,
        node_by_id: gn.node_by_id.clone(),
        keys: gn.keys.clone(),
    }
}
