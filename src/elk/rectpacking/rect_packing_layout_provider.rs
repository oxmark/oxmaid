//! `RectPackingLayoutProvider` (`org.eclipse.elk.rectpacking`): packs the
//! children of a node, which are treated as isolated rectangles, in rows.
//!
//! Depending on the settings, the rectangles are laid out by the box
//! layouter (`trybox`), or the width of the drawing is approximated (phase
//! 1), the rectangles are packed in rows of that width (phase 2) and expanded
//! to fill the drawing (phase 3).

use super::intermediate::intermediate_processor_strategy::IntermediateProcessorStrategy;
use super::options::internal_properties::{DrawingHeight, DrawingWidth};
use super::options::rect_packing_options::*;
use super::p1widthapproximation::width_approximation_strategy::WidthApproximationStrategy;
use super::p1widthapproximation::{greedy_width_approximator, target_width_width_approximator};
use super::p2packing::packing_strategy::PackingStrategy;
use super::p2packing::{compactor, no_placement, simple_placement};
use super::p3whitespaceelimination::white_space_elimination_strategy::WhiteSpaceEliminationStrategy;
use super::p3whitespaceelimination::{equal_whitespace_eliminator, to_aspectratio_node_expander};
use super::util::Rows;
use crate::elk::common::node_micro_layout::NodeMicroLayout;
use crate::elk::core::util::box_layout_provider;
use crate::elk::core::util::elk_util::{resize_node, translate_aligned};
use crate::elk::graph::{ElkGraph, ElkIndex};
use crate::elk::layered::p3order::abstract_barycenter_port_distributor::java_max;
use crate::elk::layered::props::{
    Interactive, NodeSizeFixedGraphSize, OmitNodeMicroLayout, Priority,
};
use crate::elk::math::{KVector, Spacing};

/// One step of the assembled algorithm.
#[derive(Clone, Copy, Debug)]
enum Step {
    Processor(IntermediateProcessorStrategy),
    WidthApproximation(WidthApproximationStrategy),
    Packing(PackingStrategy),
    WhiteSpaceElimination(WhiteSpaceEliminationStrategy),
}

/// `layout(layoutGraph, progressMonitor)`.
pub(crate) fn layout(g: &mut ElkGraph, layout_graph: ElkIndex) {
    let props = &mut g.nodes[layout_graph as usize].props;
    let padding = *props.get_mut::<defaults::Padding>();
    let fixed_graph_size = props.get::<NodeSizeFixedGraphSize>();
    let node_node_spacing = props.get::<defaults::SpacingNodeNode>();
    let try_box = props.get::<Trybox>();
    let rectangles = g.nodes[layout_graph as usize].children.clone();

    // if requested, compute nodes's dimensions, place node labels, ports, port labels, etc.
    if !g.nodes[layout_graph as usize]
        .props
        .get::<OmitNodeMicroLayout>()
    {
        NodeMicroLayout::for_graph(layout_graph).execute(g);
    }

    // Check whether regions are stackable and do box layout instead.
    let mut stackable = false;
    if try_box && rectangles.len() >= 3 {
        let height = |n: ElkIndex| g.nodes[n as usize].height;
        let mut region2 = rectangles[0];
        let mut region3 = rectangles[1];
        let mut counter = 0;
        while counter + 2 < rectangles.len() {
            let region1 = region2;
            region2 = region3;
            region3 = rectangles[counter + 2];
            if height(region1) >= height(region2) + height(region3) + node_node_spacing
                || height(region3) >= height(region1) + height(region2) + node_node_spacing
            {
                stackable = true;
                break;
            } else {
                counter += 1;
            }
        }
    } else {
        stackable = true;
    }
    if !stackable {
        // Set priority to invoke box layout.
        let mut priority = rectangles.len() as i32;
        for &elk_node in &rectangles {
            g.nodes[elk_node as usize].props.set::<Priority>(priority);
            priority -= 1;
        }
        box_layout_provider::layout(g, layout_graph);
        return;
    }

    // Invoke each layout processor
    let mut rows: Option<Rows> = None;
    for step in assemble_algorithm(g, layout_graph) {
        match step {
            Step::Processor(p) => p.process(g, layout_graph),
            Step::WidthApproximation(WidthApproximationStrategy::Greedy) => {
                greedy_width_approximator::process(g, layout_graph)
            }
            Step::WidthApproximation(WidthApproximationStrategy::TargetWidth) => {
                target_width_width_approximator::process(g, layout_graph)
            }
            Step::Packing(PackingStrategy::Compaction) => {
                rows = Some(compactor::process(g, layout_graph))
            }
            Step::Packing(PackingStrategy::Simple) => {
                rows = Some(simple_placement::process(g, layout_graph))
            }
            Step::Packing(PackingStrategy::None) => no_placement::process(g, layout_graph),
            Step::WhiteSpaceElimination(WhiteSpaceEliminationStrategy::EqualBetweenStructures) => {
                equal_whitespace_eliminator::process(g, layout_graph, rows.as_mut())
            }
            Step::WhiteSpaceElimination(WhiteSpaceEliminationStrategy::ToAspectRatio) => {
                to_aspectratio_node_expander::process(g, layout_graph, rows.as_mut())
            }
            Step::WhiteSpaceElimination(WhiteSpaceEliminationStrategy::None) => {}
        }
    }

    // Content alignment
    let rectangles = g.nodes[layout_graph as usize].children.clone();
    let mut real_width = 0.0;
    let mut real_height = 0.0;
    for &rect in &rectangles {
        let r = &g.nodes[rect as usize];
        real_width = java_max(real_width, r.x + r.width);
        real_height = java_max(real_height, r.y + r.height);
    }

    let props = &g.nodes[layout_graph as usize].props;
    let drawing_width = props.get::<DrawingWidth>().expect("drawing width");
    let drawing_height = props.get::<DrawingHeight>().expect("drawing height");
    translate_aligned(
        g,
        layout_graph,
        KVector::new(drawing_width, drawing_height),
        KVector::new(real_width, real_height),
    );

    // Final touch.
    apply_padding(g, &rectangles, padding);

    if !fixed_graph_size {
        resize_node(
            g,
            layout_graph,
            drawing_width + padding.horizontal(),
            drawing_height + padding.vertical(),
            false,
            true,
        );
    }

    // Do micro layout again since the whitespace elimination and other things might have changed node sizes.
    if !g.nodes[layout_graph as usize]
        .props
        .get::<OmitNodeMicroLayout>()
    {
        NodeMicroLayout::for_graph(layout_graph).execute(g);
    }
}

/// `applyPadding(rectangles, padding)`: shifts the rectangles by the padding.
fn apply_padding(g: &mut ElkGraph, rectangles: &[ElkIndex], padding: Spacing) {
    for &rect in rectangles {
        let r = &mut g.nodes[rect as usize];
        r.x += padding.left;
        r.y += padding.top;
    }
}

/// `assembleAlgorithm(layoutGraph)`: the phases with the intermediate
/// processors before them (in the processors' enumeration order).
fn assemble_algorithm(g: &ElkGraph, layout_graph: ElkIndex) -> Vec<Step> {
    let props = &g.nodes[layout_graph as usize].props;
    // getPhaseIndependentLayoutProcessorConfiguration(layoutGraph)
    let mut before_p1 = vec![IntermediateProcessorStrategy::MinSizePreProcessor];
    let before_p2 = vec![IntermediateProcessorStrategy::MinSizePostProcessor];
    if props.get::<OrderBySize>() {
        before_p1.push(IntermediateProcessorStrategy::NodeSizeReorderer);
    }
    if props.get::<Interactive>() {
        before_p1.push(IntermediateProcessorStrategy::InteractiveNodeReorderer);
    }
    before_p1.sort();

    let mut algorithm: Vec<Step> = before_p1.into_iter().map(Step::Processor).collect();
    algorithm.push(Step::WidthApproximation(
        props.get::<WidthApproximationStrategyProp>(),
    ));
    algorithm.extend(before_p2.into_iter().map(Step::Processor));
    algorithm.push(Step::Packing(props.get::<PackingStrategyProp>()));
    algorithm.push(Step::WhiteSpaceElimination(
        props.get::<WhiteSpaceEliminationStrategyProp>(),
    ));
    algorithm
}
