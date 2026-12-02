//! `OrthogonalSelfLoopRouter` and its `PolylineSelfLoopRouter` subclass:
//! compute the bend points of self loops, place their labels and enlarge the
//! node margins to cover both.

use super::super::self_hyper_loop_labels::SelfHyperLoopLabels;
use super::super::self_loop_holder::SelfLoopHolder;
use crate::elk::layered::graph::Arena;
use crate::elk::layered::options::PortSide;
use crate::elk::layered::props::{
    EdgeLabelsInline, SpacingEdgeEdge, SpacingEdgeLabel, SpacingNodeSelfLoop,
};
use crate::elk::layered::util::get_individual_or_inherited;
use crate::elk::math::{KVector, KVectorChain, Spacing};

/// `EdgeRoutingDirection`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum EdgeRoutingDirection {
    Clockwise,
    CounterClockwise,
}

/// `PolylineSelfLoopRouter.CORNER_DISTANCE`.
const CORNER_DISTANCE: f64 = 10.0;
/// `PolylineSelfLoopRouter.TOLERANCE`.
const TOLERANCE: f64 = 0.01;

/// `Math.max` for doubles.
fn java_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a == 0.0 && b == 0.0 {
        if a.is_sign_negative() && b.is_sign_negative() {
            -0.0
        } else {
            0.0
        }
    } else if a >= b {
        a
    } else {
        b
    }
}

/// `Math.min` for doubles.
fn java_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a == 0.0 && b == 0.0 {
        if a.is_sign_negative() || b.is_sign_negative() {
            -0.0
        } else {
            0.0
        }
    } else if a <= b {
        a
    } else {
        b
    }
}

/// `Math.signum`.
fn java_signum(v: f64) -> f64 {
    if v == 0.0 || v.is_nan() {
        v
    } else if v > 0.0 {
        1.0
    } else {
        -1.0
    }
}

/// `routeSelfLoops(slHolder)`; `polyline` selects the
/// `PolylineSelfLoopRouter` bend point modification.
pub(crate) fn route_self_loops(a: &mut Arena, h: &mut SelfLoopHolder, polyline: bool) {
    let n = h.l_node;
    let node_size = a[n].size;
    let edge_edge = get_individual_or_inherited::<SpacingEdgeEdge>(a, n);
    let edge_label = get_individual_or_inherited::<SpacingEdgeLabel>(a, n);
    let node_sl = get_individual_or_inherited::<SpacingNodeSelfLoop>(a, n);

    let mut new_margins = a[n].margin;
    let positions = compute_routing_slot_positions(a, h, edge_edge, edge_label, node_sl);

    for l in 0..h.sl_hyper_loops.len() {
        for ei in h.sl_hyper_loops[l].sl_edges.clone() {
            let l_edge = h.sl_edges[ei].l_edge;
            let dir = compute_edge_routing_direction(a, h, ei);
            let mut bends = compute_orthogonal_bend_points(a, h, ei, dir, &positions);
            if polyline {
                bends = modify_bend_points(a, h, ei, bends);
            }
            a[l_edge].bends.clear();
            a[l_edge].bends.extend(bends.iter().copied());
            for bp in &bends {
                update_new_node_margins(node_size, &mut new_margins, *bp);
            }
        }
        if h.sl_hyper_loops[l].sl_labels.is_some() {
            let routing_slot = h.sl_hyper_loops[l].routing_slot;
            let labels = h.sl_hyper_loops[l].sl_labels.as_mut().unwrap();
            place_labels(a, routing_slot, labels, &positions, edge_label);
            update_new_node_margins_labels(node_size, &mut new_margins, labels);
        }
    }
    a[n].margin = new_margins;
}

fn compute_edge_routing_direction(
    a: &Arena,
    h: &SelfLoopHolder,
    ei: usize,
) -> EdgeRoutingDirection {
    let e = &h.sl_edges[ei];
    let sp = h.l_port(e.sl_source);
    let ss = a[sp].side;
    let tp = h.l_port(e.sl_target);
    let ts = a[tp].side;
    if ss == ts {
        if a[sp].id < a[tp].id {
            EdgeRoutingDirection::Clockwise
        } else {
            EdgeRoutingDirection::CounterClockwise
        }
    } else if ss.right() == ts {
        EdgeRoutingDirection::Clockwise
    } else if ss.left() == ts {
        EdgeRoutingDirection::CounterClockwise
    } else {
        let lp = &h.sl_hyper_loops[e.sl_hyper_loop.expect("hyper loop")];
        if lp.occupied_port_sides.contains(ss.right()) {
            EdgeRoutingDirection::Clockwise
        } else {
            EdgeRoutingDirection::CounterClockwise
        }
    }
}

fn place_labels(
    a: &Arena,
    routing_slot: [i32; 5],
    labels: &mut SelfHyperLoopLabels,
    positions: &[Vec<f64>],
    mut edge_label_distance: f64,
) {
    let side = labels.side.expect("label side");
    let mut pos = positions[side as usize][routing_slot[side as usize] as usize];
    let inline = labels
        .l_labels
        .iter()
        .any(|&l| a[l].props.get::<EdgeLabelsInline>());
    if inline {
        edge_label_distance = 0.0;
    }
    match side {
        PortSide::North => {
            pos -= edge_label_distance + labels.size.y;
            labels.position.y = pos;
        }
        PortSide::South => {
            pos += edge_label_distance;
            labels.position.y = pos;
        }
        PortSide::West => {
            pos -= edge_label_distance + labels.size.x;
            labels.position.x = pos;
        }
        PortSide::East => {
            pos += edge_label_distance;
            labels.position.x = pos;
        }
        PortSide::Undefined => {}
    }
}

fn update_new_node_margins(node_size: KVector, m: &mut Spacing, bp: KVector) {
    m.left = java_max(m.left, -bp.x);
    m.right = java_max(m.right, bp.x - node_size.x);
    m.top = java_max(m.top, -bp.y);
    m.bottom = java_max(m.bottom, bp.y - node_size.y);
}

fn update_new_node_margins_labels(
    node_size: KVector,
    m: &mut Spacing,
    labels: &SelfHyperLoopLabels,
) {
    let mut pos = labels.position;
    update_new_node_margins(node_size, m, pos);
    pos += labels.size;
    update_new_node_margins(node_size, m, pos);
}

fn compute_routing_slot_positions(
    a: &Arena,
    h: &SelfLoopHolder,
    edge_edge: f64,
    edge_label: f64,
    node_sl: f64,
) -> Vec<Vec<f64>> {
    let mut positions: Vec<Vec<f64>> = (0..5)
        .map(|i| vec![0.0; h.routing_slot_count[i] as usize])
        .collect();
    initialize_with_max_label_height(&mut positions, h, PortSide::North);
    initialize_with_max_label_height(&mut positions, h, PortSide::South);
    for side in [
        PortSide::North,
        PortSide::East,
        PortSide::South,
        PortSide::West,
    ] {
        compute_positions(a, &mut positions, h, side, edge_edge, edge_label, node_sl);
    }
    positions
}

fn initialize_with_max_label_height(
    positions: &mut [Vec<f64>],
    h: &SelfLoopHolder,
    side: PortSide,
) {
    let sp = &mut positions[side as usize];
    for lp in &h.sl_hyper_loops {
        if let Some(labels) = &lp.sl_labels {
            if labels.side == Some(side) {
                let slot = lp.routing_slot(side) as usize;
                sp[slot] = java_max(sp[slot], labels.size.y);
            }
        }
    }
}

fn compute_positions(
    a: &Arena,
    positions: &mut [Vec<f64>],
    h: &SelfLoopHolder,
    side: PortSide,
    edge_edge: f64,
    edge_label: f64,
    node_sl: f64,
) {
    let mut curr = compute_baseline_position(a, h, side, node_sl);
    let factor = if side == PortSide::North || side == PortSide::West {
        -1.0
    } else {
        1.0
    };
    for slot in positions[side as usize].iter_mut() {
        let mut largest = *slot;
        if largest > 0.0 {
            largest += edge_label;
        }
        *slot = curr;
        curr += factor * (largest + edge_edge);
    }
}

fn compute_baseline_position(a: &Arena, h: &SelfLoopHolder, side: PortSide, node_sl: f64) -> f64 {
    let n = &a[h.l_node];
    let m = n.margin;
    match side {
        PortSide::North => -m.top - node_sl,
        PortSide::East => n.size.x + m.right + node_sl,
        PortSide::South => n.size.y + m.bottom + node_sl,
        PortSide::West => -m.left - node_sl,
        PortSide::Undefined => -1.0,
    }
}

fn compute_orthogonal_bend_points(
    a: &Arena,
    h: &SelfLoopHolder,
    ei: usize,
    dir: EdgeRoutingDirection,
    positions: &[Vec<f64>],
) -> KVectorChain {
    let mut bends = KVectorChain::new();
    add_outer_bend_point(a, h, ei, h.sl_edges[ei].sl_source, positions, &mut bends);
    add_corner_bend_points(a, h, ei, dir, positions, &mut bends);
    add_outer_bend_point(a, h, ei, h.sl_edges[ei].sl_target, positions, &mut bends);
    bends
}

fn add_outer_bend_point(
    a: &Arena,
    h: &SelfLoopHolder,
    ei: usize,
    sl_port: usize,
    positions: &[Vec<f64>],
    bends: &mut KVectorChain,
) {
    let lp = &h.sl_hyper_loops[h.sl_edges[ei].sl_hyper_loop.expect("hyper loop")];
    let p = h.l_port(sl_port);
    let side = a[p].side;
    let mut result = get_base_vector(side, lp.routing_slot(side), positions);
    let anchor = a[p].pos + a[p].anchor;
    match side {
        PortSide::North | PortSide::South => result.x += anchor.x,
        PortSide::East | PortSide::West => result.y += anchor.y,
        PortSide::Undefined => {}
    }
    bends.push(result);
}

fn add_corner_bend_points(
    a: &Arena,
    h: &SelfLoopHolder,
    ei: usize,
    dir: EdgeRoutingDirection,
    positions: &[Vec<f64>],
    bends: &mut KVectorChain,
) {
    let e = &h.sl_edges[ei];
    let src_side = a[h.l_port(e.sl_source)].side;
    let tgt_side = a[h.l_port(e.sl_target)].side;
    if src_side == tgt_side {
        return;
    }
    let lp = &h.sl_hyper_loops[e.sl_hyper_loop.expect("hyper loop")];
    let mut label_side: Option<PortSide> = None;
    let mut l_size: Option<KVector> = None;
    let inline = e.is_inline(a);
    if inline {
        if let Some(labels) = &lp.sl_labels {
            label_side = labels.side;
            l_size = Some(labels.size);
        }
    }
    let mut curr = src_side;
    while curr != tgt_side {
        let next = if dir == EdgeRoutingDirection::Clockwise {
            curr.right()
        } else {
            curr.left()
        };
        let mut cc = get_base_vector(curr, lp.routing_slot(curr), positions);
        let mut nc = get_base_vector(next, lp.routing_slot(next), positions);
        if let (true, Some(ls), Some(size)) = (inline, label_side, l_size) {
            if curr == ls {
                adjust_vector_for_label_side(&mut cc, ls, size);
            } else if next == ls {
                adjust_vector_for_label_side(&mut nc, ls, size);
            }
        }
        bends.push(cc + nc);
        curr = next;
    }
}

fn get_base_vector(side: PortSide, routing_slot: i32, positions: &[Vec<f64>]) -> KVector {
    let position = positions[side as usize][routing_slot as usize];
    match side {
        PortSide::North | PortSide::South => KVector::new(0.0, position),
        PortSide::East | PortSide::West => KVector::new(position, 0.0),
        PortSide::Undefined => panic!("undefined port side"),
    }
}

fn adjust_vector_for_label_side(v: &mut KVector, side: PortSide, size: KVector) {
    match side {
        PortSide::North => v.y -= size.y / 2.0,
        PortSide::South => v.y += size.y / 2.0,
        PortSide::West => v.x -= size.x / 2.0,
        PortSide::East => v.x += size.x / 2.0,
        PortSide::Undefined => {}
    }
}

/// `PolylineSelfLoopRouter.modifyBendPoints`.
fn modify_bend_points(
    a: &Arena,
    h: &SelfLoopHolder,
    ei: usize,
    mut bends: KVectorChain,
) -> KVectorChain {
    let sp = h.l_port(h.sl_edges[ei].sl_source);
    bends.insert(0, a[sp].pos + a[sp].anchor);
    let tp = h.l_port(h.sl_edges[ei].sl_target);
    bends.push(a[tp].pos + a[tp].anchor);
    cut_corners(&bends, CORNER_DISTANCE)
}

/// `PolylineSelfLoopRouter.cutCorners`.
fn cut_corners(bends: &KVectorChain, distance: f64) -> KVectorChain {
    let mut result = KVectorChain::new();
    let mut corner = bends[0];
    let mut next = bends[1];
    for &bp in &bends[2..] {
        let previous = corner;
        corner = next;
        next = bp;
        let mut o1 = near_zero_to_zero(previous - corner);
        let mut o2 = near_zero_to_zero(next - corner);
        let mut eff = distance;
        eff = java_min(eff, (o1.x + o1.y).abs() / 2.0);
        eff = java_min(eff, (o2.x + o2.y).abs() / 2.0);
        o1.x = java_signum(o1.x) * eff;
        o1.y = java_signum(o1.y) * eff;
        o2.x = java_signum(o2.x) * eff;
        o2.y = java_signum(o2.y) * eff;
        result.push(o1 + corner);
        result.push(o2 + corner);
    }
    result
}

fn near_zero_to_zero(mut v: KVector) -> KVector {
    if v.x >= -TOLERANCE && v.x <= TOLERANCE {
        v.x = 0.0;
    }
    if v.y >= -TOLERANCE && v.y <= TOLERANCE {
        v.y = 0.0;
    }
    v
}
