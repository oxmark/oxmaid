//! Hands the ELK graph Mermaid built ([`ElkLayoutState`]) to the ELK Layered
//! port the way elkjs hands its JSON to ELK (`JsonImporter.transform`), lays
//! it out, and reads the result back the way Mermaid reads elkjs's output.
//!
//! The element order follows the importer: nodes in pre-order (root first),
//! node labels as the pre-order meets them, the root's edges in order, then
//! the edge labels.

use super::elk_options::set_option;
use super::geometry::P;
use super::render::{ElkLayoutState, ElkSection, ElkShapeResult};
use super::LayoutOptions;
use crate::elk::graph::{Connectable, ElkEdge, ElkGraph, ElkIndex, ElkLabel, ElkNode};
use crate::elk::layered::options::{
    CycleBreakingStrategy, LayeringStrategy, NodePlacementStrategy,
};
use crate::elk::layered::props::{
    CrossingMinimizationForceNodeModelOrder, CycleBreakingStrategyProp, LayeringStrategyProp,
    MergeEdges, NodePlacementStrategyProp, Props,
};
use crate::elk::layered::recursive_graph_layout_engine;
use std::collections::HashMap;

/// The ELK graph and where each part of the Mermaid graph went in it.
pub(crate) struct ElkImport {
    pub graph: ElkGraph,
    /// ELK node of each arena node.
    pub nodes: Vec<Option<ElkIndex>>,
    /// ELK labels of each arena node.
    pub node_labels: Vec<Vec<ElkIndex>>,
    /// ELK edge of each edge of `elk_graph.edges`.
    pub edges: Vec<ElkIndex>,
    /// ELK labels of each edge.
    pub edge_labels: Vec<Vec<ElkIndex>>,
}

/// `transformProperties`.
fn transform_properties(options: Option<&LayoutOptions>, props: &mut Props) {
    for (k, v) in options.map_or(&[][..], |o| &o.0[..]) {
        if let Some(value) = v.as_elk_string() {
            set_option(props, k, &value);
        }
    }
}

fn finite(v: Option<f64>) -> f64 {
    v.filter(|v| v.is_finite()).unwrap_or(0.0)
}

fn new_label(
    g: &mut ElkGraph,
    text: Option<&str>,
    options: Option<&LayoutOptions>,
    size: (Option<f64>, Option<f64>, Option<f64>, Option<f64>),
) -> ElkIndex {
    let mut label = ElkLabel {
        text: text.unwrap_or("").to_string(),

        x: finite(size.0),
        y: finite(size.1),
        width: finite(size.2),
        height: finite(size.3),
        props: Props::default(),
    };
    transform_properties(options, &mut label.props);
    g.labels.push(label);
    g.labels.len() as ElkIndex - 1
}

/// `JsonImporter.transform` of the graph Mermaid built.
pub(crate) fn import(state: &ElkLayoutState) -> Result<ElkImport, String> {
    let mut im = ElkImport {
        graph: ElkGraph::default(),
        nodes: vec![None; state.nodes.len()],
        node_labels: vec![Vec::new(); state.nodes.len()],
        edges: Vec::new(),
        edge_labels: Vec::new(),
    };
    let mut root = ElkNode {
        id: "root".into(),
        ..ElkNode::default()
    };
    transform_properties(Some(&state.elk_graph.layout_options), &mut root.props);
    im.graph.nodes.push(root);
    for &c in &state.elk_graph.children {
        transform_node(state, c, 0, &mut im);
    }

    // elkjs's `nodeIdMap` and `portIdMap`: the root is not registered, so a
    // node may be called `root` too. The first shape with an id wins.
    let mut node_ids: HashMap<&str, ElkIndex> = HashMap::new();
    for (i, n) in im.graph.nodes.iter().enumerate().skip(1) {
        node_ids.entry(n.id.as_str()).or_insert(i as ElkIndex);
    }
    let mut port_ids: HashMap<&str, ElkIndex> = HashMap::new();
    for (i, p) in im.graph.ports.iter().enumerate() {
        port_ids.entry(p.id.as_str()).or_insert(i as ElkIndex);
    }
    let mut edges = Vec::with_capacity(state.elk_graph.edges.len());
    for ej in &state.elk_graph.edges {
        let mut sources = Vec::with_capacity(ej.sources.len());
        let mut targets = Vec::with_capacity(ej.targets.len());
        for (ids, list) in [(&ej.sources, &mut sources), (&ej.targets, &mut targets)] {
            for id in ids {
                let shape = if let Some(&n) = node_ids.get(id.as_str()) {
                    Connectable::Node(n)
                } else if let Some(&p) = port_ids.get(id.as_str()) {
                    Connectable::Port(p)
                } else {
                    return Err(format!("Referenced shape does not exist: {id}"));
                };
                list.push(shape);
            }
        }
        edges.push((sources, targets));
    }
    drop((node_ids, port_ids));

    let mut edge_labels: Vec<(ElkIndex, usize, usize)> = Vec::new();
    for ((k, ej), (sources, targets)) in state.elk_graph.edges.iter().enumerate().zip(edges) {
        let e = im.graph.edges.len() as ElkIndex;
        let mut edge = ElkEdge {
            id: ej.id.clone(),
            container: Some(0),
            ..ElkEdge::default()
        };
        edge.sources = sources;
        edge.targets = targets;
        // `edgeLabels` and the other options live on the labels; Mermaid sets
        // none on the edge itself.
        im.graph.edges.push(edge);
        im.graph.nodes[0].edges.push(e);
        for l in 0..ej.labels.len() {
            edge_labels.push((e, k, l));
        }
        im.graph.update_containment(e);
        im.edges.push(e);
        im.edge_labels.push(Vec::new());
    }
    for (e, k, l) in edge_labels {
        let lj = &state.elk_graph.edges[k].labels[l];
        let label = new_label(
            &mut im.graph,
            lj.text.as_deref(),
            Some(&lj.layout_options),
            (None, None, Some(lj.width), Some(lj.height)),
        );
        im.graph.edges[e as usize].labels.push(label);
        im.edge_labels[k].push(label);
    }
    Ok(im)
}

fn transform_node(state: &ElkLayoutState, i: usize, parent: ElkIndex, im: &mut ElkImport) {
    let nj = &state.nodes[i];
    let n = im.graph.nodes.len() as ElkIndex;
    let mut node = ElkNode {
        id: nj.id.clone(),
        parent: Some(parent),
        x: finite(nj.x),
        y: finite(nj.y),
        width: finite(nj.width),
        height: finite(nj.height),
        ..ElkNode::default()
    };
    transform_properties(nj.layout_options.as_ref(), &mut node.props);
    im.graph.nodes.push(node);
    im.graph.nodes[parent as usize].children.push(n);
    im.nodes[i] = Some(n);
    for l in nj.labels.iter().flatten() {
        let label = new_label(
            &mut im.graph,
            l.text.as_deref(),
            None,
            (l.x, l.y, Some(l.width), Some(l.height)),
        );
        im.graph.nodes[n as usize].labels.push(label);
        im.node_labels[i].push(label);
    }
    for &c in nj.children.iter().flatten() {
        transform_node(state, c, n, im);
    }
}

/// Whether an `elk.algorithm` value names ELK Layered (by id or id suffix).
fn is_supported(algorithm: &str) -> bool {
    const IDS: [&str; 3] = [
        "org.eclipse.elk.layered",
        "org.eclipse.elk.box",
        "org.eclipse.elk.rectpacking",
    ];
    let a = algorithm.trim();
    a.is_empty()
        || IDS
            .iter()
            .any(|id| *id == a || id.ends_with(&format!(".{a}")))
}

/// Fails when a node asks for an ELK algorithm that is not ported (only
/// layered, box and rectpacking are).
fn check_algorithms(state: &ElkLayoutState) -> Result<(), String> {
    let options = std::iter::once(Some(&state.elk_graph.layout_options))
        .chain(state.nodes.iter().map(|n| n.layout_options.as_ref()))
        .flatten();
    for o in options {
        if let Some(algorithm) = o.get("elk.algorithm").and_then(|v| v.as_elk_string()) {
            if !is_supported(&algorithm) {
                return Err(format!("unsupported ELK algorithm {algorithm}"));
            }
        }
    }
    Ok(())
}

/// Replaces the ELK Layered strategies the port lacks with the ones it has
/// (those of Mermaid's default preset), which the engine would panic on. The
/// `elk` configuration can name any of them.
fn use_ported_strategies(graph: &mut ElkGraph) {
    for node in &mut graph.nodes {
        if node.children.is_empty() {
            continue;
        }
        let props = &mut node.props;
        if props.get::<CycleBreakingStrategyProp>() != CycleBreakingStrategy::DepthFirst {
            props.set::<CycleBreakingStrategyProp>(CycleBreakingStrategy::DepthFirst);
        }
        if props.get::<LayeringStrategyProp>() != LayeringStrategy::NetworkSimplex {
            props.set::<LayeringStrategyProp>(LayeringStrategy::NetworkSimplex);
        }
        if props.get::<NodePlacementStrategyProp>() != NodePlacementStrategy::BrandesKoepf {
            props.set::<NodePlacementStrategyProp>(NodePlacementStrategy::BrandesKoepf);
        }
        if props.get::<CrossingMinimizationForceNodeModelOrder>() {
            props.set::<CrossingMinimizationForceNodeModelOrder>(false);
        }
        if props.get::<MergeEdges>() {
            props.set::<MergeEdges>(false);
        }
    }
}

/// `elk.layout(graph)`: lays the graph out with ELK Layered and stores the
/// result (node boxes, node labels, edge sections and labels) on `state`.
pub(crate) fn run_elk(state: &mut ElkLayoutState) -> Result<(), String> {
    check_algorithms(state)?;
    let mut im = import(state)?;
    use_ported_strategies(&mut im.graph);
    recursive_graph_layout_engine::layout(&mut im.graph);
    read_back(state, &im);
    Ok(())
}

/// Copies the layout of `im.graph` onto `state`, as elkjs writes it into its
/// JSON.
pub(crate) fn read_back(state: &mut ElkLayoutState, im: &ElkImport) {
    let g = &im.graph;
    for (i, n) in im.nodes.iter().enumerate() {
        let Some(n) = n else {
            continue;
        };
        let node = &g.nodes[*n as usize];
        state.nodes[i].result = Some(ElkShapeResult {
            x: node.x,
            y: node.y,
            width: node.width,
            height: node.height,
        });
        if let Some(labels) = state.nodes[i].labels.as_mut() {
            for (label, &l) in labels.iter_mut().zip(&im.node_labels[i]) {
                let el = &g.labels[l as usize];
                label.x = Some(el.x);
                label.y = Some(el.y);
                label.width = el.width;
                label.height = el.height;
            }
        }
    }
    for (k, &e) in im.edges.iter().enumerate() {
        let edge = &g.edges[e as usize];
        let ej = &mut state.elk_graph.edges[k];
        ej.sections = edge
            .sections
            .iter()
            .map(|s| ElkSection {
                start_point: P::new(s.start.x, s.start.y),
                end_point: P::new(s.end.x, s.end.y),
                bend_points: s.bends.iter().map(|b| P::new(b.x, b.y)).collect(),
            })
            .collect();
        for (label, &l) in ej.labels.iter_mut().zip(&im.edge_labels[k]) {
            let el = &g.labels[l as usize];
            label.x = el.x;
            label.y = el.y;
            label.width = el.width;
            label.height = el.height;
        }
    }
}
