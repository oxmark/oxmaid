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

/// The routes, by `data.edges` index, and the paint order of the nodes.
pub(crate) struct DagreLayout {
    pub edges: Vec<Option<DagreEdge>>,
    /// `sortNodesByHierarchy`, as `data.nodes` indices.
    pub paint_order: Vec<usize>,
    /// The edges in dagre's graph order (paint order), as `data.edges`
    /// indices.
    pub edge_order: Vec<usize>,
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

/// Lays `data` out the way Mermaid's dagre renderer does, when no cluster
/// needs a recursive render. Writes node centers and sizes into `data`.
/// `counter` is lodash's `uniqueId` counter.
pub(crate) fn layout(
    data: &mut LayoutData,
    opts: DagreOptions,
    counter: &mut u64,
) -> Result<DagreLayout, String> {
    let mut g: MGraph = Graph::new(true, true, true, |_| GN::default(), GE::default);
    for (i, n) in data.nodes.iter().enumerate() {
        let id = Id::from(n.id.as_str());
        g.set_node(
            &id,
            GN {
                idx: Some(i),
                width: if n.is_group { None } else { n.width },
                height: if n.is_group { None } else { n.height },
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
    if adjust_clusters_and_edges(&mut g, &mut db) {
        return Err("dagre: clusters without external links are not supported yet".into());
    }
    let attrs = GraphAttrs {
        rankdir: data.direction.clone(),
        nodesep: Some(opts.nodesep),
        ranksep: Some(opts.ranksep),
        marginx: Some(8.0),
        marginy: Some(8.0),
        ..GraphAttrs::default()
    };
    dagre_layout(&mut g, &attrs, counter)?;

    // `applyDagreLayoutResult`.
    let total = opts.title_total;
    for v in g.nodes() {
        let n = g.n(&v);
        let Some(i) = n.idx else { continue };
        let d = &mut data.nodes[i];
        d.x = Some(n.x);
        if g.child_count(&v) > 0 {
            d.y = Some(n.y);
            d.width = n.width;
            d.height = n.height.map(|h| h + total);
        } else {
            d.y = Some(n.y + total / 2.0);
            if let Some((w, h)) = n.out_size {
                d.width = Some(w);
                d.height = Some(h);
            }
        }
    }
    let bounds = |data: &LayoutData, id: &str| -> Option<(usize, Bounds)> {
        let i = data.nodes.iter().position(|n| n.id == id)?;
        let n = &data.nodes[i];
        Some((
            i,
            Bounds {
                x: n.x?,
                y: n.y?,
                width: n.width?,
                height: n.height?,
            },
        ))
    };
    let mut out = vec![None; data.edges.len()];
    for e in g.edges() {
        let ge = g.e(&e);
        let Some(k) = ge.idx else { continue };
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
        // `insertEdge`: clip at the end nodes' outlines.
        // `normalizeDagreEdge` keeps the edge's own ends (clusters included).
        let start = data.edges[k].start.clone().unwrap_or_else(|| e.v.to_string());
        let end = data.edges[k].end.clone().unwrap_or_else(|| e.w.to_string());
        let tail = bounds(data, &start);
        let head = bounds(data, &end);
        let mut points = original.clone();
        // Clusters get `intersectRect` from `insertCluster`.
        let outline_of = |i: usize| -> Outline {
            let n = &data.nodes[i];
            if n.is_group && !n.outline.is_some() {
                Outline::Rect
            } else {
                n.outline.clone()
            }
        };
        if let (Some((ti, tb)), Some((hi, hb))) = (tail, head) {
            let (to, ho) = (&outline_of(ti), &outline_of(hi));
            if to.is_some() && ho.is_some() && points.len() >= 2 {
                let mut inner: Vec<Point> = points[1..points.len() - 1].to_vec();
                let first = inner.first().copied();
                if let Some(first) = first {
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
            if let Some(r) = rect(data, c) {
                points = cut_path_at_intersect(&original, &r);
                changed = true;
            }
        }
        if let Some(c) = &ge.from_cluster {
            if let Some(r) = rect(data, c) {
                let mut rev = points.clone();
                rev.reverse();
                points = cut_path_at_intersect(&rev, &r);
                points.reverse();
                changed = true;
            }
        }
        let d = &mut data.edges[k];
        d.points = Some(data_points.iter().map(|p| P::new(p.x, p.y)).collect());
        d.x = r.label.map(|p| p.x);
        d.y = r.label.map(|p| p.y);
        out[k] = Some(DagreEdge {
            data_points,
            points,
            changed,
            original,
            label: r.label,
        });
    }
    let paint_order = sort_nodes_by_hierarchy(&g)
        .iter()
        .filter_map(|v| g.n(v).idx)
        .collect();
    let edge_order = g.edge_iter().filter_map(|(_, e)| e.idx).collect();
    Ok(DagreLayout {
        edges: out,
        paint_order,
        edge_order,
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
    let mut remaining = total / 2.0;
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
