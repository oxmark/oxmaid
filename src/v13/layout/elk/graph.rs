//! The ELK JSON graph the adapter builds (`ElkNode`, `ElkPort`, `ElkExtendedEdge`, `ElkLabel`
//! of `elkjs/lib/elk-api`), and `layoutSync` (`packages/layout-elk/src/sync.ts`, Mermaid
//! 13.0.0) over the crate's elkjs port: elkjs's `JsonImporter.transform`, ELK's
//! `RecursiveGraphLayoutEngine`, and the importer's `transferLayout` back into the JSON objects
//! with `elk.json.shapeCoords` and `elk.json.edgeCoords` at `ROOT`, as the adapter sets them.

use std::collections::HashMap;

use crate::elk::graph::{Connectable, ElkEdge, ElkGraph, ElkIndex, ElkLabel, ElkNode, ElkPort};
use crate::elk::layered::props::Props;
use crate::elk::layered::recursive_graph_layout_engine;
use crate::elk::mermaid::elk_options::set_option;
use crate::v13::core::layout::types::Point;

/// A JSON object's `layoutOptions`: keys in insertion order, a later write to a key keeps its
/// place (JavaScript object semantics).
#[derive(Clone, Debug, Default)]
pub(crate) struct Options(pub Vec<(&'static str, String)>);

impl Options {
    /// `options[key] = value`.
    pub(crate) fn set(&mut self, key: &'static str, value: String) {
        match self.0.iter_mut().find(|(k, _)| *k == key) {
            Some((_, v)) => *v = value,
            None => self.0.push((key, value)),
        }
    }

    /// `options[key] = value` for a defined value; `undefined` leaves the key out.
    pub(crate) fn set_opt(&mut self, key: &'static str, value: Option<String>) {
        if let Some(v) = value {
            self.set(key, v);
        }
    }

    pub(crate) fn get(&self, key: &str) -> Option<&str> {
        self.0
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, v)| v.as_str())
    }
}

/// An `ElkPort` of the input.
#[derive(Clone, Debug, Default)]
pub(crate) struct JPort {
    pub id: String,
    /// `x`, `y` when the adapter pins it.
    pub at: Option<(f64, f64)>,
    pub options: Options,
}

/// An `ElkLabel` of an edge.
#[derive(Clone, Debug, Default)]
pub(crate) struct JLabel {
    pub text: &'static str,
    pub width: f64,
    pub height: f64,
    pub options: Options,
    /// `x`, `y`, `width`, `height` after layout.
    pub laid: Option<(f64, f64, f64, f64)>,
}

/// An `ElkExtendedEdge`.
#[derive(Clone, Debug, Default)]
pub(crate) struct JEdge {
    pub id: String,
    pub source: String,
    pub target: String,
    pub labels: Vec<JLabel>,
    /// `sections` after layout, each as its points (start, bends, end), root coordinates.
    pub sections: Vec<Vec<Point>>,
}

/// An `ElkNode`: the root, a group (`children` and `edges` set) or a node (`width`, `height`).
#[derive(Clone, Debug, Default)]
pub(crate) struct JNode {
    pub id: String,
    pub group: bool,
    pub width: Option<f64>,
    pub height: Option<f64>,
    pub options: Options,
    pub ports: Vec<JPort>,
    pub children: Vec<usize>,
    pub edges: Vec<usize>,
    /// `x`, `y`, `width`, `height` after layout, root coordinates.
    pub laid: (f64, f64, f64, f64),
}

/// The whole input: node 0 is the root.
#[derive(Clone, Debug, Default)]
pub(crate) struct JGraph {
    pub nodes: Vec<JNode>,
    pub edges: Vec<JEdge>,
}

fn props_of(options: &Options) -> Props {
    let mut props = Props::default();
    for (k, v) in &options.0 {
        set_option(&mut props, k, v);
    }
    props
}

fn finite(v: Option<f64>) -> f64 {
    v.filter(|v| v.is_finite()).unwrap_or(0.0)
}

/// Where each part of the JSON graph went in the ELK graph.
struct Import {
    graph: ElkGraph,
    nodes: Vec<ElkIndex>,
    /// ELK edge and labels of each JSON edge, in JSON edge order.
    edges: Vec<Option<(ElkIndex, Vec<ElkIndex>)>>,
}

/// `JsonImporter.transform`: nodes in pre-order (each with its ports, collecting its edges),
/// then the edges in that order, then their labels.
fn import(j: &JGraph) -> Result<Import, String> {
    let mut im = Import {
        graph: ElkGraph::default(),
        nodes: vec![0; j.nodes.len()],
        edges: vec![None; j.edges.len()],
    };
    let mut edge_order: Vec<(ElkIndex, usize)> = Vec::new();
    // Pre-order, iteratively: (json node, elk parent).
    let mut stack: Vec<(usize, Option<ElkIndex>)> = vec![(0, None)];
    while let Some((jn, parent)) = stack.pop() {
        let node = &j.nodes[jn];
        let n = im.graph.nodes.len() as ElkIndex;
        im.graph.nodes.push(ElkNode {
            id: node.id.clone(),
            parent,
            width: finite(node.width),
            height: finite(node.height),
            props: props_of(&node.options),
            ..ElkNode::default()
        });
        if let Some(p) = parent {
            im.graph.nodes[p as usize].children.push(n);
        }
        im.nodes[jn] = n;
        for port in &node.ports {
            let p = im.graph.ports.len() as ElkIndex;
            let (x, y) = port.at.unwrap_or((0.0, 0.0));
            im.graph.ports.push(ElkPort {
                id: port.id.clone(),
                parent: n,
                x: finite(Some(x)),
                y: finite(Some(y)),
                props: props_of(&port.options),
                ..ElkPort::default()
            });
            im.graph.nodes[n as usize].ports.push(p);
        }
        for &e in &node.edges {
            edge_order.push((n, e));
        }
        for &c in node.children.iter().rev() {
            stack.push((c, Some(n)));
        }
    }

    // `nodeIdMap` and `portIdMap`: the root is not registered; the first shape with an id wins.
    let mut node_ids: HashMap<&str, ElkIndex> = HashMap::new();
    for (i, n) in im.graph.nodes.iter().enumerate().skip(1) {
        node_ids.entry(n.id.as_str()).or_insert(i as ElkIndex);
    }
    let mut port_ids: HashMap<&str, ElkIndex> = HashMap::new();
    for (i, p) in im.graph.ports.iter().enumerate() {
        port_ids.entry(p.id.as_str()).or_insert(i as ElkIndex);
    }
    let resolve = |id: &str| -> Result<Connectable, String> {
        if let Some(&n) = node_ids.get(id) {
            Ok(Connectable::Node(n))
        } else if let Some(&p) = port_ids.get(id) {
            Ok(Connectable::Port(p))
        } else {
            Err(format!("Referenced shape does not exist: {id}"))
        }
    };
    let mut ends = Vec::with_capacity(edge_order.len());
    for &(_, e) in &edge_order {
        let je = &j.edges[e];
        ends.push((resolve(&je.source)?, resolve(&je.target)?));
    }
    drop((node_ids, port_ids));

    for (&(container, e), (s, t)) in edge_order.iter().zip(ends) {
        let ei = im.graph.edges.len() as ElkIndex;
        im.graph.edges.push(ElkEdge {
            id: j.edges[e].id.clone(),
            container: Some(container),
            sources: vec![s],
            targets: vec![t],
            ..ElkEdge::default()
        });
        im.graph.nodes[container as usize].edges.push(ei);
        im.graph.update_containment(ei);
        im.edges[e] = Some((ei, Vec::new()));
    }
    for &(_, e) in &edge_order {
        let Some((ei, _)) = im.edges[e] else {
            continue;
        };
        for l in &j.edges[e].labels {
            let li = im.graph.labels.len() as ElkIndex;
            im.graph.labels.push(ElkLabel {
                text: l.text.to_string(),
                x: 0.0,
                y: 0.0,
                width: finite(Some(l.width)),
                height: finite(Some(l.height)),
                props: props_of(&l.options),
            });
            im.graph.edges[ei as usize].labels.push(li);
            if let Some((_, ls)) = im.edges[e].as_mut() {
                ls.push(li);
            }
        }
    }
    Ok(im)
}

/// `layoutSync`: lays `j` out and writes the layout into it, in root coordinates.
/// `false`, with `j` untouched, where Mermaid's ELK throws on an edge it cannot route.
pub(crate) fn layout_sync(j: &mut JGraph) -> Result<bool, String> {
    let mut im = import(j)?;
    recursive_graph_layout_engine::layout(&mut im.graph);
    let g = &im.graph;
    if g.unroutable {
        return Ok(false);
    }
    // `recordGlobalCoords`: a shape's position plus its parent's, in pre-order.
    let mut global = vec![(0.0, 0.0); g.nodes.len()];
    for (i, n) in g.nodes.iter().enumerate() {
        let (dx, dy) = n.parent.map_or((0.0, 0.0), |p| global[p as usize]);
        global[i] = (n.x + dx, n.y + dy);
    }
    for (jn, &n) in im.nodes.iter().enumerate() {
        let node = &g.nodes[n as usize];
        let (dx, dy) = node.parent.map_or((0.0, 0.0), |p| global[p as usize]);
        // The root's own position is written as is.
        let (x, y) = if node.parent.is_some() {
            (node.x + dx, node.y + dy)
        } else {
            (node.x, node.y)
        };
        j.nodes[jn].laid = (x, y, node.width, node.height);
    }
    for (je, slot) in im.edges.iter().enumerate() {
        let Some((e, labels)) = slot else {
            continue;
        };
        let edge = &g.edges[*e as usize];
        let (dx, dy) = edge.container.map_or((0.0, 0.0), |c| global[c as usize]);
        let at = |x: f64, y: f64| Point {
            x: x + dx,
            y: y + dy,
        };
        j.edges[je].sections = edge
            .sections
            .iter()
            .map(|s| {
                let mut pts = Vec::with_capacity(s.bends.len() + 2);
                pts.push(at(s.start.x, s.start.y));
                pts.extend(s.bends.iter().map(|b| at(b.x, b.y)));
                pts.push(at(s.end.x, s.end.y));
                pts
            })
            .collect();
        for (jl, &l) in j.edges[je].labels.iter_mut().zip(labels) {
            let label = &g.labels[l as usize];
            jl.laid = Some((label.x + dx, label.y + dy, label.width, label.height));
        }
    }
    Ok(true)
}
