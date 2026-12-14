//! Mermaid's dagre integration (`rendering-util/layout-algorithms/dagre/`:
//! `index.js` and `mermaid-graphlib.js`) over the ELK glue's `LayoutData`,
//! and the point clipping of `insertEdge` (`rendering-elements/edges.js`).

use std::collections::HashMap;

use super::graph::{EdgeObj, Graph};
use super::jsmap::Id;
use super::layout::{
    layout as dagre_layout, EdgeAttrs, EdgeResult, GraphAttrs, InputEdge, InputNode, Point,
};
use crate::elk::mermaid::geometry::{outside_node, RectLike, P};
use crate::elk::mermaid::intersect::{Bounds, Outline};
use crate::elk::mermaid::LayoutData;

/// The spacing and margins the dagre glue reads from the config.
#[derive(Clone, Copy, Debug)]
pub(crate) struct DagreOptions {
    pub nodesep: f64,
    pub ranksep: f64,
    /// `subGraphTitleMargin.top + .bottom`.
    pub title_total: f64,
}

#[derive(Clone, Debug, Default)]
struct GN {
    idx: Option<usize>,
    width: Option<f64>,
    height: Option<f64>,
    x: f64,
    y: f64,
    out_size: Option<(f64, f64)>,
    /// `clusterNode`: a cluster rendered recursively.
    cluster_node: bool,
    sub: Option<Box<Sub>>,
}

/// The graph of a cluster node (`node.graph`).
#[derive(Clone)]
struct Sub {
    g: MGraph,
    rankdir: String,
}

impl std::fmt::Debug for Sub {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Sub")
            .field("rankdir", &self.rankdir)
            .finish()
    }
}

impl InputNode for GN {
    fn size(&self) -> Option<(Option<f64>, Option<f64>)> {
        Some((self.width, self.height))
    }
    fn set_layout(&mut self, x: f64, y: f64, size: Option<(f64, f64)>) {
        self.x = x;
        self.y = y;
        if let Some((w, h)) = size {
            self.width = Some(w);
            self.height = Some(h);
            self.out_size = size;
        }
    }
}

#[derive(Clone, Debug, Default)]
struct GE {
    idx: Option<usize>,
    minlen: Option<f64>,
    width: Option<f64>,
    height: Option<f64>,
    from_cluster: Option<Id>,
    to_cluster: Option<Id>,
    result: Option<EdgeResult>,
}

impl InputEdge for GE {
    fn attrs(&self) -> EdgeAttrs {
        EdgeAttrs {
            minlen: self.minlen,
            width: self.width,
            height: self.height,
            labelpos: self.idx.map(|_| "c".to_string()),
            ..EdgeAttrs::default()
        }
    }
    fn set_layout(&mut self, r: EdgeResult) {
        self.result = Some(r);
    }
}

type MGraph = Graph<GN, GE>;

#[derive(Clone, Debug, Default)]
struct ClusterEntry {
    id: Option<Id>,
    external: bool,
}

/// `clusterDb`, `descendants` and `parents` of `mermaid-graphlib.js`.
#[derive(Default)]
struct Db {
    clusters: Vec<(Id, ClusterEntry)>,
    descendants: HashMap<Id, Vec<Id>>,
}

impl Db {
    fn get(&self, id: &str) -> Option<&ClusterEntry> {
        self.clusters
            .iter()
            .find(|(k, _)| &**k == id)
            .map(|(_, e)| e)
    }
    fn get_mut(&mut self, id: &str) -> Option<&mut ClusterEntry> {
        self.clusters
            .iter_mut()
            .find(|(k, _)| &**k == id)
            .map(|(_, e)| e)
    }
    fn set(&mut self, id: Id, e: ClusterEntry) {
        match self.get_mut(&id) {
            Some(x) => *x = e,
            None => self.clusters.push((id, e)),
        }
    }
    fn is_descendant(&self, id: &str, ancestor: &str) -> bool {
        self.descendants
            .get(ancestor)
            .is_some_and(|d| d.iter().any(|x| &**x == id))
    }
}

fn extract_descendants(id: &Id, g: &MGraph) -> Vec<Id> {
    let children = g.children(Some(id));
    let mut res = children.clone();
    for c in &children {
        res.extend(extract_descendants(c, g));
    }
    res
}

fn find_common_edges(g: &MGraph, id1: &str, id2: Option<&str>) -> usize {
    let edges = g.edges();
    let e2: Vec<&EdgeObj> = edges
        .iter()
        .filter(|e| Some(&*e.v) == id2 || Some(&*e.w) == id2)
        .collect();
    edges
        .iter()
        .filter(|e| &*e.v == id1 || &*e.w == id1)
        .map(|e| {
            let v: Option<&str> = if &*e.v == id1 { id2 } else { Some(&e.v) };
            let w: Option<&str> = Some(if &*e.w == id1 { id1 } else { &e.w });
            (v, w)
        })
        .filter(|(v, w)| e2.iter().any(|e| Some(&*e.v) == *v && Some(&*e.w) == *w))
        .count()
}

fn find_non_cluster_child(id: &Id, g: &MGraph, cluster: &str) -> Option<Id> {
    let children = g.children(Some(id));
    if children.is_empty() {
        return Some(id.clone());
    }
    let mut reserve = None;
    for child in &children {
        let found = find_non_cluster_child(child, g, cluster);
        let common = find_common_edges(g, cluster, found.as_deref());
        if let Some(f) = found {
            if common > 0 {
                reserve = Some(f);
            } else {
                return Some(f);
            }
        }
    }
    reserve
}

fn is_node_in_extractable_cluster(g: &MGraph, db: &Db, node: &str, root: &str) -> bool {
    let mut parent = g.parent(node);
    while let Some(p) = parent {
        if &*p == root {
            break;
        }
        if db.get(&p).is_some_and(|c| !c.external) {
            return true;
        }
        parent = g.parent(&p);
    }
    false
}

fn find_safe_anchor_node(g: &MGraph, db: &Db, cluster: &Id, excluded: Option<&Id>) -> Option<Id> {
    for child in g.children(Some(cluster)) {
        if Some(&child) == excluded || excluded.is_some_and(|x| db.is_descendant(&child, x)) {
            continue;
        }
        let Some(candidate) = find_non_cluster_child(&child, g, cluster) else {
            continue;
        };
        if !is_node_in_extractable_cluster(g, db, &candidate, cluster) {
            return Some(candidate);
        }
    }
    None
}

/// `adjustClustersAndEdges`, without the extraction of clusters with no
/// external links (they are rendered recursively). Returns whether any
/// cluster would be extracted.
fn adjust_clusters_and_edges(g: &mut MGraph, db: &mut Db) -> bool {
    for id in g.nodes() {
        if g.child_count(&id) > 0 {
            let d = extract_descendants(&id, g);
            db.descendants.insert(id.clone(), d);
            let anchor = find_non_cluster_child(&id, g, &id);
            db.set(
                id,
                ClusterEntry {
                    id: anchor,
                    external: false,
                },
            );
        }
    }
    for id in g.nodes() {
        if g.child_count(&id) > 0 {
            for e in g.edges() {
                let d1 = db.is_descendant(&e.v, &id);
                let d2 = db.is_descendant(&e.w, &id);
                if d1 ^ d2 {
                    db.get_mut(&id).unwrap().external = true;
                }
            }
        }
    }
    let keys: Vec<Id> = db.clusters.iter().map(|(k, _)| k.clone()).collect();
    for id in keys {
        let non_cluster_child = db.get(&id).unwrap().id.clone();
        let parent = non_cluster_child.as_ref().and_then(|c| g.parent(c));
        if parent.as_ref() != Some(&id) {
            if let Some(p) = &parent {
                if db.get(p).is_some_and(|c| !c.external) {
                    db.get_mut(&id).unwrap().id = Some(p.clone());
                }
            }
        }
        let has_direct_outgoing = g.edges().iter().any(|e| e.v == id);
        if let Some(ncc) = &non_cluster_child {
            if db.get(&id).unwrap().external
                && has_direct_outgoing
                && is_node_in_extractable_cluster(g, db, ncc, &id)
            {
                if let Some(safe) = find_safe_anchor_node(g, db, &id, g.parent(ncc).as_ref()) {
                    db.get_mut(&id).unwrap().id = Some(safe);
                }
            }
        }
    }
    let anchor = |db: &Db, id: &Id| -> Id {
        match db.get(id) {
            Some(c) if c.external => c.id.clone().unwrap_or_else(|| Id::from("undefined")),
            _ => id.clone(),
        }
    };
    for e in g.edges() {
        if db.get(&e.v).is_none() && db.get(&e.w).is_none() {
            continue;
        }
        let v = anchor(db, &e.v);
        let w = anchor(db, &e.w);
        let Some(mut edge) = g.remove_edge(&e) else {
            continue;
        };
        if v != e.v {
            if let Some(p) = g.parent(&v) {
                if let Some(c) = db.get_mut(&p) {
                    c.external = true;
                }
            }
            edge.from_cluster = Some(e.v.clone());
        }
        if w != e.w {
            if let Some(p) = g.parent(&w) {
                if let Some(c) = db.get_mut(&p) {
                    c.external = true;
                }
            }
            edge.to_cluster = Some(e.w.clone());
        }
        g.set_edge(&v, &w, e.name.as_ref(), Some(edge));
    }
    // `extractor`: clusters without external links.
    g.nodes()
        .iter()
        .any(|n| g.child_count(n) > 0 && db.get(n).is_some_and(|c| !c.external))
}

/// `cutPathAtIntersect`.
fn cut_path_at_intersect(points: &[Point], boundary: &RectLike) -> Vec<Point> {
    let mut out: Vec<Point> = Vec::new();
    let Some(&first) = points.first() else {
        return out;
    };
    let mut last_outside = first;
    let mut inside = false;
    for &p in points {
        if !outside_node(boundary, P::new(p.x, p.y)) && !inside {
            let inter = edges_intersection(boundary, last_outside, p);
            if !out.iter().any(|e| e.x == inter.x && e.y == inter.y) {
                out.push(inter);
            }
            inside = true;
        } else {
            last_outside = p;
            if !inside {
                out.push(p);
            }
        }
    }
    out
}

/// `intersection` of `edges.js`.
fn edges_intersection(node: &RectLike, outside: Point, inside: Point) -> Point {
    let (x, y) = (node.x, node.y);
    let w = node.width / 2.0;
    let r;
    let h = node.height / 2.0;
    let q_ = (outside.y - inside.y).abs();
    let r_ = (outside.x - inside.x).abs();
    if (y - outside.y).abs() * w > (x - outside.x).abs() * h {
        let q = if inside.y < outside.y {
            outside.y - h - y
        } else {
            y - h - outside.y
        };
        r = (r_ * q) / q_;
        let mut res = Point {
            x: if inside.x < outside.x {
                inside.x + r
            } else {
                inside.x - r_ + r
            },
            y: if inside.y < outside.y {
                inside.y + q_ - q
            } else {
                inside.y - q_ + q
            },
        };
        if r == 0.0 {
            res = outside;
        }
        if r_ == 0.0 {
            res.x = outside.x;
        }
        if q_ == 0.0 {
            res.y = outside.y;
        }
        res
    } else {
        r = if inside.x < outside.x {
            outside.x - w - x
        } else {
            x - w - outside.x
        };
        let q = (q_ * r) / r_;
        let mut res = Point {
            x: if inside.x < outside.x {
                inside.x + r_ - r
            } else {
                inside.x - r_ + r
            },
            y: if inside.y < outside.y {
                inside.y + q
            } else {
                inside.y - q
            },
        };
        if r == 0.0 {
            res = outside;
        }
        if r_ == 0.0 {
            res.x = outside.x;
        }
        if q_ == 0.0 {
            res.y = outside.y;
        }
        res
    }
}

/// What the dagre glue writes for one edge, beyond `LayoutData`.
#[derive(Clone, Debug, Default)]
pub(crate) struct DagreEdge {
    /// `data-points`: the route clipped at the end nodes.
    pub data_points: Vec<Point>,
    /// The route as drawn, before `fixCorners` (also clipped at clusters).
    pub points: Vec<Point>,
    /// Whether the clusters clipped the route (`pointsHasChanged`).
    pub changed: bool,
    /// dagre's route (`edge.points`, `originalPath`).
    pub original: Vec<Point>,
    /// dagre's label center.
    pub label: Option<Point>,
}

/// `sortNodesByHierarchy`.
fn sort_nodes_by_hierarchy(g: &MGraph) -> Vec<Id> {
    fn sorter(g: &MGraph, nodes: Vec<Id>) -> Vec<Id> {
        let mut result = nodes.clone();
        for n in &nodes {
            result.extend(sorter(g, g.children(Some(n))));
        }
        result
    }
    sorter(g, g.children(None))
}

/// One `<g class="root">`: a graph Mermaid lays out and paints on its own
/// (the diagram, or a cluster with no external links).
#[derive(Clone, Debug, Default)]
pub(crate) struct DagreRoot {
    /// `positionNode` of the cluster node (nested roots only).
    pub translate: (f64, f64),
    /// Clusters in paint order, as `data.nodes` indices.
    pub clusters: Vec<usize>,
    /// Edges in paint order, as `data.edges` indices.
    pub edges: Vec<usize>,
    /// The `nodes` group, in insertion order.
    pub items: Vec<DagreItem>,
}

#[derive(Clone, Debug)]
pub(crate) enum DagreItem {
    /// A node, as a `data.nodes` index.
    Node(usize),
    /// A cluster rendered recursively.
    Root(Box<DagreRoot>),
}

/// The routes, by `data.edges` index, and the SVG structure.
pub(crate) struct DagreLayout {
    pub edges: Vec<Option<DagreEdge>>,
    pub root: DagreRoot,
}

impl DagreRoot {
    /// The edges of every root, inner roots first (Mermaid paints them
    /// while it measures the outer graph).
    pub fn paint_order(&self) -> Vec<usize> {
        let mut out = Vec::new();
        for item in &self.items {
            if let DagreItem::Root(r) = item {
                out.extend(r.paint_order());
            }
        }
        out.extend(&self.edges);
        out
    }
}

/// `copy` of `mermaid-graphlib.js`.
fn copy(cluster: &Id, g: &mut MGraph, ng: &mut MGraph, root: &Id, db: &Db) {
    let mut nodes = g.children(Some(cluster));
    if cluster != root {
        nodes.push(cluster.clone());
    }
    for node in nodes {
        if g.child_count(&node) > 0 {
            copy(&node, g, ng, root, db);
            continue;
        }
        let data = g.node(&node).cloned().unwrap_or_default();
        ng.set_node(&node, data);
        let parent = g.parent(&node);
        if parent.as_ref() != Some(root) {
            ng.set_parent(&node, parent.as_ref());
        }
        if cluster != root && node != *cluster {
            ng.set_parent(&node, Some(cluster));
        }
        // `graph.edges(node)` lists every edge.
        for e in g.edges() {
            let inside = e.v != *root
                && e.w != *root
                && (db.is_descendant(&e.v, root) || db.is_descendant(&e.w, root));
            if inside {
                let label = g.e(&e).clone();
                ng.set_edge(&e.v, &e.w, e.name.as_ref(), Some(label));
            }
        }
        g.remove_node(&node);
    }
}

/// `extractor`: moves each cluster with no external links into a graph of
/// its own.
fn extractor(g: &mut MGraph, rankdir: &str, db: &Db, data: &LayoutData, depth: usize) {
    if depth > 10 {
        return;
    }
    let nodes = g.nodes();
    if !nodes.iter().any(|n| g.child_count(n) > 0) {
        return;
    }
    for node in &nodes {
        let Some(c) = db.get(node) else { continue };
        if c.external || !g.has_node(node) || g.child_count(node) == 0 {
            continue;
        }
        let idx = g.n(node).idx;
        let mut dir = if rankdir == "TB" { "LR" } else { "TB" }.to_string();
        if let Some(d) = idx.and_then(|i| data.nodes[i].dir.clone()) {
            if !d.is_empty() {
                dir = d;
            }
        }
        let mut ng: MGraph = Graph::new(true, true, true, |_| GN::default(), GE::default);
        copy(node, g, &mut ng, node, db);
        g.set_node(
            node,
            GN {
                idx,
                cluster_node: true,
                sub: Some(Box::new(Sub {
                    g: ng,
                    rankdir: dir,
                })),
                ..GN::default()
            },
        );
    }
    for node in g.nodes() {
        if let Some(mut sub) = g.n_mut(&node).sub.take() {
            extractor(&mut sub.g, &sub.rankdir.clone(), db, data, depth + 1);
            g.n_mut(&node).sub = Some(sub);
        }
    }
}

struct Ctx<'a> {
    data: &'a mut LayoutData,
    opts: DagreOptions,
    counter: &'a mut u64,
    edges: Vec<Option<DagreEdge>>,
}

/// What a nested render hands back: its root, `getBBox()` and `diff`.
struct Rendered {
    root: DagreRoot,
    bbox: (f64, f64),
    diff: f64,
}

/// `measureDagreGraph`, `runDagreGraphLayout` and `paintDagreLayoutCore`
/// (with `applyDagreLayoutResult` at the top).
fn render_graph(
    g: &mut MGraph,
    attrs: GraphAttrs,
    parent_cluster: Option<(Id, Option<usize>)>,
    ctx: &mut Ctx,
) -> Result<Rendered, String> {
    let nodes = g.nodes();
    let mut items = Vec::new();
    let mut diffs: Vec<(Id, f64)> = Vec::new();
    for v in &nodes {
        if let Some((pid, pidx)) = &parent_cluster {
            g.set_node(
                pid,
                GN {
                    idx: *pidx,
                    ..GN::default()
                },
            );
            if g.parent(v).is_none() {
                g.set_parent(v, Some(pid));
            }
        }
        if let Some(mut sub) = g.n_mut(v).sub.take() {
            let inner = GraphAttrs {
                rankdir: Some(sub.rankdir.clone()),
                nodesep: attrs.nodesep,
                ranksep: attrs.ranksep.map(|r| r + 25.0),
                marginx: Some(8.0),
                marginy: Some(8.0),
                ..GraphAttrs::default()
            };
            let idx = g.n(v).idx;
            let r = render_graph(&mut sub.g, inner, Some((v.clone(), idx)), ctx)?;
            let n = g.n_mut(v);
            n.width = Some(r.bbox.0);
            n.height = Some(r.bbox.1);
            n.sub = Some(sub);
            diffs.push((v.clone(), r.diff));
            items.push(DagreItem::Root(Box::new(r.root)));
        } else if g.child_count(v) == 0 {
            if let Some(i) = g.n(v).idx {
                items.push(DagreItem::Node(i));
            }
        }
    }
    dagre_layout(g, &attrs, ctx.counter)?;

    // Paint the nodes (`applyDagreLayoutResult`, `paintDagreLayoutCore`).
    let total = ctx.opts.title_total;
    let mut clusters = Vec::new();
    let mut translates: Vec<(Id, (f64, f64))> = Vec::new();
    for v in sort_nodes_by_hierarchy(g) {
        let n = g.n(&v).clone();
        if n.cluster_node {
            let (w, h) = (n.width.unwrap_or(0.0), n.height.unwrap_or(0.0));
            let diff = diffs.iter().find(|(k, _)| *k == v).map_or(0.0, |d| d.1);
            let y = n.y + total;
            translates.push((v.clone(), (n.x + diff - w / 2.0, y - h / 2.0 - 8.0)));
            continue;
        }
        let Some(i) = n.idx else { continue };
        let d = &mut ctx.data.nodes[i];
        d.x = Some(n.x);
        if g.child_count(&v) > 0 {
            d.y = Some(n.y);
            d.width = n.width;
            d.height = n.height.map(|h| h + total);
            clusters.push(i);
        } else {
            d.y = Some(n.y + total / 2.0);
            if let Some((w, h)) = n.out_size {
                d.width = Some(w);
                d.height = Some(h);
            }
        }
    }
    // Nested roots follow the cluster nodes in measure order.
    let cluster_ids = diffs.iter().map(|(id, _)| id);
    let mut root_items = items;
    for (item, id) in root_items
        .iter_mut()
        .filter(|i| matches!(i, DagreItem::Root(_)))
        .zip(cluster_ids)
    {
        if let (DagreItem::Root(r), Some((_, tr))) =
            (item, translates.iter().find(|(c, _)| c == id))
        {
            r.translate = *tr;
        }
    }

    // Edges (`getEdgesToRender`, `insertEdge`).
    let top = parent_cluster.is_none();
    let mut edges = Vec::new();
    for e in g.edges() {
        let ge = g.e(&e).clone();
        let Some(k) = ge.idx else { continue };
        edges.push(k);
        let r = ge.result.clone().unwrap_or(EdgeResult {
            points: Vec::new(),
            label: None,
        });
        let original: Vec<Point> = r
            .points
            .iter()
            .map(|p| Point {
                x: p.x,
                y: p.y + total / 2.0,
            })
            .collect();
        // The top level clips at the edge's own ends (`normalizeDagreEdge`),
        // nested roots at the graph's.
        let (start, end) = if top {
            (
                ctx.data.edges[k]
                    .start
                    .clone()
                    .unwrap_or_else(|| e.v.to_string()),
                ctx.data.edges[k]
                    .end
                    .clone()
                    .unwrap_or_else(|| e.w.to_string()),
            )
        } else {
            (e.v.to_string(), e.w.to_string())
        };
        let ends = |id: &str| -> Option<(Outline, Bounds)> {
            let n = g.node(id)?;
            // A cluster node has no `intersect`.
            if n.cluster_node {
                return None;
            }
            let d = &ctx.data.nodes[n.idx?];
            let outline = if d.is_group && !d.outline.is_some() {
                // `insertCluster` gives clusters `intersectRect`.
                Outline::Rect
            } else {
                d.outline.clone()
            };
            Some((
                outline,
                Bounds {
                    x: d.x?,
                    y: d.y?,
                    width: d.width?,
                    height: d.height?,
                },
            ))
        };
        let mut points = original.clone();
        if let (Some((to, tb)), Some((ho, hb))) = (ends(&start), ends(&end)) {
            if to.is_some() && ho.is_some() && points.len() >= 2 {
                let mut inner: Vec<Point> = points[1..points.len() - 1].to_vec();
                if let Some(&first) = inner.first() {
                    let s = to.intersect(tb, P::new(first.x, first.y)).unwrap();
                    inner.insert(0, Point { x: s.x, y: s.y });
                    let last = *inner.last().unwrap();
                    let t = ho.intersect(hb, P::new(last.x, last.y)).unwrap();
                    inner.push(Point { x: t.x, y: t.y });
                    points = inner;
                }
            }
        }
        let data_points = points.clone();
        let mut changed = false;
        let rect = |data: &LayoutData, id: &str| -> Option<RectLike> {
            let n = data.nodes.iter().find(|n| n.id == id)?;
            Some(RectLike {
                x: n.x?,
                y: n.y?,
                width: n.width?,
                height: n.height?,
                padding: None,
            })
        };
        if let Some(c) = &ge.to_cluster {
            if let Some(r) = rect(ctx.data, c) {
                points = cut_path_at_intersect(&original, &r);
                changed = true;
            }
        }
        if let Some(c) = &ge.from_cluster {
            if let Some(r) = rect(ctx.data, c) {
                let mut rev = points.clone();
                rev.reverse();
                points = cut_path_at_intersect(&rev, &r);
                points.reverse();
                changed = true;
            }
        }
        let d = &mut ctx.data.edges[k];
        d.points = Some(data_points.iter().map(|p| P::new(p.x, p.y)).collect());
        d.x = r.label.map(|p| p.x);
        d.y = r.label.map(|p| p.y);
        ctx.edges[k] = Some(DagreEdge {
            data_points,
            points,
            changed,
            original,
            label: r.label,
        });
    }

    // `getBBox()` of a nested root: the cluster's frame (`clusters.js`
    // `rect`), and the `diff` of the last cluster painted.
    let mut bbox = (0.0, 0.0);
    let mut diff = 0.0;
    for v in g.nodes() {
        let n = g.n(&v);
        if n.cluster_node || g.child_count(&v) == 0 {
            continue;
        }
        let Some(i) = n.idx else { continue };
        let d = &ctx.data.nodes[i];
        if !d.is_group {
            continue;
        }
        let w = d.width.unwrap_or(0.0);
        let padding = d.padding.unwrap_or(0.0);
        let lw = d.label_bbox.as_ref().map_or(0.0, |b| b.width);
        let width = if w <= lw + padding { lw + padding } else { w };
        diff = if w <= lw + padding {
            (width - w) / 2.0 - padding
        } else {
            -padding
        };
        if parent_cluster.as_ref().is_some_and(|(pid, _)| *pid == v) {
            bbox = (
                f64::from(width as f32),
                f64::from(d.height.unwrap_or(0.0) as f32),
            );
        }
    }
    Ok(Rendered {
        root: DagreRoot {
            translate: (0.0, 0.0),
            clusters,
            edges,
            items: root_items,
        },
        bbox,
        diff,
    })
}

/// Lays `data` out the way Mermaid's dagre renderer does. Writes node
/// centers and sizes into `data` (in the coordinates of their root).
/// `counter` is lodash's `uniqueId` counter.
pub(crate) fn layout(
    data: &mut LayoutData,
    opts: DagreOptions,
    counter: &mut u64,
) -> Result<DagreLayout, String> {
    let mut g: MGraph = Graph::new(true, true, true, |_| GN::default(), GE::default);
    for (i, n) in data.nodes.iter().enumerate() {
        let id = Id::from(n.id.as_str());
        // A group without children is drawn as an ordinary node, with the
        // size it was given.
        let sized = !n.is_group
            || !data
                .nodes
                .iter()
                .any(|c| c.parent_id.as_deref() == Some(n.id.as_str()));
        g.set_node(
            &id,
            GN {
                idx: Some(i),
                width: if sized { n.width } else { None },
                height: if sized { n.height } else { None },
                ..GN::default()
            },
        );
        if let Some(p) = &n.parent_id {
            g.set_parent(&id, Some(&Id::from(p.as_str())));
        }
    }
    for (k, e) in data.edges.iter().enumerate() {
        let (Some(s), Some(t)) = (&e.start, &e.end) else {
            continue;
        };
        if s == t {
            return Err("dagre: self loops are not supported yet".into());
        }
        g.set_edge(
            &Id::from(s.as_str()),
            &Id::from(t.as_str()),
            Some(&Id::from(e.id.as_str())),
            Some(GE {
                idx: Some(k),
                minlen: e.render.minlen,
                width: Some(e.width.unwrap_or(0.0)),
                height: Some(e.height.unwrap_or(0.0)),
                ..GE::default()
            }),
        );
    }
    let mut db = Db::default();
    adjust_clusters_and_edges(&mut g, &mut db);
    let rankdir = data.direction.clone();
    extractor(
        &mut g,
        rankdir.as_deref().unwrap_or("undefined"),
        &db,
        data,
        0,
    );
    let attrs = GraphAttrs {
        rankdir,
        nodesep: Some(opts.nodesep),
        ranksep: Some(opts.ranksep),
        marginx: Some(8.0),
        marginy: Some(8.0),
        ..GraphAttrs::default()
    };
    let mut ctx = Ctx {
        edges: vec![None; data.edges.len()],
        data,
        opts,
        counter,
    };
    let r = render_graph(&mut g, attrs, None, &mut ctx)?;
    Ok(DagreLayout {
        edges: ctx.edges,
        root: r.root,
    })
}

/// `utils.roundNumber`.
fn round_number(num: f64, precision: i32) -> f64 {
    let factor = 10f64.powi(precision);
    js_round(num * factor) / factor
}

/// `Math.round`.
pub(crate) fn js_round(x: f64) -> f64 {
    let f = x.floor();
    if x - f >= 0.5 {
        f + 1.0
    } else {
        f
    }
}

fn distance(a: Point, b: Point) -> f64 {
    ((b.x - a.x).powi(2) + (b.y - a.y).powi(2)).sqrt()
}

/// `utils.calcLabelPosition`.
pub(crate) fn calc_label_position(points: &[Point]) -> Option<Point> {
    if points.len() == 1 {
        return Some(points[0]);
    }
    let mut total = 0.0;
    let mut prev: Option<Point> = None;
    for &p in points {
        total += prev.map_or(0.0, |q| distance(p, q));
        prev = Some(p);
    }
    calculate_point(points, total / 2.0)
}

/// `calculatePoint`: the point `d` along the polyline.
pub(crate) fn calculate_point(points: &[Point], d: f64) -> Option<Point> {
    let mut remaining = d;
    let mut prev: Option<Point> = None;
    for &p in points {
        if let Some(q) = prev {
            let d = distance(p, q);
            if d == 0.0 {
                return Some(q);
            }
            if d < remaining {
                remaining -= d;
            } else {
                let ratio = remaining / d;
                if ratio <= 0.0 {
                    return Some(q);
                }
                if ratio >= 1.0 {
                    return Some(p);
                }
                return Some(Point {
                    x: round_number((1.0 - ratio) * q.x + ratio * p.x, 5),
                    y: round_number((1.0 - ratio) * q.y + ratio * p.y, 5),
                });
            }
        }
        prev = Some(p);
    }
    None
}
