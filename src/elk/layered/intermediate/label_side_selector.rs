//! `LabelSideSelector`: decides on which side of their edge labels are
//! placed (above or below, in the internal left-to-right direction).

use std::collections::VecDeque;

use super::end_label_preprocessor::gather_labels;
use super::label_dummy_remover::is_inline_edge_label;
use crate::elk::layered::graph::{Arena, EdgeId, GraphId, LabelId, NodeId};
use crate::elk::layered::options::{EdgeLabelSideSelection, LabelSide, NodeType, PortSide};
use crate::elk::layered::props::{
    EdgeLabelsSideSelection, EdgeThickness, LabelSideProp, LongEdgeSource, LongEdgeTarget, Origin,
    OriginProp, Reversed, SpacingEdgeLabel,
};

/// `LabelSide.opposite()`.
fn opposite(s: LabelSide) -> LabelSide {
    match s {
        LabelSide::Above => LabelSide::Below,
        LabelSide::Below => LabelSide::Above,
        LabelSide::Inline => LabelSide::Inline,
        LabelSide::Unknown => LabelSide::Unknown,
    }
}

/// `LabelSideSelector.process`.
pub(crate) fn process(a: &mut Arena, g: GraphId) {
    use EdgeLabelSideSelection as M;
    match a[g].props.get::<EdgeLabelsSideSelection>() {
        M::AlwaysUp => same_side(a, g, LabelSide::Above),
        M::AlwaysDown => same_side(a, g, LabelSide::Below),
        M::DirectionUp => based_on_direction(a, g, LabelSide::Above),
        M::DirectionDown => based_on_direction(a, g, LabelSide::Below),
        M::SmartUp => smart(a, g, LabelSide::Above),
        M::SmartDown => smart(a, g, LabelSide::Below),
    }
}

fn same_side(a: &mut Arena, g: GraphId, side: LabelSide) {
    for node in a.layered_nodes(g) {
        if a[node].ty == NodeType::Label {
            apply_to_dummy(a, node, side);
        }
        for e in a.outgoing_edges(node) {
            apply_to_edge(a, e, side);
        }
    }
}

fn based_on_direction(a: &mut Arena, g: GraphId, rightward: LabelSide) {
    for node in a.layered_nodes(g) {
        if a[node].ty == NodeType::Label {
            let side = if dummy_points_right(a, node) {
                rightward
            } else {
                opposite(rightward)
            };
            apply_to_dummy(a, node, side);
        }
        for e in a.outgoing_edges(node) {
            let side = if !a[e].props.get::<Reversed>() {
                rightward
            } else {
                opposite(rightward)
            };
            apply_to_edge(a, e, side);
        }
    }
}

fn smart(a: &mut Arena, g: GraphId, default: LabelSide) {
    let mut queue: VecDeque<NodeId> = VecDeque::new();
    for layer in a[g].layers.clone() {
        let mut top_group = true;
        let mut label_dummies = 0;
        for node in a[layer].nodes.clone() {
            match a[node].ty {
                NodeType::Label => {
                    label_dummies += 1;
                    queue.push_back(node);
                }
                NodeType::LongEdge => queue.push_back(node),
                ty => {
                    if ty == NodeType::Normal {
                        smart_for_regular_node(a, node, default);
                    }
                    if !queue.is_empty() {
                        smart_for_dummy_run(
                            a,
                            &mut queue,
                            label_dummies,
                            top_group,
                            false,
                            default,
                        );
                    }
                    top_group = false;
                    label_dummies = 0;
                }
            }
        }
        if !queue.is_empty() {
            smart_for_dummy_run(a, &mut queue, label_dummies, top_group, true, default);
        }
    }
}

fn smart_for_dummy_run(
    a: &mut Arena,
    dummies: &mut VecDeque<NodeId>,
    label_count: i32,
    top_group: bool,
    bottom_group: bool,
    default: LabelSide,
) {
    let first = *dummies.front().unwrap();
    let last = *dummies.back().unwrap();
    if top_group
        && (!bottom_group || dummies.len() > 1)
        && label_count == 1
        && a[first].ty == NodeType::Label
    {
        apply_to_dummy(a, first, LabelSide::Above);
    } else if bottom_group
        && (!top_group || dummies.len() > 1)
        && label_count == 1
        && a[last].ty == NodeType::Label
    {
        apply_to_dummy(a, last, LabelSide::Below);
    } else if dummies.len() == 2 {
        let x = dummies.pop_front().unwrap();
        apply_to_dummy(a, x, LabelSide::Above);
        let y = dummies.pop_front().unwrap();
        apply_to_dummy(a, y, LabelSide::Below);
    } else {
        apply_for_dummy_run_with_simple_loops(a, dummies, default);
    }
    dummies.clear();
}

fn apply_for_dummy_run_with_simple_loops(
    a: &mut Arena,
    dummies: &VecDeque<NodeId>,
    default: LabelSide,
) {
    let mut run: Vec<NodeId> = Vec::new();
    let mut prev_source: Option<NodeId> = None;
    let mut prev_target: Option<NodeId> = None;
    for &d in dummies {
        let src = a[d].props.get::<LongEdgeSource>().map(|p| a.port_node(p));
        let tgt = a[d].props.get::<LongEdgeTarget>().map(|p| a.port_node(p));
        if prev_source != src || prev_target != tgt {
            apply_to_run(a, &mut run, default);
            prev_source = src;
            prev_target = tgt;
        }
        run.push(d);
    }
    apply_to_run(a, &mut run, default);
}

fn apply_to_run(a: &mut Arena, run: &mut Vec<NodeId>, default: LabelSide) {
    if run.is_empty() {
        return;
    }
    if run.len() == 2 {
        apply_to_dummy(a, run[0], LabelSide::Above);
        apply_to_dummy(a, run[1], LabelSide::Below);
    } else {
        for &d in run.iter() {
            apply_to_dummy(a, d, default);
        }
    }
    run.clear();
}

fn smart_for_regular_node(a: &mut Arena, node: NodeId, default: LabelSide) {
    let mut queue: VecDeque<Vec<LabelId>> = VecDeque::new();
    let mut current: Option<PortSide> = None;
    for port in a[node].ports.clone() {
        if Some(a[port].side) != current {
            if !queue.is_empty() {
                smart_for_port_end_labels(a, &mut queue, current.unwrap(), default);
            }
            queue.clear();
            current = Some(a[port].side);
        }
        if let Some(labels) = gather_labels(a, port) {
            queue.push_back(labels);
        }
    }
    if !queue.is_empty() {
        smart_for_port_end_labels(a, &mut queue, current.unwrap(), default);
    }
}

fn smart_for_port_end_labels(
    a: &mut Arena,
    queue: &mut VecDeque<Vec<LabelId>>,
    side: PortSide,
    default: LabelSide,
) {
    if queue.len() == 2 {
        let (s1, s2) = if side == PortSide::North || side == PortSide::East {
            (LabelSide::Above, LabelSide::Below)
        } else {
            (LabelSide::Below, LabelSide::Above)
        };
        let l1 = queue.pop_front().unwrap();
        apply_to_labels(a, &l1, s1);
        let l2 = queue.pop_front().unwrap();
        apply_to_labels(a, &l2, s2);
    } else {
        for l in queue.iter() {
            apply_to_labels(a, l, default);
        }
    }
}

fn apply_to_dummy(a: &mut Arena, dummy: NodeId, side: LabelSide) {
    if a[dummy].ty != NodeType::Label {
        return;
    }
    let effective = if is_inline_edge_label(a, dummy) {
        LabelSide::Inline
    } else {
        side
    };
    a[dummy].props.set::<LabelSideProp>(effective);
    if effective != LabelSide::Below {
        let Some(Origin::Edge(origin)) = a[dummy].props.get::<OriginProp>() else {
            panic!("label dummy without origin edge");
        };
        let thickness = a[origin].props.get::<EdgeThickness>();
        let mut port_pos = 0.0;
        if effective == LabelSide::Above {
            port_pos = a[dummy].size.y - (thickness / 2.0).ceil();
        } else if effective == LabelSide::Inline {
            let g = a.node_graph(dummy).expect("graph");
            let els = a[g].props.get::<SpacingEdgeLabel>();
            port_pos = (a[dummy].size.y - els - thickness).ceil() / 2.0;
            a[dummy].size.y -= els;
            a[dummy].size.y -= thickness;
        }
        for p in a[dummy].ports.clone() {
            a[p].pos.y = port_pos;
        }
    }
}

fn apply_to_edge(a: &mut Arena, e: EdgeId, side: LabelSide) {
    for l in a[e].labels.clone() {
        a[l].props.set::<LabelSideProp>(side);
    }
}

fn apply_to_labels(a: &mut Arena, labels: &[LabelId], side: LabelSide) {
    for &l in labels {
        a[l].props.set::<LabelSideProp>(side);
    }
}

fn dummy_points_right(a: &Arena, dummy: NodeId) -> bool {
    let incoming = a.incoming_edges(dummy)[0];
    let outgoing = a.outgoing_edges(dummy)[0];
    !a[incoming].props.get::<Reversed>() || !a[outgoing].props.get::<Reversed>()
}
