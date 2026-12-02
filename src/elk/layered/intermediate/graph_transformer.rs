//! `GraphTransformer`: rotates or mirrors the graph so that the layered
//! phases always see a left-to-right layout, and back.

use crate::elk::layered::graph::{Arena, GraphId, LabelId, NodeId, PortId};
use crate::elk::layered::options::{
    Alignment, Direction, DirectionCongruency, EdgeLabelSideSelection, EnumSet, InLayerConstraint,
    LayerConstraint, NodeLabelPlacement, NodeType, PortSide,
};
use crate::elk::layered::props::*;
use crate::elk::math::{KVector, Spacing};

/// The transformer's direction (`GraphTransformer.Mode`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mode {
    ToInternalLtr,
    ToInputDirection,
}

/// `GraphTransformer.process`.
pub(crate) fn process(a: &mut Arena, g: GraphId, mode: Mode) {
    // All layerless nodes and all nodes in layers: this processor runs twice.
    let mut nodes: Vec<NodeId> = a[g].layerless.clone();
    nodes.extend(a.layered_nodes(g));

    let congruency = a[g].props.get::<DirectionCongruencyProp>();
    let direction = a[g].props.get::<DirectionProp>();
    // Whether compound nodes still share their label placement set with their
    // nested graph (see `mirror_shared_node_label_placement`): transposing
    // replaces the set, and the first pass transposes vertical layouts.
    let mut shared = mode == Mode::ToInputDirection || !direction.is_vertical();
    if congruency == DirectionCongruency::ReadingDirection {
        match direction {
            Direction::Left => mirror_all_x(a, g, &nodes, &mut shared),
            Direction::Down => transpose_all(a, g, &nodes, &mut shared),
            Direction::Up => {
                if mode == Mode::ToInternalLtr {
                    transpose_all(a, g, &nodes, &mut shared);
                    mirror_all_y(a, g, &nodes, &mut shared);
                } else {
                    mirror_all_y(a, g, &nodes, &mut shared);
                    transpose_all(a, g, &nodes, &mut shared);
                }
            }
            _ => {}
        }
    } else if mode == Mode::ToInternalLtr {
        match direction {
            Direction::Left => {
                mirror_all_x(a, g, &nodes, &mut shared);
                mirror_all_y(a, g, &nodes, &mut shared);
            }
            Direction::Down => rotate90_clockwise(a, g, &nodes, &mut shared),
            Direction::Up => rotate90_counter_clockwise(a, g, &nodes, &mut shared),
            _ => {}
        }
    } else {
        match direction {
            Direction::Left => {
                mirror_all_x(a, g, &nodes, &mut shared);
                mirror_all_y(a, g, &nodes, &mut shared);
            }
            Direction::Down => rotate90_counter_clockwise(a, g, &nodes, &mut shared),
            Direction::Up => rotate90_clockwise(a, g, &nodes, &mut shared),
            _ => {}
        }
    }
}

// ----- Convenience -------------------------------------------------------------

fn rotate90_clockwise(a: &mut Arena, g: GraphId, nodes: &[NodeId], shared: &mut bool) {
    transpose_all(a, g, nodes, shared);
    mirror_all_x(a, g, nodes, shared);
}

fn rotate90_counter_clockwise(a: &mut Arena, g: GraphId, nodes: &[NodeId], shared: &mut bool) {
    mirror_all_x(a, g, nodes, shared);
    transpose_all(a, g, nodes, shared);
}

fn mirror_all_x(a: &mut Arena, g: GraphId, nodes: &[NodeId], shared: &mut bool) {
    mirror_x_nodes(a, nodes, g, *shared);
    mirror_x_spacing(&mut a[g].padding);
    mirror_x_spacing(a[g].props.get_mut::<NodeLabelsPadding>());
}

fn mirror_all_y(a: &mut Arena, g: GraphId, nodes: &[NodeId], shared: &mut bool) {
    mirror_y_nodes(a, nodes, g, *shared);
    mirror_y_spacing(&mut a[g].padding);
    mirror_y_spacing(a[g].props.get_mut::<NodeLabelsPadding>());
}

fn transpose_all(a: &mut Arena, g: GraphId, nodes: &[NodeId], shared: &mut bool) {
    transpose_nodes(a, nodes);
    *shared = false;
    transpose_edge_label_placement(a, g);
    transpose(&mut a[g].offset);
    transpose(&mut a[g].size);
    transpose_spacing(&mut a[g].padding);
    transpose_spacing(a[g].props.get_mut::<NodeLabelsPadding>());
}

/// The outgoing edges' bend points, junction points and labels of `port`.
fn for_outgoing_edges(
    a: &mut Arena,
    port: PortId,
    mut point: impl FnMut(&mut KVector),
    mut label: impl FnMut(&mut Arena, LabelId),
) {
    for e in a[port].outgoing.clone() {
        for bp in a[e].bends.iter_mut() {
            point(bp);
        }
        // getProperty stores the (cloneable) default
        if let Some(jps) = a[e].props.get_mut::<JunctionPoints>() {
            for jp in jps.iter_mut() {
                point(jp);
            }
        }
        for l in a[e].labels.clone() {
            label(a, l);
        }
    }
}

// ----- Mirror horizontally -----------------------------------------------------

fn mirror_x_nodes(a: &mut Arena, nodes: &[NodeId], g: GraphId, shared: bool) {
    let mut offset = 0.0f64;
    if a[g].size.x == 0.0 {
        for &n in nodes {
            offset = offset.max(a[n].pos.x + a[n].size.x + a[n].margin.right);
        }
    } else {
        offset = a[g].size.x - a[g].offset.x;
    }
    offset -= a[g].offset.x;

    for &node in nodes {
        let size_x = a[node].size.x;
        mirror_x(&mut a[node].pos, offset - size_x);
        mirror_x_spacing(&mut a[node].padding);
        mirror_shared_node_label_placement(a, node, shared, mirror_node_label_placement_x);
        if a[node].props.has::<Position>() {
            if let Some(p) = a[node].props.get_mut::<Position>() {
                mirror_x(p, offset - size_x);
            }
        }
        match a[node].props.get::<AlignmentProp>() {
            Alignment::Left => a[node].props.set::<AlignmentProp>(Alignment::Right),
            Alignment::Right => a[node].props.set::<AlignmentProp>(Alignment::Left),
            _ => {}
        }

        let node_size = a[node].size;
        for port in a[node].ports.clone() {
            let psx = a[port].size.x;
            mirror_x(&mut a[port].pos, node_size.x - psx);
            mirror_x(&mut a[port].anchor, psx);
            let side = get_mirrored_port_side_x(a[port].side);
            a.set_side(port, side);
            reverse_index(a, port);

            for_outgoing_edges(
                a,
                port,
                |v| mirror_x(v, offset),
                |a, l| {
                    let w = a[l].size.x;
                    mirror_x(&mut a[l].pos, offset - w);
                },
            );

            for l in a[port].labels.clone() {
                let w = a[l].size.x;
                mirror_x(&mut a[l].pos, psx - w);
            }
        }

        if a[node].ty == NodeType::ExternalPort {
            let side = get_mirrored_port_side_x(a[node].props.get::<ExtPortSide>());
            a[node].props.set::<ExtPortSide>(side);
            mirror_layer_constraint_x(a, node);
        }
        for l in a[node].labels.clone() {
            mirror_node_label_placement_x(&mut a[l].props);
            let w = a[l].size.x;
            mirror_x(&mut a[l].pos, node_size.x - w);
        }
    }
}

/// Mirrors a node's label placement in place. In Java, a compound node and its
/// nested graph hold the same `EnumSet` object (both copied it from the ELK
/// node), so the in-place change shows on the nested graph too, as long as
/// neither was replaced; `shared` and the same value stand for the same object.
fn mirror_shared_node_label_placement(
    a: &mut Arena,
    node: NodeId,
    shared: bool,
    mirror: fn(&mut Props),
) {
    if let Some(nested) = a[node].nested.filter(|_| shared) {
        let own = a[node].props.get_ref::<NodeLabelsPlacement>().copied();
        if own.is_some() && a[nested].props.get_ref::<NodeLabelsPlacement>().copied() == own {
            mirror(&mut a[nested].props);
        }
    }
    mirror(&mut a[node].props);
}

fn mirror_x(v: &mut KVector, offset: f64) {
    v.x = offset - v.x;
}

fn mirror_x_spacing(s: &mut Spacing) {
    std::mem::swap(&mut s.left, &mut s.right);
}

fn mirror_node_label_placement_x(props: &mut Props) {
    if !props.has::<NodeLabelsPlacement>() {
        return;
    }
    let p = props.get_mut::<NodeLabelsPlacement>();
    if p.contains(NodeLabelPlacement::HLeft) {
        p.remove(NodeLabelPlacement::HLeft);
        p.insert(NodeLabelPlacement::HRight);
    } else if p.contains(NodeLabelPlacement::HRight) {
        p.remove(NodeLabelPlacement::HRight);
        p.insert(NodeLabelPlacement::HLeft);
    }
}

fn get_mirrored_port_side_x(side: PortSide) -> PortSide {
    match side {
        PortSide::East => PortSide::West,
        PortSide::West => PortSide::East,
        s => s,
    }
}

fn mirror_layer_constraint_x(a: &mut Arena, node: NodeId) {
    let new = match a[node].props.get::<LayeringLayerConstraint>() {
        LayerConstraint::First => LayerConstraint::Last,
        LayerConstraint::FirstSeparate => LayerConstraint::LastSeparate,
        LayerConstraint::Last => LayerConstraint::First,
        LayerConstraint::LastSeparate => LayerConstraint::FirstSeparate,
        LayerConstraint::None => return,
    };
    a[node].props.set::<LayeringLayerConstraint>(new);
}

// ----- Mirror vertically -------------------------------------------------------

fn mirror_y_nodes(a: &mut Arena, nodes: &[NodeId], g: GraphId, shared: bool) {
    let mut offset = 0.0f64;
    if a[g].size.y == 0.0 {
        for &n in nodes {
            offset = offset.max(a[n].pos.y + a[n].size.y + a[n].margin.bottom);
        }
    } else {
        offset = a[g].size.y - a[g].offset.y;
    }
    offset -= a[g].offset.y;

    for &node in nodes {
        let size_y = a[node].size.y;
        mirror_y(&mut a[node].pos, offset - size_y);
        mirror_y_spacing(&mut a[node].padding);
        mirror_shared_node_label_placement(a, node, shared, mirror_node_label_placement_y);
        if a[node].props.has::<Position>() {
            if let Some(p) = a[node].props.get_mut::<Position>() {
                mirror_y(p, offset - size_y);
            }
        }
        match a[node].props.get::<AlignmentProp>() {
            Alignment::Top => a[node].props.set::<AlignmentProp>(Alignment::Bottom),
            Alignment::Bottom => a[node].props.set::<AlignmentProp>(Alignment::Top),
            _ => {}
        }

        let node_size = a[node].size;
        for port in a[node].ports.clone() {
            let psy = a[port].size.y;
            mirror_y(&mut a[port].pos, node_size.y - psy);
            mirror_y(&mut a[port].anchor, psy);
            let side = get_mirrored_port_side_y(a[port].side);
            a.set_side(port, side);
            reverse_index(a, port);

            for_outgoing_edges(
                a,
                port,
                |v| mirror_y(v, offset),
                |a, l| {
                    let h = a[l].size.y;
                    mirror_y(&mut a[l].pos, offset - h);
                },
            );

            for l in a[port].labels.clone() {
                let h = a[l].size.y;
                mirror_y(&mut a[l].pos, psy - h);
            }
        }

        if a[node].ty == NodeType::ExternalPort {
            let side = get_mirrored_port_side_y(a[node].props.get::<ExtPortSide>());
            a[node].props.set::<ExtPortSide>(side);
            mirror_in_layer_constraint_y(a, node);
        }
        for l in a[node].labels.clone() {
            mirror_node_label_placement_y(&mut a[l].props);
            let h = a[l].size.y;
            mirror_y(&mut a[l].pos, node_size.y - h);
        }
    }
}

fn mirror_y(v: &mut KVector, offset: f64) {
    v.y = offset - v.y;
}

fn mirror_y_spacing(s: &mut Spacing) {
    std::mem::swap(&mut s.top, &mut s.bottom);
}

fn mirror_node_label_placement_y(props: &mut Props) {
    if !props.has::<NodeLabelsPlacement>() {
        return;
    }
    let p = props.get_mut::<NodeLabelsPlacement>();
    if p.contains(NodeLabelPlacement::VTop) {
        p.remove(NodeLabelPlacement::VTop);
        p.insert(NodeLabelPlacement::VBottom);
    } else if p.contains(NodeLabelPlacement::VBottom) {
        p.remove(NodeLabelPlacement::VBottom);
        p.insert(NodeLabelPlacement::VTop);
    }
}

fn get_mirrored_port_side_y(side: PortSide) -> PortSide {
    match side {
        PortSide::North => PortSide::South,
        PortSide::South => PortSide::North,
        s => s,
    }
}

fn mirror_in_layer_constraint_y(a: &mut Arena, node: NodeId) {
    match a[node].props.get::<InLayerConstraintProp>() {
        InLayerConstraint::Top => a[node]
            .props
            .set::<InLayerConstraintProp>(InLayerConstraint::Bottom),
        InLayerConstraint::Bottom => a[node]
            .props
            .set::<InLayerConstraintProp>(InLayerConstraint::Top),
        InLayerConstraint::None => {}
    }
}

// ----- Transpose ---------------------------------------------------------------

fn transpose_nodes(a: &mut Arena, nodes: &[NodeId]) {
    for &node in nodes {
        transpose(&mut a[node].pos);
        transpose(&mut a[node].size);
        transpose_spacing(&mut a[node].padding);
        transpose_node_label_placement(&mut a[node].props);
        transpose_properties(a, node);

        for port in a[node].ports.clone() {
            transpose(&mut a[port].pos);
            transpose(&mut a[port].anchor);
            transpose(&mut a[port].size);
            let side = transpose_port_side(a[port].side);
            a.set_side(port, side);
            reverse_index(a, port);

            for_outgoing_edges(a, port, transpose, |a, l| {
                transpose(&mut a[l].pos);
                transpose(&mut a[l].size);
            });

            for l in a[port].labels.clone() {
                transpose(&mut a[l].pos);
                transpose(&mut a[l].size);
            }
        }

        if a[node].ty == NodeType::ExternalPort {
            let side = transpose_port_side(a[node].props.get::<ExtPortSide>());
            a[node].props.set::<ExtPortSide>(side);
            transpose_layer_constraint(a, node);
        }
        for l in a[node].labels.clone() {
            transpose_node_label_placement(&mut a[l].props);
            transpose(&mut a[l].size);
            transpose(&mut a[l].pos);
        }
    }
}

fn transpose(v: &mut KVector) {
    std::mem::swap(&mut v.x, &mut v.y);
}

fn transpose_spacing(s: &mut Spacing) {
    let (top, bottom, left, right) = (s.top, s.bottom, s.left, s.right);
    s.top = left;
    s.bottom = right;
    s.left = top;
    s.right = bottom;
}

fn transpose_node_label_placement(props: &mut Props) {
    if !props.has::<NodeLabelsPlacement>() {
        return;
    }
    let old = props.get::<NodeLabelsPlacement>();
    if old.is_empty() {
        return;
    }
    let mut new = EnumSet::<NodeLabelPlacement>::none();
    if old.contains(NodeLabelPlacement::Inside) {
        new.insert(NodeLabelPlacement::Inside);
    } else {
        new.insert(NodeLabelPlacement::Outside);
    }
    if !old.contains(NodeLabelPlacement::HPriority) {
        new.insert(NodeLabelPlacement::HPriority);
    }
    if old.contains(NodeLabelPlacement::HLeft) {
        new.insert(NodeLabelPlacement::VTop);
    } else if old.contains(NodeLabelPlacement::HCenter) {
        new.insert(NodeLabelPlacement::VCenter);
    } else if old.contains(NodeLabelPlacement::HRight) {
        new.insert(NodeLabelPlacement::VBottom);
    }
    if old.contains(NodeLabelPlacement::VTop) {
        new.insert(NodeLabelPlacement::HLeft);
    } else if old.contains(NodeLabelPlacement::VCenter) {
        new.insert(NodeLabelPlacement::HCenter);
    } else if old.contains(NodeLabelPlacement::VBottom) {
        new.insert(NodeLabelPlacement::HRight);
    }
    props.set::<NodeLabelsPlacement>(new);
}

fn transpose_port_side(side: PortSide) -> PortSide {
    match side {
        PortSide::North => PortSide::West,
        PortSide::West => PortSide::North,
        PortSide::South => PortSide::East,
        PortSide::East => PortSide::South,
        PortSide::Undefined => PortSide::Undefined,
    }
}

fn transpose_edge_label_placement(a: &mut Arena, g: GraphId) {
    let old = a[g].props.get::<EdgeLabelsSideSelection>();
    let new = match old {
        EdgeLabelSideSelection::AlwaysUp => EdgeLabelSideSelection::AlwaysDown,
        EdgeLabelSideSelection::AlwaysDown => EdgeLabelSideSelection::AlwaysUp,
        EdgeLabelSideSelection::DirectionUp => EdgeLabelSideSelection::DirectionDown,
        EdgeLabelSideSelection::DirectionDown => EdgeLabelSideSelection::DirectionUp,
        EdgeLabelSideSelection::SmartUp => EdgeLabelSideSelection::SmartDown,
        EdgeLabelSideSelection::SmartDown => EdgeLabelSideSelection::SmartUp,
    };
    a[g].props.set::<EdgeLabelsSideSelection>(new);
}

fn transpose_layer_constraint(a: &mut Arena, node: NodeId) {
    let lc = a[node].props.get::<LayeringLayerConstraint>();
    let ilc = a[node].props.get::<InLayerConstraintProp>();
    let set = |a: &mut Arena, l: LayerConstraint, i: InLayerConstraint| {
        a[node].props.set::<LayeringLayerConstraint>(l);
        a[node].props.set::<InLayerConstraintProp>(i);
    };
    if lc == LayerConstraint::FirstSeparate {
        set(a, LayerConstraint::None, InLayerConstraint::Top);
    } else if lc == LayerConstraint::LastSeparate {
        set(a, LayerConstraint::None, InLayerConstraint::Bottom);
    } else if ilc == InLayerConstraint::Top {
        set(a, LayerConstraint::FirstSeparate, InLayerConstraint::None);
    } else if ilc == InLayerConstraint::Bottom {
        set(a, LayerConstraint::LastSeparate, InLayerConstraint::None);
    }
}

fn transpose_properties(a: &mut Arena, node: NodeId) {
    let min = a[node].props.get::<NodeSizeMinimum>();
    a[node]
        .props
        .set::<NodeSizeMinimum>(KVector::new(min.y, min.x));

    let new = match a[node].props.get::<AlignmentProp>() {
        Alignment::Left => Some(Alignment::Top),
        Alignment::Right => Some(Alignment::Bottom),
        Alignment::Top => Some(Alignment::Left),
        Alignment::Bottom => Some(Alignment::Right),
        _ => None,
    };
    if let Some(al) = new {
        a[node].props.set::<AlignmentProp>(al);
    }

    if a[node].props.has::<Position>() {
        if let Some(pos) = a[node].props.get_mut::<Position>() {
            transpose(pos);
        }
    }
}

fn reverse_index(a: &mut Arena, port: PortId) {
    if let Some(index) = a[port].props.get::<PortIndex>() {
        a[port].props.set::<PortIndex>(Some(-index));
    }
}
