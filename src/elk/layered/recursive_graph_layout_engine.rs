//! The part of `RecursiveGraphLayoutEngine` (with `LayoutAlgorithmResolver`)
//! that Mermaid's graphs need: every node with children is laid out by ELK
//! Layered, either together with its descendants (`INCLUDE_CHILDREN`) or
//! bottom up (`SEPARATE_CHILDREN`), or by the box or rectangle packing
//! layouters (always bottom up: they support no hierarchy).

use std::collections::VecDeque;

use super::elk_layered::ElkLayered;
use super::layered_layout_provider;
use super::options::*;
use super::props::*;
use super::transform::elk_util::{all_outgoing_edges, is_selfloop, shape_node};
use crate::elk::core::util::box_layout_provider;
use crate::elk::graph::{ElkGraph, ElkIndex};
use crate::elk::math::KVector;
use crate::elk::rectpacking::rect_packing_layout_provider;

/// The layout algorithms elkjs registers.
const ALGORITHM_IDS: &[&str] = &[
    "org.eclipse.elk.layered",
    "org.eclipse.elk.stress",
    "org.eclipse.elk.mrtree",
    "org.eclipse.elk.radial",
    "org.eclipse.elk.force",
    "org.eclipse.elk.disco",
    "org.eclipse.elk.sporeOverlap",
    "org.eclipse.elk.sporeCompaction",
    "org.eclipse.elk.rectpacking",
    "org.eclipse.elk.box",
    "org.eclipse.elk.fixed",
    "org.eclipse.elk.random",
];

/// `LayoutMetaDataService.getAlgorithmDataBySuffix(suffix)`.
fn algorithm_by_suffix(suffix: &str) -> Option<&'static str> {
    if suffix.is_empty() {
        return None;
    }
    let mut data = None;
    for &id in ALGORITHM_IDS {
        if id.ends_with(suffix)
            && (suffix.len() == id.len() || id.as_bytes()[id.len() - suffix.len() - 1] == b'.')
        {
            if data.is_some() {
                return None;
            }
            data = Some(id);
        }
    }
    data
}

/// The `RESOLVED_ALGORITHM` that `LayoutAlgorithmResolver` gives a node.
fn resolved_algorithm(g: &ElkGraph, n: ElkIndex) -> Option<&'static str> {
    let node = &g.nodes[n as usize];
    if node.props.get::<NoLayout>() {
        return None;
    }
    let algorithm_id = node.props.get::<Algorithm>();
    if let Some(id) = algorithm_id.as_deref().and_then(algorithm_by_suffix) {
        return Some(id);
    }
    if !node.children.is_empty() || node.props.get::<InsideSelfLoopsActivate>() {
        match algorithm_id.as_deref().map(str::trim) {
            None | Some("") => Some("org.eclipse.elk.layered"),
            Some(id) => panic!("Layout algorithm '{id}' not found for {}", node.id),
        }
    } else {
        None
    }
}

/// Lays out the whole graph (`RecursiveGraphLayoutEngine.layout`). Panics
/// on algorithms other than ELK Layered, Box and Rectangle Packing.
pub(crate) fn layout(graph: &mut ElkGraph) {
    let mut elk_layered = ElkLayered::default();
    layout_with(graph, &mut |g, n| {
        layered_layout_provider::layout(&mut elk_layered, g, n)
    });
}

/// [`layout`] with the layered layout provider replaced by `provider`.
pub(crate) fn layout_with(graph: &mut ElkGraph, provider: &mut dyn FnMut(&mut ElkGraph, ElkIndex)) {
    // DeprecatedLayoutOptionReplacer: no deprecated option is supported.
    layout_recursively(graph, 0, provider);
}

/// `layoutRecursively(layoutNode, testController, progressMonitor)`.
fn layout_recursively(
    g: &mut ElkGraph,
    layout_node: ElkIndex,
    provider: &mut dyn FnMut(&mut ElkGraph, ElkIndex),
) -> Vec<ElkIndex> {
    if g.nodes[layout_node as usize].props.get::<NoLayout>() {
        return Vec::new();
    }
    let has_children = !g.nodes[layout_node as usize].children.is_empty();
    let inside_self_loops = gather_inside_self_loops(g, layout_node);
    let has_inside_self_loops = !inside_self_loops.is_empty();
    if !(has_children || has_inside_self_loops) {
        return Vec::new();
    }
    let algorithm_data = resolved_algorithm(g, layout_node).unwrap_or_else(|| {
        panic!("Resolved algorithm is not set; apply a LayoutAlgorithmResolver before computing layout.")
    });
    let layered = algorithm_data == "org.eclipse.elk.layered";
    // Of the ported algorithms (ELK Layered, Box, Rectangle Packing), only
    // ELK Layered supports inside self loops, compound graphs and clusters.
    let supports_inside_self_loops = layered;
    evaluate_hierarchy_handling_inheritance(g, layout_node);
    if !has_children && has_inside_self_loops && !supports_inside_self_loops {
        return Vec::new();
    }
    let mut children_inside_self_loops = Vec::new();
    if g.nodes[layout_node as usize]
        .props
        .get::<HierarchyHandlingProp>()
        == HierarchyHandling::IncludeChildren
        && layered
    {
        if g.nodes[layout_node as usize].props.get::<TopdownLayout>() {
            panic!("Topdown layout cannot be used together with hierarchy handling.");
        }
        let mut node_queue: VecDeque<ElkIndex> = g.nodes[layout_node as usize]
            .children
            .iter()
            .copied()
            .collect();
        while let Some(node) = node_queue.pop_front() {
            evaluate_hierarchy_handling_inheritance(g, node);
            let stop_hierarchy = g.nodes[node as usize].props.get::<HierarchyHandlingProp>()
                == HierarchyHandling::SeparateChildren;
            if stop_hierarchy
                || (g.nodes[node as usize].props.has::<Algorithm>()
                    && resolved_algorithm(g, node) != Some(algorithm_data))
            {
                let child_layout_self_loops = layout_recursively(g, node, provider);
                children_inside_self_loops.extend(child_layout_self_loops);
                g.nodes[node as usize]
                    .props
                    .set::<HierarchyHandlingProp>(HierarchyHandling::SeparateChildren);
                apply_configured_node_scaling(g, node);
            } else {
                node_queue.extend(g.nodes[node as usize].children.iter().copied());
            }
        }
    } else {
        if g.nodes[layout_node as usize].props.get::<TopdownLayout>() {
            panic!("unsupported: topdown layout");
        }
        for child in g.nodes[layout_node as usize].children.clone() {
            let child_layout_self_loops = layout_recursively(g, child, provider);
            children_inside_self_loops.extend(child_layout_self_loops);
            apply_configured_node_scaling(g, child);
        }
    }
    for &self_loop in &children_inside_self_loops {
        g.edges[self_loop as usize].props.set::<NoLayout>(true);
    }
    // `executeAlgorithm`.
    match algorithm_data {
        "org.eclipse.elk.layered" => provider(g, layout_node),
        "org.eclipse.elk.box" => box_layout_provider::layout(g, layout_node),
        "org.eclipse.elk.rectpacking" => rect_packing_layout_provider::layout(g, layout_node),
        _ => panic!(
            "unsupported layout algorithm {algorithm_data} on node {}",
            g.nodes[layout_node as usize].id
        ),
    }
    post_process_inside_self_loops(g, &children_inside_self_loops);
    if has_inside_self_loops && supports_inside_self_loops {
        inside_self_loops
    } else {
        Vec::new()
    }
}

/// `evaluateHierarchyHandlingInheritance(layoutNode)`.
fn evaluate_hierarchy_handling_inheritance(g: &mut ElkGraph, n: ElkIndex) {
    if g.nodes[n as usize].props.get::<HierarchyHandlingProp>() == HierarchyHandling::Inherit {
        let value = match g.nodes[n as usize].parent {
            None => HierarchyHandling::SeparateChildren,
            Some(p) => g.nodes[p as usize].props.get::<HierarchyHandlingProp>(),
        };
        g.nodes[n as usize]
            .props
            .set::<HierarchyHandlingProp>(value);
    }
}

/// `gatherInsideSelfLoops(node)`.
fn gather_inside_self_loops(g: &ElkGraph, n: ElkIndex) -> Vec<ElkIndex> {
    if !g.nodes[n as usize].props.get::<InsideSelfLoopsActivate>() {
        return Vec::new();
    }
    all_outgoing_edges(g, n)
        .into_iter()
        .filter(|&e| is_selfloop(g, e) && g.edges[e as usize].props.get::<InsideSelfLoopsYo>())
        .collect()
}

/// `postProcessInsideSelfLoops(insideSelfLoops)`.
fn post_process_inside_self_loops(g: &mut ElkGraph, inside_self_loops: &[ElkIndex]) {
    for &self_loop in inside_self_loops {
        let node = shape_node(g, g.edges[self_loop as usize].sources[0]);
        let x_offset = g.nodes[node as usize].x;
        let y_offset = g.nodes[node as usize].y;
        let edge = &mut g.edges[self_loop as usize];
        let section = &mut edge.sections[0];
        section.start.x += x_offset;
        section.start.y += y_offset;
        section.end.x += x_offset;
        section.end.y += y_offset;
        for bend in section.bends.iter_mut() {
            bend.x += x_offset;
            bend.y += y_offset;
        }
        for &l in &edge.labels {
            g.labels[l as usize].x += x_offset;
            g.labels[l as usize].y += y_offset;
        }
        let jp = g.edges[self_loop as usize]
            .props
            .get_mut::<JunctionPoints>();
        if let Some(jp) = jp {
            for v in jp.iter_mut() {
                v.x += x_offset;
                v.y += y_offset;
            }
        }
    }
}

/// `ElkUtil.applyConfiguredNodeScaling(node)`.
fn apply_configured_node_scaling(g: &mut ElkGraph, n: ElkIndex) {
    let scaling_factor = g.nodes[n as usize].props.get::<ScaleFactor>();
    if scaling_factor == 1.0 {
        return;
    }
    let node = &mut g.nodes[n as usize];
    node.width *= scaling_factor;
    node.height *= scaling_factor;
    let labels = node.labels.clone();
    let ports = node.ports.clone();
    let port_labels: Vec<ElkIndex> = ports
        .iter()
        .flat_map(|&p| g.ports[p as usize].labels.clone())
        .collect();
    let scale_label = |g: &mut ElkGraph, l: ElkIndex| {
        let label = &mut g.labels[l as usize];
        label.x *= scaling_factor;
        label.y *= scaling_factor;
        label.width *= scaling_factor;
        label.height *= scaling_factor;
        scale_anchor(&mut label.props, scaling_factor);
    };
    for l in labels {
        scale_label(g, l);
    }
    for p in ports {
        let port = &mut g.ports[p as usize];
        port.x *= scaling_factor;
        port.y *= scaling_factor;
        port.width *= scaling_factor;
        port.height *= scaling_factor;
        scale_anchor(&mut port.props, scaling_factor);
    }
    for l in port_labels {
        scale_label(g, l);
    }
}

/// Scales a shape's `PORT_ANCHOR`, when set.
fn scale_anchor(props: &mut Props, scaling_factor: f64) {
    if let Some(anchor) = props.get::<PortAnchor>() {
        props.set::<PortAnchor>(Some(KVector::new(
            anchor.x * scaling_factor,
            anchor.y * scaling_factor,
        )));
    }
}
