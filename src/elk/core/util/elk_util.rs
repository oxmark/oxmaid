//! The parts of `org.eclipse.elk.core.util.ElkUtil` that the box and
//! rectangle packing layouters need. `resizeNode(node, w, h, movePorts,
//! moveLabels)` and `effectiveMinSizeConstraintFor` are shared with the
//! layered graph transformation.

use crate::elk::graph::{ElkGraph, ElkIndex};
use crate::elk::layered::options::*;
use crate::elk::layered::props::*;
use crate::elk::layered::transform::elk_util::calc_port_side;
use crate::elk::layered::transform::node_label_and_size_calculator::get_stored;
use crate::elk::math::KVector;

pub(crate) use crate::elk::layered::transform::elk_util::{
    effective_min_size_constraint_for, resize_node,
};

/// `resizeNode(node)`: sets the size of a node from its minimal size and its
/// ports. Returns the width and height ratios, or `None` if the size
/// constraints are empty (fixed).
pub(crate) fn resize_node_by_constraints(g: &mut ElkGraph, n: ElkIndex) -> Option<KVector> {
    let size_constraint = get_stored::<NodeSizeConstraints>(&mut g.nodes[n as usize].props);
    if size_constraint.is_empty() {
        return None;
    }

    let mut new_width = 0.0;
    let mut new_height = 0.0;

    if size_constraint.contains(SizeConstraint::Ports) {
        let port_constraints = g.nodes[n as usize].props.get::<PortConstraintsProp>();
        let (mut min_north, mut min_east, mut min_south, mut min_west) = (2.0, 2.0, 2.0, 2.0);
        let direction = match g.nodes[n as usize].parent {
            None => g.nodes[n as usize].props.get::<DirectionProp>(),
            Some(p) => g.nodes[p as usize].props.get::<DirectionProp>(),
        };
        for p in g.nodes[n as usize].ports.clone() {
            let mut port_side = g.ports[p as usize].props.get::<PortSideProp>();
            if port_side == PortSide::Undefined {
                port_side = calc_port_side(g, p, direction);
                g.ports[p as usize].props.set::<PortSideProp>(port_side);
            }
            let port = &g.ports[p as usize];
            if port_constraints == PortConstraints::FixedPos {
                match port_side {
                    PortSide::North => min_north = f64::max(min_north, port.x + port.width),
                    PortSide::East => min_east = f64::max(min_east, port.y + port.height),
                    PortSide::South => min_south = f64::max(min_south, port.x + port.width),
                    PortSide::West => min_west = f64::max(min_west, port.y + port.height),
                    PortSide::Undefined => {}
                }
            } else {
                match port_side {
                    PortSide::North => min_north += port.width + 2.0,
                    PortSide::East => min_east += port.height + 2.0,
                    PortSide::South => min_south += port.width + 2.0,
                    PortSide::West => min_west += port.height + 2.0,
                    PortSide::Undefined => {}
                }
            }
        }

        new_width = f64::max(min_north, min_south);
        new_height = f64::max(min_east, min_west);
    }

    Some(resize_node(g, n, new_width, new_height, true, true))
}

/// `translate(parent, xoffset, yoffset)`: moves the children of `parent` and
/// the edges it contains.
pub(crate) fn translate(g: &mut ElkGraph, parent: ElkIndex, xoffset: f64, yoffset: f64) {
    for child in g.nodes[parent as usize].children.clone() {
        let c = &mut g.nodes[child as usize];
        c.x += xoffset;
        c.y += yoffset;
    }
    for edge in g.nodes[parent as usize].edges.clone() {
        translate_edge(g, edge, xoffset, yoffset);
    }
}

/// `translate(edge, xoffset, yoffset)`: its sections, labels and junction
/// points.
pub(crate) fn translate_edge(g: &mut ElkGraph, e: ElkIndex, xoffset: f64, yoffset: f64) {
    for section in g.edges[e as usize].sections.iter_mut() {
        // translate(section, xoffset, yoffset)
        section.start.x += xoffset;
        section.start.y += yoffset;
        for bend in section.bends.iter_mut() {
            bend.x += xoffset;
            bend.y += yoffset;
        }
        section.end.x += xoffset;
        section.end.y += yoffset;
    }
    for l in g.edges[e as usize].labels.clone() {
        let label = &mut g.labels[l as usize];
        label.x += xoffset;
        label.y += yoffset;
    }
    let props = &mut g.edges[e as usize].props;
    if props.has::<JunctionPoints>() {
        if let Some(junction_points) = props.get_mut::<JunctionPoints>() {
            for v in junction_points.iter_mut() {
                v.x += xoffset;
                v.y += yoffset;
            }
        }
    }
}

/// `translate(parent, newSize, oldSize)`: moves the content of `parent`
/// according to its content alignment, without resizing it.
pub(crate) fn translate_aligned(
    g: &mut ElkGraph,
    parent: ElkIndex,
    new_size: KVector,
    old_size: KVector,
) {
    let content_alignment = get_stored::<ContentAlignmentProp>(&mut g.nodes[parent as usize].props);
    let mut x_translate = 0.0;
    let mut y_translate = 0.0;

    // Horizontal alignment
    if new_size.x > old_size.x {
        if content_alignment.contains(ContentAlignment::HCenter) {
            x_translate = (new_size.x - old_size.x) / 2.0;
        } else if content_alignment.contains(ContentAlignment::HRight) {
            x_translate = new_size.x - old_size.x;
        }
    }

    // Vertical alignment
    if new_size.y > old_size.y {
        if content_alignment.contains(ContentAlignment::VCenter) {
            y_translate = (new_size.y - old_size.y) / 2.0;
        } else if content_alignment.contains(ContentAlignment::VBottom) {
            y_translate = new_size.y - old_size.y;
        }
    }

    translate(g, parent, x_translate, y_translate);
}
