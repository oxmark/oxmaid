//! `LabelDummyInserter`: splits edges with center labels by a label dummy
//! node that represents those labels.

use crate::elk::layered::graph::{Arena, EdgeId, GraphId, LabelId, NodeId, PortId};
use crate::elk::layered::options::{EdgeLabelPlacement, NodeType, PortConstraints, PortSide};
use crate::elk::layered::props::{
    DirectionProp, EdgeLabelsPlacement, EdgeThickness, EndLabelEdge, JunctionPoints,
    LongEdgeHasLabelDummies, LongEdgeSource, LongEdgeTarget, Origin, OriginProp,
    PortConstraintsProp, RepresentedLabels, SpacingEdgeLabel, SpacingLabelLabel,
};

/// `LabelDummyInserter.process`.
pub(crate) fn process(a: &mut Arena, g: GraphId) {
    let mut new_dummies = Vec::new();
    let edge_label_spacing = a[g].props.get::<SpacingEdgeLabel>();
    let label_label_spacing = a[g].props.get::<SpacingLabelLabel>();
    let direction = a[g].props.get::<DirectionProp>();
    for node in a[g].layerless.clone() {
        for edge in a.outgoing_edges(node) {
            if !edge_needs_to_be_processed(a, edge) {
                continue;
            }
            let thickness = retrieve_thickness(a, edge);
            let dummy = create_label_dummy(a, g, edge, thickness);
            new_dummies.push(dummy);
            let mut size = a[dummy].size;
            let mut represented: Vec<LabelId> = Vec::new();
            let mut keep = Vec::new();
            for l in std::mem::take(&mut a[edge].labels) {
                if a[l].props.get::<EdgeLabelsPlacement>() == EdgeLabelPlacement::Center {
                    let ls = a[l].size;
                    if direction.is_vertical() {
                        size.x += ls.x + label_label_spacing;
                        size.y = size.y.max(ls.y);
                    } else {
                        size.x = size.x.max(ls.x);
                        size.y += ls.y + label_label_spacing;
                    }
                    represented.push(l);
                } else {
                    keep.push(l);
                }
            }
            a[edge].labels = keep;
            if direction.is_vertical() {
                size.x -= label_label_spacing;
                size.y += edge_label_spacing + thickness;
            } else {
                size.y += edge_label_spacing - label_label_spacing + thickness;
            }
            a[dummy].size = size;
            a[dummy].props.set::<RepresentedLabels>(Some(represented));
        }
    }
    a[g].layerless.extend(new_dummies);
}

fn edge_needs_to_be_processed(a: &Arena, edge: EdgeId) -> bool {
    a.source_node(edge) != a.target_node(edge)
        && a[edge]
            .labels
            .iter()
            .any(|&l| a[l].props.get::<EdgeLabelsPlacement>() == EdgeLabelPlacement::Center)
}

fn retrieve_thickness(a: &mut Arena, edge: EdgeId) -> f64 {
    let mut t = a[edge].props.get::<EdgeThickness>();
    if t < 0.0 {
        t = 0.0;
        a[edge].props.set::<EdgeThickness>(t);
    }
    t
}

fn create_label_dummy(a: &mut Arena, g: GraphId, edge: EdgeId, thickness: f64) -> NodeId {
    let dummy = a.new_node(g);
    a[dummy].ty = NodeType::Label;
    let (src, tgt) = (a[edge].source, a[edge].target);
    let p = &mut a[dummy].props;
    p.set::<OriginProp>(Some(Origin::Edge(edge)));
    p.set::<RepresentedLabels>(Some(Vec::new()));
    p.set::<PortConstraintsProp>(PortConstraints::FixedPos);
    p.set::<LongEdgeSource>(src);
    p.set::<LongEdgeTarget>(tgt);
    split_edge(a, edge, dummy);
    let port_pos = (thickness / 2.0).floor();
    for port in a[dummy].ports.clone() {
        a[port].pos.y = port_pos;
    }
    dummy
}

/// A copy of `LongEdgeSplitter.splitEdge(edge, dummyNode)`: retargets `edge`
/// to `dummy` and connects `dummy` to the old target by a new edge.
pub(crate) fn split_edge(a: &mut Arena, edge: EdgeId, dummy: NodeId) -> EdgeId {
    let old_target = a.target(edge);
    let mut thickness = a[edge].props.get::<EdgeThickness>();
    if thickness < 0.0 {
        thickness = 0.0;
        a[edge].props.set::<EdgeThickness>(thickness);
    }
    a[dummy].size.y = thickness;
    let port_pos = (thickness / 2.0).floor();
    let input = a.new_port();
    a.set_side(input, PortSide::West);
    a.set_node(input, Some(dummy));
    a[input].pos.y = port_pos;
    let output = a.new_port();
    a.set_side(output, PortSide::East);
    a.set_node(output, Some(dummy));
    a[output].pos.y = port_pos;
    a.set_target(edge, Some(input));
    let de = a.new_edge();
    let props = a[edge].props.clone();
    a[de].props.copy_from(&props);
    a[de].props.remove::<JunctionPoints>();
    a.set_source(de, Some(output));
    a.set_target(de, Some(old_target));
    set_dummy_node_properties(a, dummy, edge, de);
    move_head_labels(a, edge, de);
    de
}

fn set_opt<P>(a: &mut Arena, n: NodeId, v: Option<PortId>)
where
    P: crate::elk::layered::props::Prop<T = Option<PortId>>,
{
    match v {
        Some(_) => a[n].props.set::<P>(v),
        None => {
            a[n].props.remove::<P>();
        }
    }
}

fn set_dummy_node_properties(a: &mut Arena, dummy: NodeId, in_edge: EdgeId, out_edge: EdgeId) {
    let in_src = a.source_node(in_edge);
    let out_tgt = a.target_node(out_edge);
    if a[in_src].ty == NodeType::LongEdge {
        let (s, t) = (
            a[in_src].props.get::<LongEdgeSource>(),
            a[in_src].props.get::<LongEdgeTarget>(),
        );
        let h = a[in_src].props.get::<LongEdgeHasLabelDummies>();
        set_opt::<LongEdgeSource>(a, dummy, s);
        set_opt::<LongEdgeTarget>(a, dummy, t);
        a[dummy].props.set::<LongEdgeHasLabelDummies>(h);
    } else if a[in_src].ty == NodeType::Label || a[out_tgt].ty == NodeType::Label {
        let from = if a[in_src].ty == NodeType::Label {
            in_src
        } else {
            out_tgt
        };
        let (s, t) = (
            a[from].props.get::<LongEdgeSource>(),
            a[from].props.get::<LongEdgeTarget>(),
        );
        set_opt::<LongEdgeSource>(a, dummy, s);
        set_opt::<LongEdgeTarget>(a, dummy, t);
        a[dummy].props.set::<LongEdgeHasLabelDummies>(true);
    } else {
        let (s, t) = (a[in_edge].source, a[out_edge].target);
        a[dummy].props.set::<LongEdgeSource>(s);
        a[dummy].props.set::<LongEdgeTarget>(t);
    }
}

fn move_head_labels(a: &mut Arena, old_edge: EdgeId, new_edge: EdgeId) {
    let mut keep = Vec::new();
    for l in std::mem::take(&mut a[old_edge].labels) {
        if a[l].props.get::<EdgeLabelsPlacement>() == EdgeLabelPlacement::Head {
            a[new_edge].labels.push(l);
            if !a[l].props.has::<EndLabelEdge>() {
                a[l].props.set::<EndLabelEdge>(Some(old_edge));
            }
        } else {
            keep.push(l);
        }
    }
    a[old_edge].labels = keep;
}
