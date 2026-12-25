//! The layout processors of ELK Layered, by their Java class names.

use super::graph::{Arena, GraphId};
use super::intermediate::graph_transformer;
use super::*;

/// A layout processor (`ILayoutProcessor<LGraph>`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Processor {
    CompoundGraphPreprocessor,
    CompoundGraphPostprocessor,
    GraphTransformer(graph_transformer::Mode),
    EdgeAndLayerConstraintEdgeReverser,
    DepthFirstCycleBreaker,
    LayerConstraintPreprocessor,
    NetworkSimplexLayerer,
    LayerConstraintPostprocessor,
    HierarchicalPortConstraintProcessor,
    LongEdgeSplitter,
    PortSideProcessor,
    InvertedPortProcessor,
    PortListSorter,
    SortByInputModelProcessor,
    LayerSweepCrossingMinimizer,
    InLayerConstraintProcessor,
    LabelAndNodeSizeProcessor,
    InnermostNodeMarginCalculator,
    HierarchicalPortDummySizeProcessor,
    BKNodePlacer,
    LayerSizeAndGraphHeightCalculator,
    HierarchicalPortPositionProcessor,
    OrthogonalEdgeRouter,
    HierarchicalPortOrthogonalEdgeRouter,
    LongEdgeJoiner,
    EndLabelSorter,
    ReversedEdgeRestorer,
    HierarchicalNodeResizingProcessor,
    LabelDummyInserter,
    LabelDummySwitcher,
    LabelSideSelector,
    LabelDummyRemover,
    EndLabelPreprocessor,
    EndLabelPostprocessor,
    SelfLoopPreProcessor,
    SelfLoopPortRestorer,
    SelfLoopRouter,
    SelfLoopPostProcessor,
    /// `LayerSweepCrossingMinimizer(ONE_SIDED_GREEDY_SWITCH)`.
    OneSidedGreedySwitch,
    /// `LayerSweepCrossingMinimizer(TWO_SIDED_GREEDY_SWITCH)`.
    TwoSidedGreedySwitch,
}

impl Processor {
    /// The processor with this Java simple class name; `GraphTransformer`
    /// takes its mode in parentheses, as the step oracle writes it.
    #[cfg(test)]
    pub fn from_name(name: &str) -> Option<Processor> {
        Some(match name {
            "GraphTransformer(TO_INTERNAL_LTR)" => {
                Processor::GraphTransformer(graph_transformer::Mode::ToInternalLtr)
            }
            "GraphTransformer(TO_INPUT_DIRECTION)" => {
                Processor::GraphTransformer(graph_transformer::Mode::ToInputDirection)
            }
            "CompoundGraphPreprocessor" => Processor::CompoundGraphPreprocessor,
            "CompoundGraphPostprocessor" => Processor::CompoundGraphPostprocessor,
            "EdgeAndLayerConstraintEdgeReverser" => Processor::EdgeAndLayerConstraintEdgeReverser,
            "DepthFirstCycleBreaker" => Processor::DepthFirstCycleBreaker,
            "LayerConstraintPreprocessor" => Processor::LayerConstraintPreprocessor,
            "NetworkSimplexLayerer" => Processor::NetworkSimplexLayerer,
            "LayerConstraintPostprocessor" => Processor::LayerConstraintPostprocessor,
            "HierarchicalPortConstraintProcessor" => Processor::HierarchicalPortConstraintProcessor,
            "LongEdgeSplitter" => Processor::LongEdgeSplitter,
            "PortSideProcessor" => Processor::PortSideProcessor,
            "InvertedPortProcessor" => Processor::InvertedPortProcessor,
            "PortListSorter" => Processor::PortListSorter,
            "SortByInputModelProcessor" => Processor::SortByInputModelProcessor,
            "LayerSweepCrossingMinimizer" => Processor::LayerSweepCrossingMinimizer,
            "InLayerConstraintProcessor" => Processor::InLayerConstraintProcessor,
            "LabelAndNodeSizeProcessor" => Processor::LabelAndNodeSizeProcessor,
            "InnermostNodeMarginCalculator" => Processor::InnermostNodeMarginCalculator,
            "HierarchicalPortDummySizeProcessor" => Processor::HierarchicalPortDummySizeProcessor,
            "BKNodePlacer" => Processor::BKNodePlacer,
            "LayerSizeAndGraphHeightCalculator" => Processor::LayerSizeAndGraphHeightCalculator,
            "HierarchicalPortPositionProcessor" => Processor::HierarchicalPortPositionProcessor,
            "OrthogonalEdgeRouter" => Processor::OrthogonalEdgeRouter,
            "HierarchicalPortOrthogonalEdgeRouter" => {
                Processor::HierarchicalPortOrthogonalEdgeRouter
            }
            "LongEdgeJoiner" => Processor::LongEdgeJoiner,
            "EndLabelSorter" => Processor::EndLabelSorter,
            "ReversedEdgeRestorer" => Processor::ReversedEdgeRestorer,
            "HierarchicalNodeResizingProcessor" => Processor::HierarchicalNodeResizingProcessor,
            "LabelDummyInserter" => Processor::LabelDummyInserter,
            "LabelDummySwitcher" => Processor::LabelDummySwitcher,
            "LabelSideSelector" => Processor::LabelSideSelector,
            "LabelDummyRemover" => Processor::LabelDummyRemover,
            "EndLabelPreprocessor" => Processor::EndLabelPreprocessor,
            "EndLabelPostprocessor" => Processor::EndLabelPostprocessor,
            "SelfLoopPreProcessor" => Processor::SelfLoopPreProcessor,
            "SelfLoopPortRestorer" => Processor::SelfLoopPortRestorer,
            "SelfLoopRouter" => Processor::SelfLoopRouter,
            "SelfLoopPostProcessor" => Processor::SelfLoopPostProcessor,
            "LayerSweepCrossingMinimizer(ONE_SIDED_GREEDY_SWITCH)" => {
                Processor::OneSidedGreedySwitch
            }
            "LayerSweepCrossingMinimizer(TWO_SIDED_GREEDY_SWITCH)" => {
                Processor::TwoSidedGreedySwitch
            }
            _ => return None,
        })
    }

    /// `ILayoutProcessor.process(graph, monitor)`. Hierarchy-aware processors
    /// get the root graph.
    pub fn run(self, a: &mut Arena, g: GraphId) {
        match self {
            Processor::GraphTransformer(mode) => {
                intermediate::graph_transformer::process(a, g, mode)
            }
            Processor::CompoundGraphPreprocessor => {
                compound::compound_graph_preprocessor::process(a, g)
            }
            Processor::CompoundGraphPostprocessor => {
                compound::compound_graph_postprocessor::process(a, g)
            }
            Processor::EdgeAndLayerConstraintEdgeReverser => {
                intermediate::edge_and_layer_constraint_edge_reverser::process(a, g)
            }
            Processor::DepthFirstCycleBreaker => p1cycles::depth_first_cycle_breaker::process(a, g),
            Processor::LayerConstraintPreprocessor => {
                intermediate::layer_constraint_preprocessor::process(a, g)
            }
            Processor::NetworkSimplexLayerer => p2layers::network_simplex_layerer::process(a, g),
            Processor::LayerConstraintPostprocessor => {
                intermediate::layer_constraint_postprocessor::process(a, g)
            }
            Processor::HierarchicalPortConstraintProcessor => {
                intermediate::hierarchical_port_constraint_processor::process(a, g)
            }
            Processor::LongEdgeSplitter => intermediate::long_edge_splitter::process(a, g),
            Processor::PortSideProcessor => intermediate::port_side_processor::process(a, g),
            Processor::InvertedPortProcessor => {
                intermediate::inverted_port_processor::process(a, g)
            }
            Processor::PortListSorter => intermediate::port_list_sorter::process(a, g),
            Processor::SortByInputModelProcessor => {
                intermediate::sort_by_input_model_processor::process(a, g)
            }
            Processor::LayerSweepCrossingMinimizer => {
                p3order::layer_sweep_crossing_minimizer::process(a, g)
            }
            Processor::InLayerConstraintProcessor => {
                intermediate::in_layer_constraint_processor::process(a, g)
            }
            Processor::LabelAndNodeSizeProcessor => {
                intermediate::label_and_node_size_processor::process(a, g)
            }
            Processor::InnermostNodeMarginCalculator => {
                intermediate::innermost_node_margin_calculator::process(a, g)
            }
            Processor::HierarchicalPortDummySizeProcessor => {
                intermediate::hierarchical_port_dummy_size_processor::process(a, g)
            }
            Processor::BKNodePlacer => p4nodes::bk_node_placer::process(a, g),
            Processor::LayerSizeAndGraphHeightCalculator => {
                intermediate::layer_size_and_graph_height_calculator::process(a, g)
            }
            Processor::HierarchicalPortPositionProcessor => {
                intermediate::hierarchical_port_position_processor::process(a, g)
            }
            Processor::OrthogonalEdgeRouter => p5edges::orthogonal_edge_router::process(a, g),
            Processor::HierarchicalPortOrthogonalEdgeRouter => {
                intermediate::hierarchical_port_orthogonal_edge_router::process(a, g)
            }
            Processor::LongEdgeJoiner => intermediate::long_edge_joiner::process(a, g),
            Processor::EndLabelSorter => intermediate::end_label_sorter::process(a, g),
            Processor::ReversedEdgeRestorer => intermediate::reversed_edge_restorer::process(a, g),
            Processor::HierarchicalNodeResizingProcessor => {
                intermediate::hierarchical_node_resizing_processor::process(a, g)
            }
            Processor::LabelDummyInserter => intermediate::label_dummy_inserter::process(a, g),
            Processor::LabelDummySwitcher => intermediate::label_dummy_switcher::process(a, g),
            Processor::LabelSideSelector => intermediate::label_side_selector::process(a, g),
            Processor::LabelDummyRemover => intermediate::label_dummy_remover::process(a, g),
            Processor::EndLabelPreprocessor => intermediate::end_label_preprocessor::process(a, g),
            Processor::EndLabelPostprocessor => {
                intermediate::end_label_postprocessor::process(a, g)
            }
            Processor::SelfLoopPreProcessor => intermediate::self_loop_pre_processor::process(a, g),
            Processor::SelfLoopPortRestorer => intermediate::self_loop_port_restorer::process(a, g),
            Processor::SelfLoopRouter => intermediate::self_loop_router::process(a, g),
            Processor::SelfLoopPostProcessor => {
                intermediate::self_loop_post_processor::process(a, g)
            }
            Processor::OneSidedGreedySwitch => {
                p3order::layer_sweep_crossing_minimizer::process_with_type(
                    a,
                    g,
                    p3order::layer_sweep_crossing_minimizer::CrossMinType::OneSidedGreedySwitch,
                )
            }
            Processor::TwoSidedGreedySwitch => {
                p3order::layer_sweep_crossing_minimizer::process_with_type(
                    a,
                    g,
                    p3order::layer_sweep_crossing_minimizer::CrossMinType::TwoSidedGreedySwitch,
                )
            }
        }
    }
}
