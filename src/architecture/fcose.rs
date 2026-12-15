//! The CoSE part of cytoscape-fcose 2.2.0 (with cose-base 2.2.0 and
//! layout-base 2.0.1), as Mermaid's architecture renderer runs it: quality
//! `proof`, incremental (`randomize: false`), no tiling, with alignment and
//! relative placement constraints. The arithmetic follows the JavaScript
//! sources operation by operation so that positions come out bit for bit.

use std::collections::{HashMap, HashSet};

/// `Integer.MAX_VALUE` of layout-base.
const INT_MAX: f64 = 2_147_483_647.0;
const SIMPLE_NODE_SIZE: f64 = 40.0;
const EMPTY_COMPOUND_NODE_SIZE: f64 = 40.0;
const GRAPH_MARGIN: f64 = 15.0;
const CONVERGENCE_CHECK_PERIOD: u32 = 100;
const GRID_CALCULATION_CHECK_PERIOD: u32 = 10;

/// FDLayout's repulsion grid: its cells (none when the graph spread over
/// too many of them), plus the nodes with their cell ranges, which find the
/// same neighbours in the same order when scanning cells would cost more.
#[derive(Default)]
struct Grid {
    cells: Option<Vec<Vec<Vec<usize>>>>,
    size: (i64, i64),
    members: Vec<(usize, (i64, i64, i64, i64))>,
}
const MAX_NODE_DISPLACEMENT_INCREMENTAL: f64 = 100.0;
const COOLING_FACTOR_INCREMENTAL: f64 = 0.3;
const GRAVITY: f64 = 0.25;
const COMPOUND_GRAVITY: f64 = 1.0;
const GRAVITY_RANGE: f64 = 3.8;
const COMPOUND_GRAVITY_RANGE: f64 = 1.5;
const NESTING_FACTOR: f64 = 0.1;
const NODE_REPULSION: f64 = 4500.0;

/// Mermaid's `withSeededRandom`: mulberry32 in place of `Math.random`.
pub(super) struct Mulberry32(u32);

impl Mulberry32 {
    pub(super) fn new(seed: u32) -> Self {
        Self(seed)
    }

    pub(super) fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x6d2b_79f5);
        let mut t = self.0;
        t = (t ^ (t >> 15)).wrapping_mul(t | 1);
        t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
        f64::from(t ^ (t >> 14)) / 4_294_967_296.0
    }
}

/// A node handed to the layout, in cytoscape's element order.
pub(super) struct Input {
    pub id: String,
    pub parent: Option<usize>,
    /// Center position in cytoscape.
    pub x: f64,
    pub y: f64,
    /// `layoutDimensions` (outer width and height).
    pub w: f64,
    pub h: f64,
    /// The `padding` style, as `parseInt` reads it.
    pub padding: f64,
}

pub(super) struct InputEdge {
    pub source: usize,
    pub target: usize,
    pub ideal_length: f64,
    pub elasticity: f64,
}

#[derive(Clone, Debug)]
pub(super) enum Relative {
    Horizontal {
        left: String,
        right: String,
        gap: f64,
    },
    Vertical {
        top: String,
        bottom: String,
        gap: f64,
    },
}

#[derive(Default)]
pub(super) struct Constraints {
    pub vertical: Option<Vec<Vec<String>>>,
    pub horizontal: Option<Vec<Vec<String>>>,
    pub relative: Option<Vec<Relative>>,
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    fn right(&self) -> f64 {
        self.x + self.width
    }
    fn bottom(&self) -> f64 {
        self.y + self.height
    }
    pub(super) fn center_x(&self) -> f64 {
        self.x + self.width / 2.0
    }
    pub(super) fn center_y(&self) -> f64 {
        self.y + self.height / 2.0
    }
    fn intersects(&self, a: &Rect) -> bool {
        !(self.right() < a.x || self.bottom() < a.y || a.right() < self.x || a.bottom() < self.y)
    }
}

fn sign(v: f64) -> f64 {
    if v > 0.0 {
        1.0
    } else if v < 0.0 {
        -1.0
    } else {
        0.0
    }
}

struct Node {
    id: String,
    rect: Rect,
    owner: Option<usize>,
    child: Option<usize>,
    edges: Vec<usize>,
    padding: Option<f64>,
    estimated_size: f64,
    depth: f64,
    no_of_children: f64,
    spring: (f64, f64),
    repulsion: (f64, f64),
    gravitation: (f64, f64),
    displacement: (f64, f64),
    grid: (i64, i64, i64, i64),
    surrounding: Vec<usize>,
}

impl Node {
    fn new(id: String, rect: Rect, padding: Option<f64>) -> Self {
        Self {
            id,
            rect,
            owner: None,
            child: None,
            edges: Vec::new(),
            padding,
            estimated_size: f64::NAN,
            depth: f64::NAN,
            no_of_children: 1.0,
            spring: (0.0, 0.0),
            repulsion: (0.0, 0.0),
            gravitation: (0.0, 0.0),
            displacement: (0.0, 0.0),
            grid: (0, 0, 0, 0),
            surrounding: Vec::new(),
        }
    }
    fn set_center(&mut self, cx: f64, cy: f64) {
        self.rect.x = cx - self.rect.width / 2.0;
        self.rect.y = cy - self.rect.height / 2.0;
    }
}

struct Graph {
    parent: usize,
    nodes: Vec<usize>,
    edges: Vec<usize>,
    left: f64,
    right: f64,
    top: f64,
    bottom: f64,
    estimated_size: f64,
    connected: bool,
}

struct Edge {
    source: usize,
    target: usize,
    inter_graph: bool,
    ideal_length: f64,
    elasticity: f64,
    lca: usize,
    source_in_lca: usize,
    target_in_lca: usize,
    length: f64,
    length_x: f64,
    length_y: f64,
    overlapping: bool,
}

/// An insertion-ordered map with string keys, like a JavaScript `Map`.
struct OMap<V> {
    keys: Vec<String>,
    values: HashMap<String, V>,
}

impl<V> OMap<V> {
    fn new() -> Self {
        Self {
            keys: Vec::new(),
            values: HashMap::new(),
        }
    }
    fn has(&self, k: &str) -> bool {
        self.values.contains_key(k)
    }
    fn get(&self, k: &str) -> Option<&V> {
        self.values.get(k)
    }
    fn get_mut(&mut self, k: &str) -> Option<&mut V> {
        self.values.get_mut(k)
    }
    fn set(&mut self, k: &str, v: V) {
        if self.values.insert(k.to_string(), v).is_none() {
            self.keys.push(k.to_string());
        }
    }
}

/// An insertion-ordered string set, like a JavaScript `Set`.
#[derive(Clone, Default)]
struct OSet {
    items: Vec<String>,
    seen: HashSet<String>,
}

impl OSet {
    fn add(&mut self, s: &str) {
        if self.seen.insert(s.to_string()) {
            self.items.push(s.to_string());
        }
    }
    fn has(&self, s: &str) -> bool {
        self.seen.contains(s)
    }
}

#[derive(Clone)]
struct Adjacent {
    id: String,
    gap: f64,
    horizontal: bool,
}

#[derive(Clone)]
enum Side {
    Right(String, f64),
    Left(String, f64),
}

struct Layout {
    nodes: Vec<Node>,
    graphs: Vec<Graph>,
    edges: Vec<Edge>,
    /// The graph manager's graphs, in insertion order.
    gm_graphs: Vec<usize>,
    /// Inter-graph edges.
    gm_edges: Vec<usize>,
    root: usize,
    all_nodes: Vec<usize>,
    all_edges: Vec<usize>,
    gravity_nodes: Vec<usize>,
    constraints: Constraints,
    rng: Mulberry32,
    default_edge_length: f64,
    min_repulsion_dist: f64,
    ideal_edge_length: f64,
    cooling_factor: f64,
    initial_cooling_factor: f64,
    max_iterations: u32,
    total_iterations: u32,
    total_displacement: f64,
    old_total_displacement: f64,
    total_displacement_threshold: f64,
    repulsion_range: f64,
    max_node_displacement: f64,
    cooling_cycle: f64,
    max_cooling_cycle: f64,
    grid: Grid,
    id_to_node: HashMap<String, usize>,
    // relative placement state (RELAX_MOVEMENT_ON_CONSTRAINTS)
    dummy_vertical: OMap<Vec<String>>,
    dummy_horizontal: OMap<Vec<String>>,
    in_relative_h: Vec<String>,
    in_relative_v: Vec<String>,
    rel_map_h: OMap<Vec<Side>>,
    rel_map_v: OMap<Vec<Side>>,
    temp_h: OMap<f64>,
    temp_v: OMap<f64>,
}

/// Runs the layout. Returns the final rectangle of every input node
/// (`idToLNode`), before fcose relocates the component.
pub(super) fn run(
    inputs: &[Input],
    edges: &[InputEdge],
    constraints: Constraints,
    num_iter: f64,
    rng: Mulberry32,
) -> Vec<Rect> {
    // processEdges: the ideal edge length constant becomes the average.
    let mut total = 0.0;
    let mut count = 0.0;
    let mut layout = Layout {
        nodes: Vec::new(),
        graphs: Vec::new(),
        edges: Vec::new(),
        gm_graphs: Vec::new(),
        gm_edges: Vec::new(),
        root: 0,
        all_nodes: Vec::new(),
        all_edges: Vec::new(),
        gravity_nodes: Vec::new(),
        constraints,
        rng,
        default_edge_length: 50.0,
        min_repulsion_dist: 5.0,
        ideal_edge_length: 50.0,
        cooling_factor: COOLING_FACTOR_INCREMENTAL,
        initial_cooling_factor: COOLING_FACTOR_INCREMENTAL,
        max_iterations: num_iter as u32,
        total_iterations: 0,
        total_displacement: 0.0,
        old_total_displacement: 0.0,
        total_displacement_threshold: 0.0,
        repulsion_range: 0.0,
        max_node_displacement: MAX_NODE_DISPLACEMENT_INCREMENTAL,
        cooling_cycle: 0.0,
        max_cooling_cycle: 0.0,
        grid: Grid::default(),
        id_to_node: HashMap::new(),
        dummy_vertical: OMap::new(),
        dummy_horizontal: OMap::new(),
        in_relative_h: Vec::new(),
        in_relative_v: Vec::new(),
        rel_map_h: OMap::new(),
        rel_map_v: OMap::new(),
        temp_h: OMap::new(),
        temp_v: OMap::new(),
    };
    // addRoot
    let root_parent = layout.add_node(Node::new(String::new(), Rect::default(), None));
    let root = layout.new_graph(root_parent);
    layout.root = root;
    // processChildrenList
    let mut l_of = vec![usize::MAX; inputs.len()];
    let tops: Vec<usize> = (0..inputs.len())
        .filter(|&i| inputs[i].parent.is_none())
        .collect();
    layout.process_children(root, &tops, inputs, &mut l_of);
    // processEdges
    for e in edges {
        let (s, t) = (l_of[e.source], l_of[e.target]);
        if s == t || layout.edges_between(s, t) > 0 {
            continue;
        }
        layout.add_edge(s, t, e.ideal_length, e.elasticity);
        total += e.ideal_length;
        count += 1.0;
    }
    if count > 0.0 {
        layout.default_edge_length = total / count;
    }
    layout.min_repulsion_dist = layout.default_edge_length / 10.0;
    layout.run_layout();
    l_of.iter().map(|&i| layout.nodes[i].rect).collect()
}

impl Layout {
    fn add_node(&mut self, node: Node) -> usize {
        self.nodes.push(node);
        self.nodes.len() - 1
    }

    fn new_graph(&mut self, parent: usize) -> usize {
        self.graphs.push(Graph {
            parent,
            nodes: Vec::new(),
            edges: Vec::new(),
            left: f64::NAN,
            right: f64::NAN,
            top: f64::NAN,
            bottom: f64::NAN,
            estimated_size: f64::NAN,
            connected: false,
        });
        let g = self.graphs.len() - 1;
        self.gm_graphs.push(g);
        self.nodes[parent].child = Some(g);
        g
    }

    fn process_children(
        &mut self,
        graph: usize,
        children: &[usize],
        inputs: &[Input],
        l_of: &mut [usize],
    ) {
        for &c in children {
            let input = &inputs[c];
            let rect = Rect {
                x: input.x - input.w / 2.0,
                y: input.y - input.h / 2.0,
                width: input.w,
                height: input.h,
            };
            let n = self.add_node(Node::new(input.id.clone(), rect, Some(input.padding)));
            self.nodes[n].owner = Some(graph);
            self.graphs[graph].nodes.push(n);
            l_of[c] = n;
            self.id_to_node.insert(input.id.clone(), n);
            let grandchildren: Vec<usize> = (0..inputs.len())
                .filter(|&i| inputs[i].parent == Some(c))
                .collect();
            if !grandchildren.is_empty() {
                let g = self.new_graph(n);
                self.process_children(g, &grandchildren, inputs, l_of);
            }
        }
    }

    fn edges_between(&self, a: usize, b: usize) -> usize {
        self.nodes[a]
            .edges
            .iter()
            .filter(|&&e| self.edges[e].target == b || self.edges[e].source == b)
            .count()
    }

    fn add_edge(&mut self, s: usize, t: usize, ideal: f64, elasticity: f64) {
        let e = self.edges.len();
        let sg = self.nodes[s].owner.unwrap();
        let tg = self.nodes[t].owner.unwrap();
        self.edges.push(Edge {
            source: s,
            target: t,
            inter_graph: sg != tg,
            ideal_length: ideal,
            elasticity,
            lca: 0,
            source_in_lca: s,
            target_in_lca: t,
            length: 0.0,
            length_x: 0.0,
            length_y: 0.0,
            overlapping: false,
        });
        if sg == tg {
            self.graphs[sg].edges.push(e);
            self.nodes[s].edges.push(e);
            if t != s {
                self.nodes[t].edges.push(e);
            }
        } else {
            self.gm_edges.push(e);
            self.nodes[s].edges.push(e);
            self.nodes[t].edges.push(e);
        }
    }

    fn margin_of(&self, g: usize) -> f64 {
        let first = self.graphs[g].nodes[0];
        let parent = self.graphs[self.nodes[first].owner.unwrap()].parent;
        self.nodes[parent].padding.unwrap_or(GRAPH_MARGIN)
    }

    fn run_layout(&mut self) {
        // initParameters
        self.ideal_edge_length = if self.default_edge_length < 10.0 {
            10.0
        } else {
            self.default_edge_length
        };
        if self.graphs[self.root].nodes.is_empty() {
            return;
        }
        // includesInvalidEdge: Mermaid never links a node to its group.
        self.all_nodes = self
            .gm_graphs
            .iter()
            .flat_map(|&g| self.graphs[g].nodes.clone())
            .collect();
        self.all_edges = self
            .gm_graphs
            .iter()
            .flat_map(|&g| self.graphs[g].edges.clone())
            .chain(self.gm_edges.iter().copied())
            .collect();
        // classicLayout
        self.gravity_nodes = Vec::new();
        for gi in 0..self.gm_graphs.len() {
            let g = self.gm_graphs[gi];
            self.update_connected(g);
            if !self.graphs[g].connected {
                let nodes = self.graphs[g].nodes.clone();
                self.gravity_nodes.extend(nodes);
            }
        }
        for i in 0..self.all_nodes.len() {
            let n = self.all_nodes[i];
            self.nodes[n].no_of_children = self.no_of_children(n);
        }
        self.calc_lowest_common_ancestors();
        self.calc_inclusion_tree_depths(self.root, 1.0);
        self.graph_estimated_size(self.root);
        self.calc_ideal_edge_lengths();
        self.handle_constraints();
        self.init_constraint_variables();
        // initSpringEmbedder
        let s = self.all_nodes.len() as u32;
        self.max_node_displacement = MAX_NODE_DISPLACEMENT_INCREMENTAL;
        self.max_iterations = (s * 5).max(self.max_iterations);
        let per_node = (3.0 * self.default_edge_length) / 100.0;
        self.total_displacement_threshold = per_node * f64::from(s);
        self.repulsion_range = 2.0 * (0.0 + 1.0) * self.ideal_edge_length;
        self.cooling_cycle = 0.0;
        self.max_cooling_cycle =
            f64::from(self.max_iterations) / f64::from(CONVERGENCE_CHECK_PERIOD);
        // runSpringEmbedder
        while !self.tick() {}
        self.update_bounds_graph(self.root, true);
    }

    fn with_children(&self, n: usize, out: &mut Vec<usize>, seen: &mut HashSet<usize>) {
        if seen.insert(n) {
            out.push(n);
        }
        if let Some(c) = self.nodes[n].child {
            for &child in &self.graphs[c].nodes {
                self.with_children(child, out, seen);
            }
        }
    }

    fn other_end_in_graph(&self, e: usize, node: usize, graph: usize) -> Option<usize> {
        let edge = &self.edges[e];
        let mut other = if edge.source == node {
            edge.target
        } else {
            edge.source
        };
        loop {
            let owner = self.nodes[other].owner.unwrap();
            if owner == graph {
                return Some(other);
            }
            if owner == self.root {
                return None;
            }
            other = self.graphs[owner].parent;
        }
    }

    fn update_connected(&mut self, g: usize) {
        if self.graphs[g].nodes.is_empty() {
            self.graphs[g].connected = true;
            return;
        }
        let mut queue = std::collections::VecDeque::new();
        let mut visited = HashSet::new();
        let mut order = Vec::new();
        let first = self.graphs[g].nodes[0];
        let mut kids = Vec::new();
        self.with_children(first, &mut kids, &mut HashSet::new());
        for k in kids {
            queue.push_back(k);
            if visited.insert(k) {
                order.push(k);
            }
        }
        while let Some(current) = queue.pop_front() {
            for i in 0..self.nodes[current].edges.len() {
                let e = self.nodes[current].edges[i];
                if let Some(nb) = self.other_end_in_graph(e, current, g) {
                    if !visited.contains(&nb) {
                        let mut kids = Vec::new();
                        self.with_children(nb, &mut kids, &mut HashSet::new());
                        for k in kids {
                            queue.push_back(k);
                            if visited.insert(k) {
                                order.push(k);
                            }
                        }
                    }
                }
            }
        }
        let n = self.graphs[g].nodes.len();
        self.graphs[g].connected = visited.len() >= n
            && order
                .iter()
                .filter(|&&v| self.nodes[v].owner == Some(g))
                .count()
                == n;
    }

    fn no_of_children(&self, n: usize) -> f64 {
        let mut count = 0.0;
        match self.nodes[n].child {
            None => count = 1.0,
            Some(c) => {
                for &child in &self.graphs[c].nodes {
                    count += self.no_of_children(child);
                }
            }
        }
        if count == 0.0 {
            1.0
        } else {
            count
        }
    }

    fn calc_lowest_common_ancestors(&mut self) {
        for i in 0..self.all_edges.len() {
            let e = self.all_edges[i];
            let source = self.edges[e].source;
            let target = self.edges[e].target;
            let mut lca = None;
            let mut source_in_lca = source;
            let mut target_in_lca = target;
            if source == target {
                self.edges[e].lca = self.nodes[source].owner.unwrap();
                continue;
            }
            let mut source_ancestor = self.nodes[source].owner.unwrap();
            while lca.is_none() {
                target_in_lca = target;
                let mut target_ancestor = self.nodes[target].owner.unwrap();
                while lca.is_none() {
                    if target_ancestor == source_ancestor {
                        lca = Some(target_ancestor);
                        break;
                    }
                    if target_ancestor == self.root {
                        break;
                    }
                    target_in_lca = self.graphs[target_ancestor].parent;
                    target_ancestor = self.nodes[target_in_lca].owner.unwrap();
                }
                if source_ancestor == self.root {
                    break;
                }
                if lca.is_none() {
                    source_in_lca = self.graphs[source_ancestor].parent;
                    source_ancestor = self.nodes[source_in_lca].owner.unwrap();
                }
            }
            let edge = &mut self.edges[e];
            edge.lca = lca.unwrap_or(self.root);
            edge.source_in_lca = source_in_lca;
            edge.target_in_lca = target_in_lca;
        }
    }

    fn calc_inclusion_tree_depths(&mut self, g: usize, depth: f64) {
        for i in 0..self.graphs[g].nodes.len() {
            let n = self.graphs[g].nodes[i];
            self.nodes[n].depth = depth;
            if let Some(c) = self.nodes[n].child {
                self.calc_inclusion_tree_depths(c, depth + 1.0);
            }
        }
    }

    fn graph_depth(&self, g: usize) -> f64 {
        if g == self.root {
            1.0
        } else {
            self.nodes[self.graphs[g].parent].depth
        }
    }

    fn node_estimated_size(&mut self, n: usize) -> f64 {
        match self.nodes[n].child {
            None => {
                let r = self.nodes[n].rect;
                self.nodes[n].estimated_size = (r.width + r.height) / 2.0;
            }
            Some(c) => {
                let size = self.graph_estimated_size(c);
                let node = &mut self.nodes[n];
                node.estimated_size = size;
                node.rect.width = size;
                node.rect.height = size;
            }
        }
        self.nodes[n].estimated_size
    }

    fn graph_estimated_size(&mut self, g: usize) -> f64 {
        let mut size = 0.0;
        for i in 0..self.graphs[g].nodes.len() {
            let n = self.graphs[g].nodes[i];
            size += self.node_estimated_size(n);
        }
        let count = self.graphs[g].nodes.len();
        self.graphs[g].estimated_size = if size == 0.0 {
            EMPTY_COMPOUND_NODE_SIZE
        } else {
            size / (count as f64).sqrt()
        };
        self.graphs[g].estimated_size
    }

    fn calc_ideal_edge_lengths(&mut self) {
        for i in 0..self.all_edges.len() {
            let e = self.all_edges[i];
            let edge = &self.edges[e];
            if !edge.inter_graph {
                continue;
            }
            let original = edge.ideal_length;
            let size_s = self.nodes[edge.source_in_lca].estimated_size;
            let size_t = self.nodes[edge.target_in_lca].estimated_size;
            let lca_depth = self.graph_depth(edge.lca);
            let depths = self.nodes[edge.source].depth + self.nodes[edge.target].depth;
            let edge = &mut self.edges[e];
            edge.ideal_length += size_s + size_t - 2.0 * SIMPLE_NODE_SIZE;
            edge.ideal_length += original * NESTING_FACTOR * (depths - 2.0 * lca_depth);
        }
    }

    // ---- constraint handling (ConstraintHandler.handleConstraints) ----

    fn handle_constraints(&mut self) {
        let mut node_indexes: HashMap<String, usize> = HashMap::new();
        let mut leaf_nodes = Vec::new();
        let mut xs = Vec::new();
        let mut ys = Vec::new();
        for &n in &self.all_nodes {
            let node = &self.nodes[n];
            if node.child.is_none() {
                node_indexes.insert(node.id.clone(), xs.len());
                xs.push(node.rect.center_x());
                ys.push(node.rect.center_y());
                leaf_nodes.push(n);
            }
        }
        // the dag of relative placement constraints
        let mut dag: OMap<Vec<Adjacent>> = OMap::new();
        if let Some(rel) = &self.constraints.relative {
            for c in rel {
                let (a, b, gap, horizontal) = match c {
                    Relative::Horizontal { left, right, gap } => (left, right, *gap, true),
                    Relative::Vertical { top, bottom, gap } => (top, bottom, *gap, false),
                };
                let adj = Adjacent {
                    id: b.clone(),
                    gap,
                    horizontal,
                };
                match dag.get_mut(a) {
                    Some(list) => list.push(adj),
                    None => dag.set(a, vec![adj]),
                }
                if !dag.has(b) {
                    dag.set(b, Vec::new());
                }
            }
        }
        let avg = |set: &OSet, coords: &[f64]| {
            let mut sum = 0.0;
            for id in &set.items {
                sum += coords[node_indexes[id]];
            }
            sum / set.items.len() as f64
        };
        if let Some(vertical) = &self.constraints.vertical {
            for list in vertical {
                let mut set = OSet::default();
                for id in list {
                    set.add(id);
                }
                let x = avg(&set, &xs);
                for id in &set.items {
                    xs[node_indexes[id]] = x;
                }
            }
        }
        if let Some(horizontal) = &self.constraints.horizontal {
            for list in horizontal {
                let mut set = OSet::default();
                for id in list {
                    set.add(id);
                }
                let y = avg(&set, &ys);
                for id in &set.items {
                    ys[node_indexes[id]] = y;
                }
            }
        }
        if self.constraints.relative.is_some() {
            let mut node_to_dummy_v: HashMap<String, String> = HashMap::new();
            let mut node_to_dummy_h: HashMap<String, String> = HashMap::new();
            let mut dummy_to_node_v: OMap<Vec<String>> = OMap::new();
            let mut dummy_to_node_h: OMap<Vec<String>> = OMap::new();
            let mut dummy_pos_v: HashMap<String, f64> = HashMap::new();
            let mut dummy_pos_h: HashMap<String, f64> = HashMap::new();
            if let Some(vertical) = &self.constraints.vertical {
                for (i, list) in vertical.iter().enumerate() {
                    let d = format!("dummy{i}");
                    dummy_to_node_v.set(&d, Vec::new());
                    for id in list {
                        node_to_dummy_v.insert(id.clone(), d.clone());
                        dummy_to_node_v.get_mut(&d).unwrap().push(id.clone());
                    }
                    dummy_pos_v.insert(d, xs[node_indexes[&list[0]]]);
                }
            }
            if let Some(horizontal) = &self.constraints.horizontal {
                for (i, list) in horizontal.iter().enumerate() {
                    let d = format!("dummy{i}");
                    dummy_to_node_h.set(&d, Vec::new());
                    for id in list {
                        node_to_dummy_h.insert(id.clone(), d.clone());
                        dummy_to_node_h.get_mut(&d).unwrap().push(id.clone());
                    }
                    dummy_pos_h.insert(d, ys[node_indexes[&list[0]]]);
                }
            }
            let mut dag_h: OMap<Vec<Adjacent>> = OMap::new();
            let mut dag_v: OMap<Vec<Adjacent>> = OMap::new();
            for key in &dag.keys {
                for adj in dag.get(key).unwrap() {
                    let (map, sub) = if adj.horizontal {
                        (&node_to_dummy_v, &mut dag_h)
                    } else {
                        (&node_to_dummy_h, &mut dag_v)
                    };
                    let source = map.get(key).cloned().unwrap_or_else(|| key.clone());
                    let target = match map.get(&adj.id) {
                        Some(d) => Adjacent {
                            id: d.clone(),
                            gap: adj.gap,
                            horizontal: adj.horizontal,
                        },
                        None => adj.clone(),
                    };
                    let tid = target.id.clone();
                    match sub.get_mut(&source) {
                        Some(list) => list.push(target),
                        None => sub.set(&source, vec![target]),
                    }
                    if !sub.has(&tid) {
                        sub.set(&tid, Vec::new());
                    }
                }
            }
            let sources = |dag: &OMap<Vec<Adjacent>>| {
                let undirected = dag_to_undirected(dag);
                let components = find_components(&undirected);
                let reversed = dag_to_reversed(dag);
                components
                    .iter()
                    .map(|c| {
                        c.iter()
                            .filter(|id| reversed.get(id).unwrap().is_empty())
                            .cloned()
                            .collect::<Vec<_>>()
                    })
                    .collect::<Vec<_>>()
            };
            let sources_h = sources(&dag_h);
            let sources_v = sources(&dag_v);
            let pos_h = find_position(&dag_h, &node_indexes, &xs, &dummy_pos_v, &sources_h);
            let pos_v = find_position(&dag_v, &node_indexes, &ys, &dummy_pos_h, &sources_v);
            for key in &pos_h.keys {
                let v = *pos_h.get(key).unwrap();
                match dummy_to_node_v.get(key) {
                    Some(list) => {
                        for id in list {
                            xs[node_indexes[id]] = v;
                        }
                    }
                    None => xs[node_indexes[key]] = v,
                }
            }
            for key in &pos_v.keys {
                let v = *pos_v.get(key).unwrap();
                match dummy_to_node_h.get(key) {
                    Some(list) => {
                        for id in list {
                            ys[node_indexes[id]] = v;
                        }
                    }
                    None => ys[node_indexes[key]] = v,
                }
            }
        }
        for (i, &n) in leaf_nodes.iter().enumerate() {
            self.nodes[n].set_center(xs[i], ys[i]);
        }
    }

    fn init_constraint_variables(&mut self) {
        let Some(rel) = self.constraints.relative.clone() else {
            return;
        };
        let mut node_to_dummy_v: HashMap<String, String> = HashMap::new();
        let mut node_to_dummy_h: HashMap<String, String> = HashMap::new();
        if let Some(vertical) = &self.constraints.vertical {
            for (i, list) in vertical.iter().enumerate() {
                let d = format!("dummy{i}");
                self.dummy_vertical.set(&d, Vec::new());
                for id in list {
                    node_to_dummy_v.insert(id.clone(), d.clone());
                    self.dummy_vertical.get_mut(&d).unwrap().push(id.clone());
                }
            }
        }
        if let Some(horizontal) = &self.constraints.horizontal {
            for (i, list) in horizontal.iter().enumerate() {
                let d = format!("dummy{i}");
                self.dummy_horizontal.set(&d, Vec::new());
                for id in list {
                    node_to_dummy_h.insert(id.clone(), d.clone());
                    self.dummy_horizontal.get_mut(&d).unwrap().push(id.clone());
                }
            }
        }
        for c in &rel {
            match c {
                Relative::Horizontal { left, right, gap } => {
                    let l = node_to_dummy_v
                        .get(left)
                        .cloned()
                        .unwrap_or_else(|| left.clone());
                    let r = node_to_dummy_v
                        .get(right)
                        .cloned()
                        .unwrap_or_else(|| right.clone());
                    for id in [&l, &r] {
                        if !self.in_relative_h.contains(id) {
                            self.in_relative_h.push(id.clone());
                            self.rel_map_h.set(id, Vec::new());
                            let x = self.center_x_of(id, true);
                            self.temp_h.set(id, x);
                        }
                    }
                    self.rel_map_h
                        .get_mut(&l)
                        .unwrap()
                        .push(Side::Right(r.clone(), *gap));
                    self.rel_map_h
                        .get_mut(&r)
                        .unwrap()
                        .push(Side::Left(l.clone(), *gap));
                }
                Relative::Vertical { top, bottom, gap } => {
                    let t = node_to_dummy_h
                        .get(top)
                        .cloned()
                        .unwrap_or_else(|| top.clone());
                    let b = node_to_dummy_h
                        .get(bottom)
                        .cloned()
                        .unwrap_or_else(|| bottom.clone());
                    for id in [&t, &b] {
                        if !self.in_relative_v.contains(id) {
                            self.in_relative_v.push(id.clone());
                            self.rel_map_v.set(id, Vec::new());
                            let y = self.center_x_of(id, false);
                            self.temp_v.set(id, y);
                        }
                    }
                    self.rel_map_v
                        .get_mut(&t)
                        .unwrap()
                        .push(Side::Right(b.clone(), *gap));
                    self.rel_map_v
                        .get_mut(&b)
                        .unwrap()
                        .push(Side::Left(t.clone(), *gap));
                }
            }
        }
    }

    /// The center of a node, or of the first node of an alignment dummy.
    fn center_x_of(&self, id: &str, horizontal: bool) -> f64 {
        let dummies = if horizontal {
            &self.dummy_vertical
        } else {
            &self.dummy_horizontal
        };
        let real = match dummies.get(id) {
            Some(list) => list[0].as_str(),
            None => id,
        };
        let r = self.nodes[self.id_to_node[real]].rect;
        if horizontal {
            r.center_x()
        } else {
            r.center_y()
        }
    }

    // ---- spring embedder ----

    fn tick(&mut self) -> bool {
        self.total_iterations += 1;
        if self.total_iterations == self.max_iterations {
            return true;
        }
        if self.total_iterations % CONVERGENCE_CHECK_PERIOD == 0 {
            if self.is_converged() {
                return true;
            }
            self.cooling_cycle += 1.0;
            // quality "proof": the cooling adjuster stays 1
            self.cooling_factor = (self.initial_cooling_factor
                - js_pow(
                    self.cooling_cycle,
                    js_log(100.0 * (self.initial_cooling_factor - 0.04))
                        / js_log(self.max_cooling_cycle),
                ) / 100.0
                    * 1.0)
                .max(0.04);
        }
        self.total_displacement = 0.0;
        self.update_bounds_graph(self.root, true);
        self.calc_spring_forces();
        self.calc_repulsion_forces();
        self.calc_gravitational_forces();
        self.move_nodes();
        false
    }

    fn is_converged(&mut self) -> bool {
        let mut oscilating = false;
        if f64::from(self.total_iterations) > f64::from(self.max_iterations) / 3.0 {
            oscilating = (self.total_displacement - self.old_total_displacement).abs() < 2.0;
        }
        let converged = self.total_displacement < self.total_displacement_threshold;
        self.old_total_displacement = self.total_displacement;
        converged || oscilating
    }

    fn update_bounds_node(&mut self, n: usize) {
        let Some(c) = self.nodes[n].child else {
            return;
        };
        if self.graphs[c].nodes.is_empty() {
            return;
        }
        self.update_bounds_graph(c, true);
        let g = &self.graphs[c];
        let (l, r, t, b) = (g.left, g.right, g.top, g.bottom);
        let node = &mut self.nodes[n];
        node.rect.x = l;
        node.rect.y = t;
        node.rect.width = r - l;
        node.rect.height = b - t;
    }

    fn update_bounds_graph(&mut self, g: usize, recursive: bool) {
        let (mut left, mut right, mut top, mut bottom) = (INT_MAX, -INT_MAX, INT_MAX, -INT_MAX);
        for i in 0..self.graphs[g].nodes.len() {
            let n = self.graphs[g].nodes[i];
            if recursive && self.nodes[n].child.is_some() {
                self.update_bounds_node(n);
            }
            let r = self.nodes[n].rect;
            if left > r.x {
                left = r.x;
            }
            if right < r.right() {
                right = r.right();
            }
            if top > r.y {
                top = r.y;
            }
            if bottom < r.bottom() {
                bottom = r.bottom();
            }
        }
        let (bx, by, bw, bh) = (left, top, right - left, bottom - top);
        let margin = self.margin_of(g);
        let graph = &mut self.graphs[g];
        graph.left = bx - margin;
        graph.right = bx + bw + margin;
        graph.top = by - margin;
        graph.bottom = by + bh + margin;
    }

    fn calc_spring_forces(&mut self) {
        for i in 0..self.all_edges.len() {
            let e = self.all_edges[i];
            let (s, t) = (self.edges[e].source, self.edges[e].target);
            let mut clip = [f64::NAN; 4];
            let overlapping = get_intersection(&self.nodes[t].rect, &self.nodes[s].rect, &mut clip);
            let edge = &mut self.edges[e];
            edge.overlapping = overlapping;
            if !overlapping {
                edge.length_x = clip[0] - clip[2];
                edge.length_y = clip[1] - clip[3];
                if edge.length_x.abs() < 1.0 {
                    edge.length_x = sign(edge.length_x);
                }
                if edge.length_y.abs() < 1.0 {
                    edge.length_y = sign(edge.length_y);
                }
                edge.length =
                    (edge.length_x * edge.length_x + edge.length_y * edge.length_y).sqrt();
            }
            if edge.overlapping {
                continue;
            }
            let length = edge.length;
            if length == 0.0 {
                continue;
            }
            let force = edge.elasticity * (length - edge.ideal_length);
            let fx = force * (edge.length_x / length);
            let fy = force * (edge.length_y / length);
            self.nodes[s].spring.0 += fx;
            self.nodes[s].spring.1 += fy;
            self.nodes[t].spring.0 -= fx;
            self.nodes[t].spring.1 -= fy;
        }
    }

    fn update_grid(&mut self) {
        let root = &self.graphs[self.root];
        let (left, top) = (root.left, root.top);
        let size_x = ((root.right - root.left) / self.repulsion_range).ceil() as i64;
        let size_y = ((root.bottom - root.top) / self.repulsion_range).ceil() as i64;
        let (size_x, size_y) = (size_x.max(0), size_y.max(0));
        // FDLayout's dense grid, unless the graph has spread so far (diverging
        // constraints) that allocating its cells would cost more than
        // comparing every pair: the sparse form finds the same neighbours in
        // the same order.
        let n = self.all_nodes.len() as i128;
        let cells = i128::from(size_x) * i128::from(size_y);
        let dense = cells <= (1 << 16).max(16 * n * n);
        let mut members = Vec::new();
        let mut grid = if dense {
            vec![vec![Vec::new(); size_y as usize]; size_x as usize]
        } else {
            Vec::new()
        };
        for i in 0..self.all_nodes.len() {
            let n = self.all_nodes[i];
            let r = self.nodes[n].rect;
            let range = self.repulsion_range;
            let start_x = ((r.x - left) / range).floor() as i64;
            let finish_x = ((r.width + r.x - left) / range).floor() as i64;
            let start_y = ((r.y - top) / range).floor() as i64;
            let finish_y = ((r.height + r.y - top) / range).floor() as i64;
            if start_x > finish_x || start_y > finish_y {
                continue;
            }
            let cells = (start_x, finish_x, start_y, finish_y);
            self.nodes[n].grid = cells;
            members.push((n, cells));
            if !dense {
                continue;
            }
            for gx in start_x..=finish_x {
                for gy in start_y..=finish_y {
                    if let Some(cell) = grid
                        .get_mut(gx as usize)
                        .and_then(|col| col.get_mut(gy as usize))
                    {
                        cell.push(n);
                    }
                }
            }
        }
        self.grid = Grid {
            cells: dense.then_some(grid),
            size: (size_x, size_y),
            members,
        };
    }

    /// The nodes in the grid cells around `a`'s, in the order FDLayout's
    /// scan meets them: by column, then row, then insertion order.
    fn grid_neighbours(&self, a: usize, keep: impl Fn(usize) -> bool, out: &mut Vec<usize>) {
        let (sx, fx, sy, fy) = self.nodes[a].grid;
        let Grid {
            cells,
            size,
            members,
        } = &self.grid;
        let scanned = i128::from(fx - sx + 3) * i128::from(fy - sy + 3);
        match cells {
            Some(grid) if scanned <= members.len() as i128 => {
                let mut seen = HashSet::new();
                for gx in (sx - 1)..(fx + 2) {
                    for gy in (sy - 1)..(fy + 2) {
                        if gx < 0
                            || gy < 0
                            || gx as usize >= grid.len()
                            || gy as usize >= grid[0].len()
                        {
                            continue;
                        }
                        for &b in &grid[gx as usize][gy as usize] {
                            if keep(b) && seen.insert(b) {
                                out.push(b);
                            }
                        }
                    }
                }
            }
            _ => {
                let clip = |lo: i64, hi: i64, size: i64| (lo.max(0), hi.min(size - 1));
                let (ax0, ax1) = clip(sx - 1, fx + 1, size.0);
                let (ay0, ay1) = clip(sy - 1, fy + 1, size.1);
                let mut found: Vec<(i64, i64, usize, usize)> = Vec::new();
                for (k, &(b, (bsx, bfx, bsy, bfy))) in members.iter().enumerate() {
                    let (bx0, bx1) = clip(bsx, bfx, size.0);
                    let (by0, by1) = clip(bsy, bfy, size.1);
                    let (x0, x1) = (ax0.max(bx0), ax1.min(bx1));
                    let (y0, y1) = (ay0.max(by0), ay1.min(by1));
                    if x0 <= x1 && y0 <= y1 && keep(b) {
                        found.push((x0, y0, k, b));
                    }
                }
                found.sort_unstable();
                out.extend(found.into_iter().map(|(.., b)| b));
            }
        }
    }

    fn calc_repulsion_forces(&mut self) {
        let refresh = self.total_iterations % GRID_CALCULATION_CHECK_PERIOD == 1;
        if refresh {
            self.update_grid();
        }
        let mut processed: HashSet<usize> = HashSet::new();
        for i in 0..self.all_nodes.len() {
            let a = self.all_nodes[i];
            if refresh {
                let mut surrounding = Vec::new();
                let mut candidates = Vec::new();
                let owner = self.nodes[a].owner;
                let keep =
                    |b: usize| self.nodes[b].owner == owner && a != b && !processed.contains(&b);
                self.grid_neighbours(a, keep, &mut candidates);
                for b in candidates {
                    let (ra, rb) = (self.nodes[a].rect, self.nodes[b].rect);
                    let dx = (ra.center_x() - rb.center_x()).abs()
                        - ((ra.width / 2.0) + (rb.width / 2.0));
                    let dy = (ra.center_y() - rb.center_y()).abs()
                        - ((ra.height / 2.0) + (rb.height / 2.0));
                    if dx <= self.repulsion_range && dy <= self.repulsion_range {
                        surrounding.push(b);
                    }
                }
                self.nodes[a].surrounding = surrounding;
            }
            for k in 0..self.nodes[a].surrounding.len() {
                let b = self.nodes[a].surrounding[k];
                self.calc_repulsion_force(a, b);
            }
            processed.insert(a);
        }
    }

    fn calc_repulsion_force(&mut self, a: usize, b: usize) {
        let ra = self.nodes[a].rect;
        let rb = self.nodes[b].rect;
        let (na, nb) = (self.nodes[a].no_of_children, self.nodes[b].no_of_children);
        if ra.intersects(&rb) {
            let overlap = calc_separation_amount(&ra, &rb, self.default_edge_length / 2.0);
            let fx = 2.0 * overlap[0];
            let fy = 2.0 * overlap[1];
            let cc = na * nb / (na + nb);
            self.nodes[a].repulsion.0 -= cc * fx;
            self.nodes[a].repulsion.1 -= cc * fy;
            self.nodes[b].repulsion.0 += cc * fx;
            self.nodes[b].repulsion.1 += cc * fy;
        } else {
            let mut clip = [f64::NAN; 4];
            get_intersection(&ra, &rb, &mut clip);
            let mut dx = clip[2] - clip[0];
            let mut dy = clip[3] - clip[1];
            if dx.abs() < self.min_repulsion_dist {
                dx = sign(dx) * self.min_repulsion_dist;
            }
            if dy.abs() < self.min_repulsion_dist {
                dy = sign(dy) * self.min_repulsion_dist;
            }
            let dsq = dx * dx + dy * dy;
            let d = dsq.sqrt();
            let force = (NODE_REPULSION / 2.0 + NODE_REPULSION / 2.0) * na * nb / dsq;
            let fx = force * dx / d;
            let fy = force * dy / d;
            self.nodes[a].repulsion.0 -= fx;
            self.nodes[a].repulsion.1 -= fy;
            self.nodes[b].repulsion.0 += fx;
            self.nodes[b].repulsion.1 += fy;
        }
    }

    fn calc_gravitational_forces(&mut self) {
        for i in 0..self.gravity_nodes.len() {
            let n = self.gravity_nodes[i];
            let owner = self.nodes[n].owner.unwrap();
            let g = &self.graphs[owner];
            let ocx = (g.right + g.left) / 2.0;
            let ocy = (g.top + g.bottom) / 2.0;
            let r = self.nodes[n].rect;
            let dx = r.center_x() - ocx;
            let dy = r.center_y() - ocy;
            let adx = dx.abs() + r.width / 2.0;
            let ady = dy.abs() + r.height / 2.0;
            if owner == self.root {
                let est = g.estimated_size * GRAVITY_RANGE;
                if adx > est || ady > est {
                    self.nodes[n].gravitation = (-GRAVITY * dx, -GRAVITY * dy);
                }
            } else {
                let est = g.estimated_size * COMPOUND_GRAVITY_RANGE;
                if adx > est || ady > est {
                    self.nodes[n].gravitation = (
                        -GRAVITY * dx * COMPOUND_GRAVITY,
                        -GRAVITY * dy * COMPOUND_GRAVITY,
                    );
                }
            }
        }
    }

    fn propagate(&mut self, n: usize, dx: f64, dy: f64) {
        let c = self.nodes[n].child.unwrap();
        for i in 0..self.graphs[c].nodes.len() {
            let child = self.graphs[c].nodes[i];
            if self.nodes[child].child.is_none() {
                self.nodes[child].displacement.0 += dx;
                self.nodes[child].displacement.1 += dy;
            } else {
                self.propagate(child, dx, dy);
            }
        }
    }

    fn move_nodes(&mut self) {
        let limit = self.cooling_factor * self.max_node_displacement;
        for i in 0..self.all_nodes.len() {
            let n = self.all_nodes[i];
            let cf = self.cooling_factor;
            let node = &mut self.nodes[n];
            node.displacement.0 +=
                cf * (node.spring.0 + node.repulsion.0 + node.gravitation.0) / node.no_of_children;
            node.displacement.1 +=
                cf * (node.spring.1 + node.repulsion.1 + node.gravitation.1) / node.no_of_children;
            if node.displacement.0.abs() > limit {
                node.displacement.0 = limit * sign(node.displacement.0);
            }
            if node.displacement.1.abs() > limit {
                node.displacement.1 = limit * sign(node.displacement.1);
            }
            let (dx, dy) = node.displacement;
            if let Some(c) = node.child {
                if !self.graphs[c].nodes.is_empty() {
                    self.propagate(n, dx, dy);
                }
            }
        }
        self.update_displacements();
        for i in 0..self.all_nodes.len() {
            let n = self.all_nodes[i];
            let simple = match self.nodes[n].child {
                None => true,
                Some(c) => self.graphs[c].nodes.is_empty(),
            };
            let node = &mut self.nodes[n];
            if simple {
                node.rect.x += node.displacement.0;
                node.rect.y += node.displacement.1;
                self.total_displacement += node.displacement.0.abs() + node.displacement.1.abs();
            }
            node.spring = (0.0, 0.0);
            node.repulsion = (0.0, 0.0);
            node.gravitation = (0.0, 0.0);
            node.displacement = (0.0, 0.0);
        }
    }

    fn shuffle(&mut self, horizontal: bool) {
        let mut array = std::mem::take(if horizontal {
            &mut self.in_relative_h
        } else {
            &mut self.in_relative_v
        });
        let len = array.len() as f64;
        let mut i = array.len() as i64 - 1;
        while i >= 0 && i as f64 >= 2.0 * len / 3.0 {
            let j = (self.rng.next() * (i + 1) as f64).floor() as usize;
            array.swap(i as usize, j);
            i -= 1;
        }
        if horizontal {
            self.in_relative_h = array;
        } else {
            self.in_relative_v = array;
        }
    }

    fn node_of(&self, id: &str) -> usize {
        self.id_to_node[id]
    }

    fn update_displacements(&mut self) {
        if let Some(vertical) = &self.constraints.vertical {
            for list in vertical {
                let mut total = 0.0;
                for id in list {
                    total += self.nodes[self.id_to_node[id]].displacement.0;
                }
                let avg = total / list.len() as f64;
                for id in list {
                    let n = self.id_to_node[id];
                    self.nodes[n].displacement.0 = avg;
                }
            }
        }
        if let Some(horizontal) = &self.constraints.horizontal {
            for list in horizontal {
                let mut total = 0.0;
                for id in list {
                    total += self.nodes[self.id_to_node[id]].displacement.1;
                }
                let avg = total / list.len() as f64;
                for id in list {
                    let n = self.id_to_node[id];
                    self.nodes[n].displacement.1 = avg;
                }
            }
        }
        if self.constraints.relative.is_none() {
            return;
        }
        if self.total_iterations % 10 == 0 {
            self.shuffle(true);
            self.shuffle(false);
        }
        for horizontal in [true, false] {
            let ids = if horizontal {
                self.in_relative_h.clone()
            } else {
                self.in_relative_v.clone()
            };
            for id in ids {
                let dummies = if horizontal {
                    &self.dummy_vertical
                } else {
                    &self.dummy_horizontal
                };
                let targets: Vec<usize> = match dummies.get(&id) {
                    Some(list) => list.iter().map(|m| self.node_of(m)).collect(),
                    None => vec![self.node_of(&id)],
                };
                let d = self.nodes[targets[0]].displacement;
                let mut displacement = if horizontal { d.0 } else { d.1 };
                let (map, temp) = if horizontal {
                    (&self.rel_map_h, &self.temp_h)
                } else {
                    (&self.rel_map_v, &self.temp_v)
                };
                let own = *temp.get(&id).unwrap();
                for side in map.get(&id).unwrap() {
                    match side {
                        Side::Right(other, gap) => {
                            let diff = (*temp.get(other).unwrap() - own) - displacement;
                            if diff < *gap {
                                displacement -= gap - diff;
                            }
                        }
                        Side::Left(other, gap) => {
                            let diff = (own - *temp.get(other).unwrap()) + displacement;
                            if diff < *gap {
                                displacement += gap - diff;
                            }
                        }
                    }
                }
                let temp = if horizontal {
                    &mut self.temp_h
                } else {
                    &mut self.temp_v
                };
                temp.set(&id, own + displacement);
                for n in targets {
                    if horizontal {
                        self.nodes[n].displacement.0 = displacement;
                    } else {
                        self.nodes[n].displacement.1 = displacement;
                    }
                }
            }
        }
    }
}

fn dag_to_undirected(dag: &OMap<Vec<Adjacent>>) -> OMap<Vec<String>> {
    let mut out: OMap<Vec<String>> = OMap::new();
    for k in &dag.keys {
        out.set(k, Vec::new());
    }
    for k in &dag.keys {
        for adj in dag.get(k).unwrap() {
            out.get_mut(k).unwrap().push(adj.id.clone());
            out.get_mut(&adj.id).unwrap().push(k.clone());
        }
    }
    out
}

fn dag_to_reversed(dag: &OMap<Vec<Adjacent>>) -> OMap<Vec<String>> {
    let mut out: OMap<Vec<String>> = OMap::new();
    for k in &dag.keys {
        out.set(k, Vec::new());
    }
    for k in &dag.keys {
        for adj in dag.get(k).unwrap() {
            out.get_mut(&adj.id).unwrap().push(k.clone());
        }
    }
    out
}

fn find_components(graph: &OMap<Vec<String>>) -> Vec<Vec<String>> {
    let mut components = Vec::new();
    let mut visited: HashSet<String> = HashSet::new();
    for key in &graph.keys {
        if visited.contains(key) {
            continue;
        }
        let mut component = vec![key.clone()];
        let mut queue = std::collections::VecDeque::from([key.clone()]);
        visited.insert(key.clone());
        while let Some(current) = queue.pop_front() {
            for nb in graph.get(&current).unwrap() {
                if visited.insert(nb.clone()) {
                    queue.push_back(nb.clone());
                    component.push(nb.clone());
                }
            }
        }
        components.push(component);
    }
    components
}

/// `findAppropriatePositionForRelativePlacement` in its enforcement form
/// (an empty set of fixed nodes).
fn find_position(
    graph: &OMap<Vec<Adjacent>>,
    node_indexes: &HashMap<String, usize>,
    coords: &[f64],
    dummy_positions: &HashMap<String, f64>,
    component_sources: &[Vec<String>],
) -> OMap<f64> {
    let coord = |id: &str| match node_indexes.get(id) {
        Some(&i) => coords[i],
        None => dummy_positions.get(id).copied().unwrap_or(f64::NAN),
    };
    let mut in_degrees: OMap<i64> = OMap::new();
    for k in &graph.keys {
        in_degrees.set(k, 0);
    }
    for k in &graph.keys {
        for adj in graph.get(k).unwrap() {
            *in_degrees.get_mut(&adj.id).unwrap() += 1;
        }
    }
    let mut position: OMap<f64> = OMap::new();
    let mut past: HashMap<String, OSet> = HashMap::new();
    let mut queue = std::collections::VecDeque::new();
    for k in &in_degrees.keys {
        if *in_degrees.get(k).unwrap() == 0 {
            queue.push_back(k.clone());
        } else {
            position.set(k, f64::NEG_INFINITY);
        }
        let mut set = OSet::default();
        set.add(k);
        past.insert(k.clone(), set);
    }
    for component in component_sources {
        let mut p = 0.0;
        for id in component {
            p += coord(id);
        }
        p /= component.len() as f64;
        for id in component {
            position.set(id, p);
        }
    }
    while let Some(current) = queue.pop_front() {
        for nb in graph.get(&current).unwrap() {
            let cur = *position.get(&current).unwrap_or(&f64::NAN);
            if *position.get(&nb.id).unwrap_or(&f64::NAN) < cur + nb.gap {
                position.set(&nb.id, cur + nb.gap);
            }
            let d = in_degrees.get_mut(&nb.id).unwrap();
            *d -= 1;
            if *d == 0 {
                queue.push_back(nb.id.clone());
            }
            let mut union = past[&current].clone();
            for x in past[&nb.id].items.clone() {
                union.add(&x);
            }
            past.insert(nb.id.clone(), union);
        }
    }
    // readjust the components
    let sinks: HashSet<&String> = graph
        .keys
        .iter()
        .filter(|k| graph.get(k).unwrap().is_empty())
        .collect();
    let mut components: Vec<OSet> = Vec::new();
    for key in &in_degrees.keys {
        if !sinks.contains(key) {
            continue;
        }
        let value = &past[key];
        let first = &value.items[0];
        match components.iter().rposition(|c| c.has(first)) {
            None => components.push(value.clone()),
            Some(at) => {
                for x in &value.items {
                    components[at].add(x);
                }
            }
        }
    }
    for component in &components {
        let (mut min_b, mut max_b) = (f64::INFINITY, f64::NEG_INFINITY);
        let (mut min_a, mut max_a) = (f64::INFINITY, f64::NEG_INFINITY);
        for id in &component.items {
            let before = coord(id);
            let after = *position.get(id).unwrap();
            if before < min_b {
                min_b = before;
            }
            if before > max_b {
                max_b = before;
            }
            if after < min_a {
                min_a = after;
            }
            if after > max_a {
                max_a = after;
            }
        }
        let diff = (min_b + max_b) / 2.0 - (min_a + max_a) / 2.0;
        for id in &component.items {
            let v = *position.get(id).unwrap();
            position.set(id, v + diff);
        }
    }
    position
}

/// `IGeometry.calcSeparationAmount`.
fn calc_separation_amount(a: &Rect, b: &Rect, buffer: f64) -> [f64; 2] {
    let dir_x = if a.center_x() < b.center_x() {
        -1.0
    } else {
        1.0
    };
    let dir_y = if a.center_y() < b.center_y() {
        -1.0
    } else {
        1.0
    };
    let mut overlap = [
        a.right().min(b.right()) - a.x.max(b.x),
        a.bottom().min(b.bottom()) - a.y.max(b.y),
    ];
    if a.x <= b.x && a.right() >= b.right() {
        overlap[0] += (b.x - a.x).min(a.right() - b.right());
    } else if b.x <= a.x && b.right() >= a.right() {
        overlap[0] += (a.x - b.x).min(b.right() - a.right());
    }
    if a.y <= b.y && a.bottom() >= b.bottom() {
        overlap[1] += (b.y - a.y).min(a.bottom() - b.bottom());
    } else if b.y <= a.y && b.bottom() >= a.bottom() {
        overlap[1] += (a.y - b.y).min(b.bottom() - a.bottom());
    }
    let mut slope = ((b.center_y() - a.center_y()) / (b.center_x() - a.center_x())).abs();
    if b.center_y() == a.center_y() && b.center_x() == a.center_x() {
        slope = 1.0;
    }
    let mut move_y = slope * overlap[0];
    let mut move_x = overlap[1] / slope;
    if overlap[0] < move_x {
        move_x = overlap[0];
    } else {
        move_y = overlap[1];
    }
    [
        -dir_x * ((move_x / 2.0) + buffer),
        -dir_y * ((move_y / 2.0) + buffer),
    ]
}

fn cardinal(slope: f64, slope_prime: f64, line: u8) -> u8 {
    if slope > slope_prime {
        line
    } else {
        1 + line % 4
    }
}

/// `IGeometry.getIntersection2`: the clipping points of the line between
/// the two centers; true when the rectangles overlap.
fn get_intersection(a: &Rect, b: &Rect, result: &mut [f64; 4]) -> bool {
    let (p1x, p1y, p2x, p2y) = (a.center_x(), a.center_y(), b.center_x(), b.center_y());
    if a.intersects(b) {
        *result = [p1x, p1y, p2x, p2y];
        return true;
    }
    let (top_left_ax, top_left_ay, top_right_ax) = (a.x, a.y, a.right());
    let (bottom_left_ax, bottom_left_ay, bottom_right_ax) = (a.x, a.bottom(), a.right());
    let (half_wa, half_ha) = (a.width / 2.0, a.height / 2.0);
    let (top_left_bx, top_left_by, top_right_bx) = (b.x, b.y, b.right());
    let (bottom_left_bx, bottom_left_by, bottom_right_bx) = (b.x, b.bottom(), b.right());
    let (half_wb, half_hb) = (b.width / 2.0, b.height / 2.0);
    let mut found_a = false;
    let mut found_b = false;
    if p1x == p2x {
        if p1y > p2y {
            *result = [p1x, top_left_ay, p2x, bottom_left_by];
        } else if p1y < p2y {
            *result = [p1x, bottom_left_ay, p2x, top_left_by];
        }
        return false;
    } else if p1y == p2y {
        if p1x > p2x {
            *result = [top_left_ax, p1y, top_right_bx, p2y];
        } else if p1x < p2x {
            *result = [top_right_ax, p1y, top_left_bx, p2y];
        }
        return false;
    }
    let slope_a = a.height / a.width;
    let slope_b = b.height / b.width;
    let slope_prime = (p2y - p1y) / (p2x - p1x);
    if -slope_a == slope_prime {
        if p1x > p2x {
            result[0] = bottom_left_ax;
            result[1] = bottom_left_ay;
        } else {
            result[0] = top_right_ax;
            result[1] = top_left_ay;
        }
        found_a = true;
    } else if slope_a == slope_prime {
        if p1x > p2x {
            result[0] = top_left_ax;
            result[1] = top_left_ay;
        } else {
            result[0] = bottom_right_ax;
            result[1] = bottom_left_ay;
        }
        found_a = true;
    }
    if -slope_b == slope_prime {
        if p2x > p1x {
            result[2] = bottom_left_bx;
            result[3] = bottom_left_by;
        } else {
            result[2] = top_right_bx;
            result[3] = top_left_by;
        }
        found_b = true;
    } else if slope_b == slope_prime {
        if p2x > p1x {
            result[2] = top_left_bx;
            result[3] = top_left_by;
        } else {
            result[2] = bottom_right_bx;
            result[3] = bottom_left_by;
        }
        found_b = true;
    }
    if found_a && found_b {
        return false;
    }
    let (dir_a, dir_b) = if p1x > p2x {
        if p1y > p2y {
            (
                cardinal(slope_a, slope_prime, 4),
                cardinal(slope_b, slope_prime, 2),
            )
        } else {
            (
                cardinal(-slope_a, slope_prime, 3),
                cardinal(-slope_b, slope_prime, 1),
            )
        }
    } else if p1y > p2y {
        (
            cardinal(-slope_a, slope_prime, 1),
            cardinal(-slope_b, slope_prime, 3),
        )
    } else {
        (
            cardinal(slope_a, slope_prime, 2),
            cardinal(slope_b, slope_prime, 4),
        )
    };
    if !found_a {
        match dir_a {
            1 => {
                result[0] = p1x + (-half_ha) / slope_prime;
                result[1] = top_left_ay;
            }
            2 => {
                result[0] = bottom_right_ax;
                result[1] = p1y + half_wa * slope_prime;
            }
            3 => {
                result[0] = p1x + half_ha / slope_prime;
                result[1] = bottom_left_ay;
            }
            _ => {
                result[0] = bottom_left_ax;
                result[1] = p1y + (-half_wa) * slope_prime;
            }
        }
    }
    if !found_b {
        match dir_b {
            1 => {
                result[2] = p2x + (-half_hb) / slope_prime;
                result[3] = top_left_by;
            }
            2 => {
                result[2] = bottom_right_bx;
                result[3] = p2y + half_wb * slope_prime;
            }
            3 => {
                result[2] = p2x + half_hb / slope_prime;
                result[3] = bottom_left_by;
            }
            _ => {
                result[2] = bottom_left_bx;
                result[3] = p2y + (-half_wb) * slope_prime;
            }
        }
    }
    false
}

/// `Math.log` as V8 computes it.
fn js_log(x: f64) -> f64 {
    x.ln()
}

/// `Math.pow` as V8 computes it.
fn js_pow(x: f64, y: f64) -> f64 {
    x.powf(y)
}
