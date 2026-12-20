//! `LGraphUtil` and the parts of `LEdge` that need it.

use super::graph::*;
use super::options::*;
use super::props::*;
use crate::elk::math::KVector;

/// `PortSide.fromDirection`.
pub(crate) fn port_side_from_direction(d: Direction) -> PortSide {
    match d {
        Direction::Up => PortSide::North,
        Direction::Right => PortSide::East,
        Direction::Down => PortSide::South,
        Direction::Left => PortSide::West,
        Direction::Undefined => PortSide::Undefined,
    }
}

/// `LGraphUtil.resizeNode`.
pub(crate) fn resize_node(
    a: &mut Arena,
    node: NodeId,
    new_size: KVector,
    move_ports: bool,
    move_labels: bool,
) {
    let old = a[node].size;
    // Java casts these to float; elkjs keeps doubles.
    let width_ratio = new_size.x / old.x;
    let height_ratio = new_size.y / old.y;
    let width_diff = new_size.x - old.x;
    let height_diff = new_size.y - old.y;
    if move_ports {
        let fixed = a[node].props.get::<PortConstraintsProp>() == PortConstraints::FixedPos;
        for p in a[node].ports.clone() {
            let port = &mut a[p];
            match port.side {
                PortSide::North => {
                    if !fixed {
                        port.pos.x *= width_ratio;
                    }
                }
                PortSide::East => {
                    port.pos.x += width_diff;
                    if !fixed {
                        port.pos.y *= height_ratio;
                    }
                }
                PortSide::South => {
                    if !fixed {
                        port.pos.x *= width_ratio;
                    }
                    port.pos.y += height_diff;
                }
                PortSide::West => {
                    if !fixed {
                        port.pos.y *= height_ratio;
                    }
                }
                PortSide::Undefined => {}
            }
        }
    }
    if move_labels {
        for l in a[node].labels.clone() {
            let label = &mut a[l];
            let midx = label.pos.x + label.size.x / 2.0;
            let midy = label.pos.y + label.size.y / 2.0;
            let wp = midx / old.x;
            let hp = midy / old.y;
            if wp + hp >= 1.0 {
                if wp - hp > 0.0 && midy >= 0.0 {
                    label.pos.x += width_diff;
                    label.pos.y += height_diff * hp;
                } else if wp - hp < 0.0 && midx >= 0.0 {
                    label.pos.x += width_diff * wp;
                    label.pos.y += height_diff;
                }
            }
        }
    }
    a[node].size = new_size;
    // SizeConstraint.fixed() is the empty set.
    a[node].props.set::<NodeSizeConstraints>(EnumSet::none());
}

/// `LGraphUtil.offsetGraph`.
pub(crate) fn offset_graph(a: &mut Arena, g: GraphId, dx: f64, dy: f64) {
    let off = KVector::new(dx, dy);
    for n in a[g].layerless.clone() {
        a[n].pos += off;
        for p in a[n].ports.clone() {
            for e in a[p].outgoing.clone() {
                for b in a[e].bends.iter_mut() {
                    *b += off;
                }
                if let Some(jp) = a[e].props.get_ref::<JunctionPoints>().cloned().flatten() {
                    let moved: Vec<KVector> = jp.iter().map(|v| *v + off).collect();
                    a[e].props.set::<JunctionPoints>(Some(moved));
                }
                for l in a[e].labels.clone() {
                    a[l].pos += off;
                }
            }
        }
    }
}

/// `LGraphUtil.placeNodesHorizontally`.
pub(crate) fn place_nodes_horizontally(a: &mut Arena, layer: LayerId, xoffset: f64) {
    let (mut max_left, mut max_right) = (0.0f64, 0.0f64);
    for &n in &a[layer].nodes {
        max_left = max_left.max(a[n].margin.left);
        max_right = max_right.max(a[n].margin.right);
    }
    let size = a[layer].size;
    for n in a[layer].nodes.clone() {
        let ratio = match a[n].props.get::<AlignmentProp>() {
            Alignment::Left => 0.0,
            Alignment::Right => 1.0,
            Alignment::Center => 0.5,
            _ => {
                let (mut inports, mut outports) = (0, 0);
                for &p in &a[n].ports {
                    if !a[p].incoming.is_empty() {
                        inports += 1;
                    }
                    if !a[p].outgoing.is_empty() {
                        outports += 1;
                    }
                }
                if inports + outports == 0 {
                    0.5
                } else {
                    outports as f64 / (inports + outports) as f64
                }
            }
        };
        let node_size = a[n].size.x;
        let mut xpos = (size.x - node_size) * ratio;
        if ratio > 0.5 {
            xpos -= max_right * 2.0 * (ratio - 0.5);
        } else if ratio < 0.5 {
            xpos += max_left * 2.0 * (0.5 - ratio);
        }
        let left = a[n].margin.left;
        if xpos < left {
            xpos = left;
        }
        let right = a[n].margin.right;
        if xpos > size.x - right - node_size {
            xpos = size.x - right - node_size;
        }
        a[n].pos.x = xoffset + xpos;
    }
}

/// `LGraphUtil.findMaxNonDummyNodeWidth`.
pub(crate) fn find_max_non_dummy_node_width(
    a: &Arena,
    layer: LayerId,
    respect_margins: bool,
) -> f64 {
    let g = a[layer].graph;
    if a[g].props.get::<DirectionProp>().is_vertical() {
        return 0.0;
    }
    let mut max = 0.0f64;
    for &n in &a[layer].nodes {
        if a[n].ty == NodeType::Normal {
            let mut w = a[n].size.x;
            if respect_margins {
                w += a[n].margin.left + a[n].margin.right;
            }
            max = max.max(w);
        }
    }
    max
}

/// `LGraphUtil.computeGraphProperties`.
pub(crate) fn compute_graph_properties(a: &mut Arena, g: GraphId) {
    let mut props = EnumSet::<GraphProperties>::none();
    let direction = get_direction(a, g);
    for n in a[g].layerless.clone() {
        if a[n].props.get::<CommentBox>() {
            props.insert(GraphProperties::Comments);
        } else if a[n].props.get::<Hypernode>() {
            props.insert(GraphProperties::Hypernodes);
            props.insert(GraphProperties::Hyperedges);
        } else if a[n].ty == NodeType::ExternalPort {
            props.insert(GraphProperties::ExternalPorts);
        }
        let pc = a[n].props.get::<PortConstraintsProp>();
        if pc == PortConstraints::Undefined {
            a[n].props.set::<PortConstraintsProp>(PortConstraints::Free);
        } else if pc != PortConstraints::Free {
            props.insert(GraphProperties::NonFreePorts);
        }
        for &p in &a[n].ports {
            if a[p].incoming.len() + a[p].outgoing.len() > 1 {
                props.insert(GraphProperties::Hyperedges);
            }
            let side = a[p].side;
            match direction {
                Direction::Up | Direction::Down => {
                    if side == PortSide::East || side == PortSide::West {
                        props.insert(GraphProperties::NorthSouthPorts);
                    }
                }
                _ => {
                    if side == PortSide::North || side == PortSide::South {
                        props.insert(GraphProperties::NorthSouthPorts);
                    }
                }
            }
            for &e in &a[p].outgoing {
                if a.target_node(e) == n {
                    props.insert(GraphProperties::SelfLoops);
                }
                for &l in &a[e].labels {
                    match a[l].props.get::<EdgeLabelsPlacement>() {
                        EdgeLabelPlacement::Center => {
                            props.insert(GraphProperties::CenterLabels);
                        }
                        EdgeLabelPlacement::Head | EdgeLabelPlacement::Tail => {
                            props.insert(GraphProperties::EndLabels);
                        }
                    }
                }
            }
        }
    }
    // Java clears and refills the stored set in place.
    a[g].props.set::<GraphPropertiesProp>(props);
}

/// `LGraphUtil.createPort`.
pub(crate) fn create_port(
    a: &mut Arena,
    node: NodeId,
    end_point: Option<KVector>,
    ty: PortType,
    g: GraphId,
) -> PortId {
    let direction = get_direction(a, g);
    let merge_ports = a[g].props.get::<MergeEdges>();
    if (merge_ports || a[node].props.get::<Hypernode>())
        && !a[node].props.get::<PortConstraintsProp>().is_side_fixed()
    {
        let default_side = port_side_from_direction(direction);
        let side = if ty == PortType::Output {
            default_side
        } else {
            default_side.opposed()
        };
        return provide_collector_port(a, node, ty, side).expect("collector port");
    }
    let port = a.new_port();
    a.set_node(port, Some(node));
    match end_point {
        Some(ep) => {
            let npos = a[node].pos;
            let nsize = a[node].size;
            let pos = &mut a[port].pos;
            pos.x = ep.x - npos.x;
            pos.y = ep.y - npos.y;
            // KVector.bound(0, 0, w, h)
            pos.x = pos.x.max(0.0).min(nsize.x);
            pos.y = pos.y.max(0.0).min(nsize.y);
            let side = calc_port_side(a, port, direction);
            a.set_side(port, side);
        }
        None => {
            let default_side = port_side_from_direction(direction);
            a.set_side(
                port,
                if ty == PortType::Output {
                    default_side
                } else {
                    default_side.opposed()
                },
            );
        }
    }
    let side = a[port].side;
    let ns = match direction {
        Direction::Left | Direction::Right => side == PortSide::North || side == PortSide::South,
        Direction::Up | Direction::Down => side == PortSide::East || side == PortSide::West,
        Direction::Undefined => false,
    };
    if ns {
        a[g].props
            .get_mut::<GraphPropertiesProp>()
            .insert(GraphProperties::NorthSouthPorts);
    }
    port
}

/// `LGraphUtil.calcPortSide`.
pub(crate) fn calc_port_side(a: &Arena, port: PortId, direction: Direction) -> PortSide {
    let node = a.port_node(port);
    let (nw, nh) = (a[node].size.x, a[node].size.y);
    if nw <= 0.0 && nh <= 0.0 {
        return PortSide::Undefined;
    }
    let (x, y) = (a[port].pos.x, a[port].pos.y);
    let (w, h) = (a[port].size.x, a[port].size.y);
    match direction {
        Direction::Left | Direction::Right => {
            if x < 0.0 {
                return PortSide::West;
            } else if x + w > nw {
                return PortSide::East;
            }
        }
        Direction::Up | Direction::Down => {
            if y < 0.0 {
                return PortSide::North;
            } else if y + h > nh {
                return PortSide::South;
            }
        }
        Direction::Undefined => {}
    }
    let wp = (x + w / 2.0) / nw;
    let hp = (y + h / 2.0) / nh;
    if wp + hp <= 1.0 && wp - hp <= 0.0 {
        PortSide::West
    } else if wp + hp >= 1.0 && wp - hp >= 0.0 {
        PortSide::East
    } else if hp < 0.5 {
        PortSide::North
    } else {
        PortSide::South
    }
}

/// `LGraphUtil.calcPortOffset`.
pub(crate) fn calc_port_offset(a: &Arena, port: PortId, side: PortSide) -> f64 {
    let node = a.port_node(port);
    let (pos, size) = (a[port].pos, a[port].size);
    match side {
        PortSide::North => -(pos.y + size.y),
        PortSide::East => pos.x - a[node].size.x,
        PortSide::South => pos.y - a[node].size.y,
        PortSide::West => -(pos.x + size.x),
        PortSide::Undefined => 0.0,
    }
}

/// `LGraphUtil.centerPoint`.
pub(crate) fn center_point(point: &mut KVector, boundary: KVector, side: PortSide) {
    match side {
        PortSide::North => *point = KVector::new(boundary.x / 2.0, 0.0),
        PortSide::East => *point = KVector::new(boundary.x, boundary.y / 2.0),
        PortSide::South => *point = KVector::new(boundary.x / 2.0, boundary.y),
        PortSide::West => *point = KVector::new(0.0, boundary.y / 2.0),
        PortSide::Undefined => {}
    }
}

/// `LGraphUtil.provideCollectorPort`.
pub(crate) fn provide_collector_port(
    a: &mut Arena,
    node: NodeId,
    ty: PortType,
    side: PortSide,
) -> Option<PortId> {
    let port = match ty {
        PortType::Input => {
            if let Some(&p) = a[node]
                .ports
                .iter()
                .find(|&&p| a[p].props.get::<InputCollect>())
            {
                return Some(p);
            }
            let p = a.new_port();
            a[p].props.set::<InputCollect>(true);
            p
        }
        PortType::Output => {
            if let Some(&p) = a[node]
                .ports
                .iter()
                .find(|&&p| a[p].props.get::<OutputCollect>())
            {
                return Some(p);
            }
            let p = a.new_port();
            a[p].props.set::<OutputCollect>(true);
            p
        }
        PortType::Undefined => return None,
    };
    a.set_node(port, Some(node));
    a.set_side(port, side);
    let size = a[node].size;
    center_point(&mut a[port].pos, size, side);
    Some(port)
}

/// `LGraphUtil.initializePort`.
pub(crate) fn initialize_port(
    a: &mut Arena,
    port: PortId,
    pc: PortConstraints,
    direction: Direction,
    anchor_pos: Option<KVector>,
) {
    let mut side = a[port].side;
    if side == PortSide::Undefined && pc.is_side_fixed() {
        side = calc_port_side(a, port, direction);
        a.set_side(port, side);
        if !a[port].props.has::<PortBorderOffset>()
            && side != PortSide::Undefined
            && (a[port].pos.x != 0.0 || a[port].pos.y != 0.0)
        {
            let off = calc_port_offset(a, port, side);
            a[port].props.set::<PortBorderOffset>(off);
        }
    }
    if pc.is_ratio_fixed() {
        let mut ratio = 0.0;
        let node = a.port_node(port);
        match side {
            PortSide::North | PortSide::South => {
                let w = a[node].size.x;
                if w > 0.0 {
                    ratio = a[port].pos.x / w;
                }
            }
            PortSide::East | PortSide::West => {
                let h = a[node].size.y;
                if h > 0.0 {
                    ratio = a[port].pos.y / h;
                }
            }
            PortSide::Undefined => {}
        }
        a[port].props.set::<PortRatioOrPosition>(ratio);
    }
    let size = a[port].size;
    let p = &mut a[port];
    if let Some(ap) = anchor_pos {
        p.anchor = ap;
        p.explicit_anchor = true;
    } else if pc.is_side_fixed() && side != PortSide::Undefined {
        match side {
            PortSide::North => p.anchor.x = size.x / 2.0,
            PortSide::East => p.anchor = KVector::new(size.x, size.y / 2.0),
            PortSide::South => p.anchor = KVector::new(size.x / 2.0, size.y),
            PortSide::West => p.anchor.y = size.y / 2.0,
            PortSide::Undefined => {}
        }
    } else {
        p.anchor = KVector::new(size.x / 2.0, size.y / 2.0);
    }
}

/// `LGraphUtil.createExternalPortDummy`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn create_external_port_dummy(
    a: &mut Arena,
    holder: &mut Props,
    pc: PortConstraints,
    port_side: PortSide,
    net_flow: i32,
    port_node_size: KVector,
    port_position: KVector,
    port_size: KVector,
    layout_direction: Direction,
    g: GraphId,
) -> NodeId {
    let mut final_side = port_side;
    let dummy = a.new_node(g);
    a[dummy].ty = NodeType::ExternalPort;
    a[dummy].props.set::<ExtPortSize>(port_size);
    a[dummy]
        .props
        .set::<PortConstraintsProp>(PortConstraints::FixedPos);
    let border_offset = holder.get::<PortBorderOffset>();
    a[dummy].props.set::<PortBorderOffset>(border_offset);
    let dport = a.new_port();
    a.set_node(dport, Some(dummy));
    if !pc.is_side_fixed() {
        final_side = if net_flow >= 0 {
            port_side_from_direction(layout_direction)
        } else {
            port_side_from_direction(layout_direction).opposed()
        };
        holder.set::<PortSideProp>(final_side);
    }
    let mut anchor;
    let explicit = holder.has::<PortAnchor>();
    if explicit {
        anchor = holder.get::<PortAnchor>().unwrap_or_default();
    } else {
        anchor = KVector::new(port_size.x / 2.0, port_size.y / 2.0);
    }
    match final_side {
        PortSide::West => {
            a[dummy]
                .props
                .set::<LayeringLayerConstraint>(LayerConstraint::FirstSeparate);
            a[dummy]
                .props
                .set::<EdgeConstraintProp>(EdgeConstraint::OutgoingOnly);
            a[dummy].size.y = port_size.y;
            if border_offset < 0.0 {
                a[dummy].size.x = -border_offset;
            }
            a.set_side(dport, PortSide::East);
            if !explicit {
                anchor.x = port_size.x;
            }
            anchor.x -= port_size.x;
        }
        PortSide::East => {
            a[dummy]
                .props
                .set::<LayeringLayerConstraint>(LayerConstraint::LastSeparate);
            a[dummy]
                .props
                .set::<EdgeConstraintProp>(EdgeConstraint::IncomingOnly);
            a[dummy].size.y = port_size.y;
            if border_offset < 0.0 {
                a[dummy].size.x = -border_offset;
            }
            a.set_side(dport, PortSide::West);
            if !explicit {
                anchor.x = 0.0;
            }
        }
        PortSide::North => {
            a[dummy]
                .props
                .set::<InLayerConstraintProp>(InLayerConstraint::Top);
            a[dummy].size.x = port_size.x;
            if border_offset < 0.0 {
                a[dummy].size.y = -border_offset;
            }
            a.set_side(dport, PortSide::South);
            if !explicit {
                anchor.y = port_size.y;
            }
            anchor.y -= port_size.y;
        }
        PortSide::South => {
            a[dummy]
                .props
                .set::<InLayerConstraintProp>(InLayerConstraint::Bottom);
            a[dummy].size.x = port_size.x;
            if border_offset < 0.0 {
                a[dummy].size.y = -border_offset;
            }
            a.set_side(dport, PortSide::North);
            if !explicit {
                anchor.y = 0.0;
            }
        }
        PortSide::Undefined => debug_assert!(false, "undefined external port side"),
    }
    a[dport].pos = anchor;
    a[dummy].props.set::<PortAnchor>(Some(anchor));
    if pc.is_order_fixed() {
        let mut info = 0.0;
        if pc == PortConstraints::FixedOrder && holder.has::<PortIndex>() {
            let idx = holder.get::<PortIndex>().unwrap_or(0) as f64;
            info = match final_side {
                PortSide::North | PortSide::East => idx,
                PortSide::South | PortSide::West => -idx,
                PortSide::Undefined => 0.0,
            };
        } else {
            match final_side {
                PortSide::West | PortSide::East => {
                    info = port_position.y;
                    if pc.is_ratio_fixed() {
                        info /= port_node_size.y;
                    }
                }
                PortSide::North | PortSide::South => {
                    info = port_position.x;
                    if pc.is_ratio_fixed() {
                        info /= port_node_size.x;
                    }
                }
                PortSide::Undefined => {}
            }
        }
        a[dummy].props.set::<PortRatioOrPosition>(info);
    }
    a[dummy].props.set::<ExtPortSide>(final_side);
    dummy
}

/// `LGraphUtil.getExternalPortPosition`.
pub(crate) fn get_external_port_position(
    a: &mut Arena,
    g: GraphId,
    dummy: NodeId,
    port_width: f64,
    port_height: f64,
) -> KVector {
    let mut pos = a[dummy].pos;
    pos.x += a[dummy].size.x / 2.0;
    pos.y += a[dummy].size.y / 2.0;
    let off = a[dummy].props.get::<PortBorderOffset>();
    let (size, pad, goff) = (a[g].size, a[g].padding, a[g].offset);
    match a[dummy].props.get::<ExtPortSide>() {
        PortSide::North => {
            pos.x += pad.left + goff.x - port_width / 2.0;
            pos.y = -port_height - off;
            a[dummy].pos.y = -(pad.top + off + goff.y);
        }
        PortSide::East => {
            pos.x = size.x + pad.left + pad.right + off;
            pos.y += pad.top + goff.y - port_height / 2.0;
            a[dummy].pos.x = size.x + pad.right + off - goff.x;
        }
        PortSide::South => {
            pos.x += pad.left + goff.x - port_width / 2.0;
            pos.y = size.y + pad.top + pad.bottom + off;
            a[dummy].pos.y = size.y + pad.bottom + off - goff.y;
        }
        PortSide::West => {
            pos.x = -port_width - off;
            pos.y += pad.top + goff.y - port_height / 2.0;
            a[dummy].pos.x = -(pad.left + off + goff.x);
        }
        PortSide::Undefined => {}
    }
    pos
}

/// `LGraphUtil.isDescendant`.
pub(crate) fn is_descendant(a: &Arena, child: NodeId, parent: NodeId) -> bool {
    let mut next = a.node_graph(child).and_then(|g| a[g].parent);
    while let Some(current) = next {
        if current == parent {
            return true;
        }
        next = a.node_graph(current).and_then(|g| a[g].parent);
    }
    false
}

/// `LGraphUtil.changeCoordSystem`.
pub(crate) fn change_coord_system(
    a: &Arena,
    point: &mut KVector,
    old_graph: GraphId,
    new_graph: GraphId,
) {
    if old_graph == new_graph {
        return;
    }
    let mut graph = old_graph;
    loop {
        *point += a[graph].offset;
        match a[graph].parent {
            Some(node) => {
                let pad = a[graph].padding;
                point.x += pad.left;
                point.y += pad.top;
                *point += a[node].pos;
                graph = a.node_graph(node).expect("node graph");
            }
            None => break,
        }
    }
    graph = new_graph;
    loop {
        *point -= a[graph].offset;
        match a[graph].parent {
            Some(node) => {
                let pad = a[graph].padding;
                point.x -= pad.left;
                point.y -= pad.top;
                *point -= a[node].pos;
                graph = a.node_graph(node).expect("node graph");
            }
            None => break,
        }
    }
}

/// `LGraphUtil.getIndividualOrInherited`: the node's individual spacing
/// (`org.eclipse.elk.spacing.individual`) when it sets this one, else the
/// graph's value.
pub(crate) fn get_individual_or_inherited<P: Prop>(a: &Arena, node: NodeId) -> P::T {
    if let Some(Some(own)) = a[node].props.get_ref::<SpacingIndividual>() {
        if let Some(v) = own.0.get_ref::<P>() {
            return v.clone();
        }
    }
    match a.node_graph(node) {
        Some(g) => a[g].props.get::<P>(),
        None => P::default(),
    }
}

/// `LGraphUtil.getDirection`.
pub(crate) fn get_direction(a: &Arena, g: GraphId) -> Direction {
    let d = a[g].props.get::<DirectionProp>();
    if d == Direction::Undefined {
        if a[g].props.get::<AspectRatio>() >= 1.0 {
            Direction::Right
        } else {
            Direction::Down
        }
    } else {
        d
    }
}

/// `LGraphUtil.getMinimalModelOrder`.
pub(crate) fn get_minimal_model_order(a: &Arena, g: GraphId) -> i32 {
    let mut order = i32::MAX;
    for &n in &a[g].layerless {
        if a[n].props.has::<ModelOrder>() {
            order = order.min(a[n].props.get::<ModelOrder>().unwrap_or(i32::MAX));
        }
    }
    order
}

/// `LEdge.reverse(graph, adaptPorts)`.
pub(crate) fn reverse_edge(a: &mut Arena, e: EdgeId, adapt_ports: bool) {
    let old_source = a.source(e);
    let old_target = a.target(e);
    a.set_source(e, None);
    a.set_target(e, None);
    if adapt_ports && a[old_target].props.get::<InputCollect>() {
        let n = a.port_node(old_target);
        let p = provide_collector_port(a, n, PortType::Output, PortSide::East);
        a.set_source(e, p);
    } else {
        a.set_source(e, Some(old_target));
    }
    if adapt_ports && a[old_source].props.get::<OutputCollect>() {
        let n = a.port_node(old_source);
        let p = provide_collector_port(a, n, PortType::Input, PortSide::West);
        a.set_target(e, p);
    } else {
        a.set_target(e, Some(old_source));
    }
    for l in a[e].labels.clone() {
        match a[l].props.get::<EdgeLabelsPlacement>() {
            EdgeLabelPlacement::Tail => a[l]
                .props
                .set::<EdgeLabelsPlacement>(EdgeLabelPlacement::Head),
            EdgeLabelPlacement::Head => a[l]
                .props
                .set::<EdgeLabelsPlacement>(EdgeLabelPlacement::Tail),
            EdgeLabelPlacement::Center => {}
        }
    }
    let reversed = a[e].props.get::<Reversed>();
    a[e].props.set::<Reversed>(!reversed);
    a[e].bends.reverse();
}
