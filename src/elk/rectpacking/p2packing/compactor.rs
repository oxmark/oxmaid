//! `Compactor`: packs the rectangles with `RowFillingAndCompaction`, then
//! tries further target widths and keeps the best packing.

use super::row_filling_and_compaction::RowFillingAndCompaction;
use crate::elk::graph::{ElkGraph, ElkIndex, ElkNode};
use crate::elk::rectpacking::options::internal_properties::*;
use crate::elk::rectpacking::options::rect_packing_options::{
    defaults, PackingCompactionIterations,
};
use crate::elk::rectpacking::util::drawing_data::DrawingData;
use crate::elk::rectpacking::util::Rows;

/// `process(graph, progressMonitor)`: returns the value of `ROWS`.
pub(crate) fn process(g: &mut ElkGraph, graph: ElkIndex) -> Rows {
    let props = &mut g.nodes[graph as usize].props;
    let aspect_ratio = props.get::<defaults::AspectRatio>();
    let node_node_spacing = props.get::<defaults::SpacingNodeNode>();
    let padding = *props.get_mut::<defaults::Padding>();

    let mut second_it = RowFillingAndCompaction::new(aspect_ratio, node_node_spacing);
    let (mut drawing, rows) = second_it.start(g, graph, padding);

    // Begin possible iterations to improve rectpacking by setting a new target width and repeating the compaction.
    copy_row_width_change_values(g, graph, &second_it);

    // Begin more compaction iterations if more than one iteration is specified.
    let mut iterations = g.nodes[graph as usize]
        .props
        .get::<PackingCompactionIterations>();
    while iterations > 1 {
        // Create a shallow clone based on properties and sizes of children (not grandchildren).
        let mut clone = clone(g, graph);
        let old_sm = drawing.get_scale_measure();
        // Calculate new target width and configure clone.
        configure_second_iteration(g, graph, &mut clone, &drawing);
        // Run additional compaction step.
        second_it = RowFillingAndCompaction::new(aspect_ratio, node_node_spacing);
        let (new_drawing, _) = second_it.start(&mut clone, 0, padding);

        // Compare scale measure and choose the best packing.
        let new_sm = new_drawing.get_scale_measure();
        if new_sm >= old_sm && !new_sm.is_nan() {
            // If the new packing is better apply packing to original graph.
            let children = g.nodes[graph as usize].children.clone();
            for (i, &child) in children.iter().enumerate() {
                copy_position(&clone, clone.nodes[0].children[i], g, child);
            }
            copy_row_width_change_values(g, graph, &second_it);
            drawing.set_drawing_width(new_drawing.get_drawing_width());
            drawing.set_drawing_height(new_drawing.get_drawing_height());
        }
        iterations -= 1;
    }

    let props = &mut g.nodes[graph as usize].props;
    props.set::<DrawingHeight>(Some(drawing.get_drawing_height()));
    props.set::<DrawingWidth>(Some(drawing.get_drawing_width()));
    rows
}

/// `copyRowWidthChangeValues(graph, compaction)`.
fn copy_row_width_change_values(
    g: &mut ElkGraph,
    graph: ElkIndex,
    compaction: &RowFillingAndCompaction,
) {
    let props = &mut g.nodes[graph as usize].props;
    props.set::<MinRowIncrease>(compaction.potential_row_width_increase_min);
    props.set::<MaxRowIncrease>(compaction.potential_row_width_increase_max);
    props.set::<MinRowDecrease>(compaction.potential_row_width_decrease_min);
    props.set::<MaxRowDecrease>(compaction.potential_row_width_decrease_max);
}

/// `configureSecondIteration(layoutGraph, clone, drawing)`: sets the next
/// target width to try on the clone.
fn configure_second_iteration(
    g: &mut ElkGraph,
    layout_graph: ElkIndex,
    clone: &mut ElkGraph,
    drawing: &DrawingData,
) {
    let props = &mut g.nodes[layout_graph as usize].props;
    let padding = *props.get_mut::<defaults::Padding>();
    let aspect_ratio = props.get::<defaults::AspectRatio>();
    let child_count = g.nodes[layout_graph as usize].children.len();
    let props = &g.nodes[layout_graph as usize].props;
    let ratio = (drawing.get_drawing_width() + padding.horizontal())
        / (drawing.get_drawing_height() + padding.vertical());

    // Try to layout again if the aspect ratio seems to be bad
    if child_count > 1 && props.get::<MinRowIncrease>() != f64::INFINITY && ratio < aspect_ratio {
        // The drawing is too high, this means the approximated target width is too low
        // The new target width will be set to the next higher value that would change something.
        let target_width =
            props.get::<TargetWidth>().expect("target width") + props.get::<MinRowIncrease>();
        clone.nodes[0].props.set::<TargetWidth>(Some(target_width));
    } else if child_count > 1
        && props.get::<MinRowDecrease>() != f64::INFINITY
        && ratio > aspect_ratio
    {
        // The drawing is too wide, this means the approximated target width is too high.
        // The new target width will be set to the next smaller value that would change something.
        let target_width =
            crate::elk::layered::p3order::abstract_barycenter_port_distributor::java_max(
                props.get::<MinWidth>().expect("min width"),
                clone.nodes[0]
                    .props
                    .get::<TargetWidth>()
                    .expect("target width")
                    - props.get::<MinRowDecrease>(),
            );
        clone.nodes[0].props.set::<TargetWidth>(Some(target_width));
    }
}

/// `clone(node)`: a new graph whose root (index 0) has the properties of the
/// node and whose children have the properties, sizes and positions of the
/// node's children (not grandchildren).
fn clone(g: &ElkGraph, node: ElkIndex) -> ElkGraph {
    let mut clone = ElkGraph::default();
    let original = &g.nodes[node as usize];
    clone.nodes.push(ElkNode {
        props: original.props.clone(),
        ..ElkNode::default()
    });
    for &child in &original.children {
        let c = &g.nodes[child as usize];
        let new_child = clone.nodes.len() as ElkIndex;
        clone.nodes.push(ElkNode {
            id: c.id.clone(),
            parent: Some(0),
            x: c.x,
            y: c.y,
            width: c.width,
            height: c.height,
            props: c.props.clone(),
            ..ElkNode::default()
        });
        clone.nodes[0].children.push(new_child);
    }
    clone
}

/// `copyPosition(node, other)`: copies the position and size of `node` (in
/// `from`) to `other`, and recursively those of their children.
fn copy_position(from: &ElkGraph, node: ElkIndex, g: &mut ElkGraph, other: ElkIndex) {
    let n = &from.nodes[node as usize];
    let o = &mut g.nodes[other as usize];
    o.width = n.width;
    o.height = n.height;
    o.x = n.x;
    o.y = n.y;
    for (i, &child) in n.children.iter().enumerate() {
        let other_child = g.nodes[other as usize].children[i];
        copy_position(from, child, g, other_child);
    }
}
