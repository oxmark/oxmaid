//! The parts of `ElkGraphUtil`, `ElkUtil` and the ElkGraph model
//! (`ElkEdge.isSelfloop`, `getIncomingEdges`, ...) that the transformation
//! between [`ElkGraph`] and the layered graph needs.

use crate::elk::graph::{Connectable, ElkEdgeSection, ElkGraph, ElkIndex};
use crate::elk::layered::options::*;
use crate::elk::layered::props::*;
use crate::elk::math::KVector;

use super::node_label_and_size_calculator::{get_stored, DEFAULT_MIN_SIZE};

/// `ElkGraphUtil.connectableShapeToNode`.
pub(crate) fn shape_node(g: &ElkGraph, c: Connectable) -> ElkIndex {
    match c {
        Connectable::Node(n) => n,
        Connectable::Port(p) => g.ports[p as usize].parent,
    }
}

/// `ElkGraphUtil.isDescendant(child, ancestor)`: strictly below.
pub(crate) fn is_descendant(g: &ElkGraph, child: ElkIndex, ancestor: ElkIndex) -> bool {
    let mut current = child;
    while let Some(p) = g.nodes[current as usize].parent {
        current = p;
        if current == ancestor {
            return true;
        }
    }
    false
}

/// `getOutgoingEdges()` of a node or port, in creation order.
pub(crate) fn outgoing_edges(g: &ElkGraph, shape: Connectable) -> Vec<ElkIndex> {
    (0..g.edges.len() as ElkIndex)
        .filter(|&e| g.edges[e as usize].sources.contains(&shape))
        .collect()
}

/// `getIncomingEdges()` of a node or port, in creation order.
pub(crate) fn incoming_edges(g: &ElkGraph, shape: Connectable) -> Vec<ElkIndex> {
    (0..g.edges.len() as ElkIndex)
        .filter(|&e| g.edges[e as usize].targets.contains(&shape))
        .collect()
}

/// `ElkGraphUtil.allOutgoingEdges(node)`: the node's, then each port's.
pub(crate) fn all_outgoing_edges(g: &ElkGraph, n: ElkIndex) -> Vec<ElkIndex> {
    let mut v = outgoing_edges(g, Connectable::Node(n));
    for &p in &g.nodes[n as usize].ports {
        v.extend(outgoing_edges(g, Connectable::Port(p)));
    }
    v
}

/// `ElkGraphUtil.allIncomingEdges(node)`.
pub(crate) fn all_incoming_edges(g: &ElkGraph, n: ElkIndex) -> Vec<ElkIndex> {
    let mut v = incoming_edges(g, Connectable::Node(n));
    for &p in &g.nodes[n as usize].ports {
        v.extend(incoming_edges(g, Connectable::Port(p)));
    }
    v
}

/// `ElkGraphUtil.allIncidentEdges(port)`: incoming, then outgoing.
pub(crate) fn all_incident_edges_of_port(g: &ElkGraph, p: ElkIndex) -> Vec<ElkIndex> {
    let mut v = incoming_edges(g, Connectable::Port(p));
    v.extend(outgoing_edges(g, Connectable::Port(p)));
    v
}

/// `ElkEdge.isSelfloop()`.
pub(crate) fn is_selfloop(g: &ElkGraph, e: ElkIndex) -> bool {
    let edge = &g.edges[e as usize];
    let mut common = None;
    for &s in edge.sources.iter().chain(edge.targets.iter()) {
        let n = shape_node(g, s);
        match common {
            None => common = Some(n),
            Some(c) if c != n => return false,
            _ => {}
        }
    }
    true
}

/// `ElkEdge.isHyperedge()`.
pub(crate) fn is_hyperedge(g: &ElkGraph, e: ElkIndex) -> bool {
    let edge = &g.edges[e as usize];
    !(edge.sources.len() <= 1 && edge.targets.len() <= 1)
}

/// `ElkUtil.calcPortSide(port, direction)`.
pub(crate) fn calc_port_side(g: &ElkGraph, p: ElkIndex, direction: Direction) -> PortSide {
    let port = &g.ports[p as usize];
    let node = &g.nodes[port.parent as usize];
    let (nw, nh) = (node.width, node.height);
    if nw <= 0.0 && nh <= 0.0 {
        return PortSide::Undefined;
    }
    let (x, y) = (port.x, port.y);
    match direction {
        Direction::Left | Direction::Right => {
            if x < 0.0 {
                return PortSide::West;
            } else if x + port.width > nw {
                return PortSide::East;
            }
        }
        Direction::Up | Direction::Down => {
            if y < 0.0 {
                return PortSide::North;
            } else if y + port.height > nh {
                return PortSide::South;
            }
        }
        Direction::Undefined => {}
    }
    let wp = (x + port.width / 2.0) / nw;
    let hp = (y + port.height / 2.0) / nh;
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

/// `ElkUtil.calcPortOffset(port, side)`.
pub(crate) fn calc_port_offset(g: &ElkGraph, p: ElkIndex, side: PortSide) -> f64 {
    let port = &g.ports[p as usize];
    let node = &g.nodes[port.parent as usize];
    match side {
        PortSide::North => -(port.y + port.height),
        PortSide::East => port.x - node.width,
        PortSide::South => port.y - node.height,
        PortSide::West => -(port.x + port.width),
        PortSide::Undefined => 0.0,
    }
}

/// `ElkUtil.toAbsolute(point, parent)`.
pub(crate) fn to_absolute(g: &ElkGraph, point: &mut KVector, parent: Option<ElkIndex>) {
    let mut node = parent;
    while let Some(n) = node {
        point.x += g.nodes[n as usize].x;
        point.y += g.nodes[n as usize].y;
        node = g.nodes[n as usize].parent;
    }
}

/// `ElkUtil.toRelative(point, parent)`.
pub(crate) fn to_relative(g: &ElkGraph, point: &mut KVector, parent: Option<ElkIndex>) {
    let mut node = parent;
    while let Some(n) = node {
        point.x -= g.nodes[n as usize].x;
        point.y -= g.nodes[n as usize].y;
        node = g.nodes[n as usize].parent;
    }
}

/// `ElkUtil.effectiveMinSizeConstraintFor(node)`.
pub(crate) fn effective_min_size_constraint_for(g: &mut ElkGraph, n: ElkIndex) -> KVector {
    let props = &mut g.nodes[n as usize].props;
    let sc = get_stored::<NodeSizeConstraints>(props);
    if sc.contains(SizeConstraint::MinimumSize) {
        let so = get_stored::<NodeSizeOptions>(props);
        let mut min = get_stored::<NodeSizeMinimum>(props);
        if so.contains(SizeOptions::DefaultMinimumSize) {
            if min.x <= 0.0 {
                min.x = DEFAULT_MIN_SIZE;
            }
            if min.y <= 0.0 {
                min.y = DEFAULT_MIN_SIZE;
            }
        }
        return min;
    }
    KVector::default()
}

/// `ElkUtil.resizeNode(node, width, height, movePorts, moveLabels)`.
pub(crate) fn resize_node(
    g: &mut ElkGraph,
    n: ElkIndex,
    new_width: f64,
    new_height: f64,
    move_ports: bool,
    move_labels: bool,
) -> KVector {
    let old = KVector::new(g.nodes[n as usize].width, g.nodes[n as usize].height);
    let mut new_size = effective_min_size_constraint_for(g, n);
    new_size.x = new_size.x.max(new_width);
    new_size.y = new_size.y.max(new_height);
    let width_ratio = new_size.x / old.x;
    let height_ratio = new_size.y / old.y;
    let width_diff = new_size.x - old.x;
    let height_diff = new_size.y - old.y;
    if move_ports {
        let direction = match g.nodes[n as usize].parent {
            None => g.nodes[n as usize].props.get::<DirectionProp>(),
            Some(p) => g.nodes[p as usize].props.get::<DirectionProp>(),
        };
        let fixed =
            g.nodes[n as usize].props.get::<PortConstraintsProp>() == PortConstraints::FixedPos;
        for p in g.nodes[n as usize].ports.clone() {
            let mut side = g.ports[p as usize].props.get::<PortSideProp>();
            if side == PortSide::Undefined {
                side = calc_port_side(g, p, direction);
                g.ports[p as usize].props.set::<PortSideProp>(side);
            }
            let port = &mut g.ports[p as usize];
            match side {
                PortSide::North => {
                    if !fixed {
                        port.x *= width_ratio;
                    }
                }
                PortSide::East => {
                    port.x += width_diff;
                    if !fixed {
                        port.y *= height_ratio;
                    }
                }
                PortSide::South => {
                    if !fixed {
                        port.x *= width_ratio;
                    }
                    port.y += height_diff;
                }
                PortSide::West => {
                    if !fixed {
                        port.y *= height_ratio;
                    }
                }
                PortSide::Undefined => {}
            }
        }
    }
    g.nodes[n as usize].width = new_size.x;
    g.nodes[n as usize].height = new_size.y;
    if move_labels {
        for l in g.nodes[n as usize].labels.clone() {
            let label = &mut g.labels[l as usize];
            let midx = label.x + label.width / 2.0;
            let midy = label.y + label.height / 2.0;
            let wp = midx / old.x;
            let hp = midy / old.y;
            if wp + hp >= 1.0 {
                if wp - hp > 0.0 && midy >= 0.0 {
                    label.x += width_diff;
                    label.y += height_diff * hp;
                } else if wp - hp < 0.0 && midx >= 0.0 {
                    label.x += width_diff * wp;
                    label.y += height_diff;
                }
            }
        }
    }
    // SizeConstraint.fixed() is the empty set.
    g.nodes[n as usize]
        .props
        .set::<NodeSizeConstraints>(EnumSet::none());
    KVector::new(width_ratio, height_ratio)
}

/// `ElkGraphUtil.firstEdgeSection(edge, true, true)`.
pub(crate) fn first_edge_section(g: &mut ElkGraph, e: ElkIndex) -> &mut ElkEdgeSection {
    let edge = &mut g.edges[e as usize];
    if edge.sections.is_empty() {
        edge.sections.push(ElkEdgeSection::default());
    } else {
        let s = &mut edge.sections[0];
        s.bends.clear();
        s.start = KVector::default();
        s.end = KVector::default();
        edge.sections.truncate(1);
    }
    &mut edge.sections[0]
}

/// `ElkUtil.applyVectorChain(chain, section)`.
pub(crate) fn apply_vector_chain(chain: &[KVector], section: &mut ElkEdgeSection) {
    assert!(
        chain.len() >= 2,
        "The vector chain must contain at least a source and a target point."
    );
    section.start = chain[0];
    section.bends = chain[1..chain.len() - 1].to_vec();
    section.end = chain[chain.len() - 1];
}
