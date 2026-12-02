//! `LabelDummyRemover`: places the labels represented by label dummies and
//! removes the dummies, joining their edges.

use crate::elk::layered::graph::{Arena, GraphId, LabelId, NodeId};
use crate::elk::layered::options::{Direction, EdgeRouting, LabelSide, NodeType, PortSide};
use crate::elk::layered::props::{
    DirectionProp, EdgeLabelsInline, EdgeRoutingProp, EdgeThickness, JunctionPoints, LabelSideProp,
    Origin, OriginProp, RepresentedLabels, SpacingEdgeLabel, SpacingLabelLabel,
};
use crate::elk::math::KVector;

/// `LabelDummyRemover.process`.
pub(crate) fn process(a: &mut Arena, g: GraphId) {
    let edge_label_spacing = a[g].props.get::<SpacingEdgeLabel>();
    let label_label_spacing = a[g].props.get::<SpacingLabelLabel>();
    let direction = a[g].props.get::<DirectionProp>();
    let polyline = a[g].props.get::<EdgeRoutingProp>() == EdgeRouting::Polyline;
    for layer in a[g].layers.clone() {
        let mut i = 0;
        while i < a[layer].nodes.len() {
            let node = a[layer].nodes[i];
            if a[node].ty != NodeType::Label {
                i += 1;
                continue;
            }
            let Some(Origin::Edge(origin_edge)) = a[node].props.get::<OriginProp>() else {
                panic!("label dummy without origin edge");
            };
            let thickness = a[origin_edge].props.get::<EdgeThickness>();
            let below = a[node].props.get::<LabelSideProp>() == LabelSide::Below;
            let mut pos = a[node].pos;
            if below {
                pos.y += thickness + edge_label_spacing;
            }
            let space = KVector::new(
                a[node].size.x,
                a[node].size.y
                    + if is_inline_edge_label(a, node) {
                        0.0
                    } else {
                        -thickness - edge_label_spacing
                    },
            );
            let labels = a[node].props.get::<RepresentedLabels>().unwrap_or_default();
            if direction.is_vertical() {
                place_labels_for_vertical_layout(
                    a,
                    &labels,
                    pos,
                    label_label_spacing,
                    space,
                    below,
                    direction,
                );
            } else {
                place_labels_for_horizontal_layout(a, &labels, pos, label_label_spacing, space);
            }
            a[origin_edge].labels.extend(labels);
            join_at(a, node, polyline);
            // `nodeIterator.remove()`: the node keeps its layer reference.
            a[layer].nodes.remove(i);
        }
    }
}

/// `LNode.isInlineEdgeLabel()`.
pub(crate) fn is_inline_edge_label(a: &Arena, n: NodeId) -> bool {
    a[n].ty == NodeType::Label
        && a[n]
            .props
            .get_ref::<RepresentedLabels>()
            .and_then(|l| l.as_ref())
            .expect("represented labels")
            .iter()
            .all(|&l| a[l].props.get::<EdgeLabelsInline>())
}

fn place_labels_for_horizontal_layout(
    a: &mut Arena,
    labels: &[LabelId],
    mut pos: KVector,
    spacing: f64,
    space: KVector,
) {
    for &l in labels {
        a[l].pos.x = pos.x + (space.x - a[l].size.x) / 2.0;
        a[l].pos.y = pos.y;
        pos.y += a[l].size.y + spacing;
    }
}

fn place_labels_for_vertical_layout(
    a: &mut Arena,
    labels: &[LabelId],
    mut pos: KVector,
    spacing: f64,
    space: KVector,
    left_aligned: bool,
    direction: Direction,
) {
    let inline = labels.iter().all(|&l| a[l].props.get::<EdgeLabelsInline>());
    let mut effective = labels.to_vec();
    if direction == Direction::Up {
        effective.reverse();
    }
    for l in effective {
        a[l].pos.x = pos.x;
        if inline {
            a[l].pos.y = pos.y + (space.y - a[l].size.y) / 2.0;
        } else if left_aligned {
            a[l].pos.y = pos.y;
        } else {
            a[l].pos.y = pos.y + space.y - a[l].size.y;
        }
        pos.x += a[l].size.x + spacing;
    }
}

/// A copy of `LongEdgeJoiner.joinAt(longEdgeDummy, addUnnecessaryBendpoints)`.
pub(crate) fn join_at(a: &mut Arena, dummy: NodeId, add_unnecessary_bendpoints: bool) {
    let input = a.ports_on_side(dummy, PortSide::West)[0];
    let output = a.ports_on_side(dummy, PortSide::East)[0];
    let mut edge_count = a[input].incoming.len();
    let unnecessary = a.absolute_anchor(a[dummy].ports[0]);
    while edge_count > 0 {
        edge_count -= 1;
        let surviving = a[input].incoming[0];
        let dropped = a[output].outgoing[0];
        let dropped_target = a.target(dropped);
        let idx = a[dropped_target]
            .incoming
            .iter()
            .position(|&e| e == dropped)
            .expect("dropped edge");
        // `setTargetAndInsertAtIndex`: Java removes the edge from its old
        // target first, then inserts at the index computed before.
        a.set_target_at(surviving, Some(dropped_target), idx);
        a.set_source(dropped, None);
        a.set_target(dropped, None);
        if add_unnecessary_bendpoints {
            a[surviving].bends.push(unnecessary);
        }
        let bends = a[dropped].bends.clone();
        a[surviving].bends.extend(bends);
        let labels = a[dropped].labels.clone();
        a[surviving].labels.extend(labels);
        // `getProperty(JUNCTION_POINTS)` stores a clone of the (empty) default.
        let dropped_jps = a[dropped].props.get_mut::<JunctionPoints>().clone();
        let surviving_jps = a[surviving].props.get_mut::<JunctionPoints>();
        if let Some(d) = dropped_jps {
            match surviving_jps {
                Some(s) => s.extend(d),
                None => *surviving_jps = Some(d),
            }
        }
    }
}
