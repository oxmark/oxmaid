//! `GraphConfigurator`: sets graph properties and assembles the list of
//! processors that lay out a graph (with `AlgorithmAssembler`,
//! `LayoutProcessorConfiguration` and the phases'
//! `getLayoutProcessorConfiguration`).

use super::graph::{Arena, GraphId, NodeId};
use super::intermediate::graph_transformer::Mode;
use super::options::*;
use super::processors::Processor;
use super::props::*;
use super::util;
use crate::elk::random::JavaRandom;

/// `IntermediateProcessorStrategy`, in ordinal order (the order in which
/// processors of one slot run). It keeps the ones the port never adds, for
/// their ordinals.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum IntermediateProcessorStrategy {
    DirectionPreprocessor,
    CommentPreprocessor,
    EdgeAndLayerConstraintEdgeReverser,
    InteractiveExternalPortPositioner,
    PartitionPreprocessor,
    LabelDummyInserter,
    SelfLoopPreprocessor,
    LayerConstraintPreprocessor,
    PartitionMidprocessor,
    HighDegreeNodeLayerProcessor,
    NodePromotion,
    LayerConstraintPostprocessor,
    PartitionPostprocessor,
    HierarchicalPortConstraintProcessor,
    SemiInteractiveCrossminProcessor,
    BreakingPointInserter,
    LongEdgeSplitter,
    PortSideProcessor,
    InvertedPortProcessor,
    PortListSorter,
    SortByInputOrderOfModel,
    NorthSouthPortPreprocessor,
    BreakingPointProcessor,
    OneSidedGreedySwitch,
    TwoSidedGreedySwitch,
    SelfLoopPortRestorer,
    AlternatingLayerUnzipper,
    SingleEdgeGraphWrapper,
    InLayerConstraintProcessor,
    EndNodePortLabelManagementProcessor,
    LabelAndNodeSizeProcessor,
    InnermostNodeMarginCalculator,
    SelfLoopRouter,
    CommentNodeMarginCalculator,
    EndLabelPreprocessor,
    LabelDummySwitcher,
    CenterLabelManagementProcessor,
    LabelSideSelector,
    HyperedgeDummyMerger,
    HierarchicalPortDummySizeProcessor,
    NodePlacementRepeater,
    LayerSizeAndGraphHeightCalculator,
    HierarchicalPortPositionProcessor,
    ConstraintsPostprocessor,
    CommentPostprocessor,
    HypernodeProcessor,
    HierarchicalPortOrthogonalEdgeRouter,
    LongEdgeJoiner,
    SelfLoopPostprocessor,
    BreakingPointRemover,
    NorthSouthPortPostprocessor,
    HorizontalCompactor,
    LabelDummyRemover,
    FinalSplineBendpointsCalculator,
    EndLabelSorter,
    ReversedEdgeRestorer,
    EndLabelPostprocessor,
    HierarchicalNodeResizer,
    DirectionPostprocessor,
}

/// One entry of a graph's processor list (`InternalProperties.PROCESSORS`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LayoutProcessor {
    /// A processor of [`Processor`].
    Run(Processor),
    /// `LayerSweepCrossingMinimizer` as a greedy switch
    /// (`CrossMinType.ONE_SIDED_GREEDY_SWITCH` or `TWO_SIDED_GREEDY_SWITCH`).
    GreedySwitch { one_sided: bool },
    /// A processor this port does not have, by Java class name.
    Unsupported(&'static str),
}

impl LayoutProcessor {
    /// The Java simple class name, as the step oracle writes it.
    #[cfg(test)]
    pub(crate) fn java_name(self) -> String {
        match self {
            LayoutProcessor::Run(Processor::GraphTransformer(Mode::ToInternalLtr)) => {
                "GraphTransformer(TO_INTERNAL_LTR)".to_string()
            }
            LayoutProcessor::Run(Processor::GraphTransformer(Mode::ToInputDirection)) => {
                "GraphTransformer(TO_INPUT_DIRECTION)".to_string()
            }
            LayoutProcessor::Run(p) => format!("{p:?}"),
            LayoutProcessor::GreedySwitch { .. } => "LayerSweepCrossingMinimizer".to_string(),
            LayoutProcessor::Unsupported(name) => name.to_string(),
        }
    }

    /// Implements `IHierarchyAwareLayoutProcessor`.
    pub(crate) fn is_hierarchy_aware(self) -> bool {
        matches!(
            self,
            LayoutProcessor::Run(Processor::LayerSweepCrossingMinimizer)
                | LayoutProcessor::GreedySwitch { .. }
        )
    }

    /// `processor.process(graph)`.
    pub(crate) fn run(self, a: &mut Arena, g: GraphId) {
        match self {
            LayoutProcessor::Run(p) => p.run(a, g),
            LayoutProcessor::GreedySwitch { one_sided: true } => {
                Processor::OneSidedGreedySwitch.run(a, g)
            }
            LayoutProcessor::GreedySwitch { one_sided: false } => {
                Processor::TwoSidedGreedySwitch.run(a, g)
            }
            LayoutProcessor::Unsupported(name) => panic!("unsupported layout processor {name}"),
        }
    }
}

impl IntermediateProcessorStrategy {
    /// `IntermediateProcessorStrategy.create()`.
    pub(crate) fn create(self) -> LayoutProcessor {
        use IntermediateProcessorStrategy as S;
        use LayoutProcessor::{Run, Unsupported};
        match self {
            S::DirectionPreprocessor => Run(Processor::GraphTransformer(Mode::ToInputDirection)),
            S::CommentPreprocessor => Unsupported("CommentPreprocessor"),
            S::EdgeAndLayerConstraintEdgeReverser => {
                Run(Processor::EdgeAndLayerConstraintEdgeReverser)
            }
            S::InteractiveExternalPortPositioner => {
                Unsupported("InteractiveExternalPortPositioner")
            }
            S::PartitionPreprocessor => Unsupported("PartitionPreprocessor"),
            S::LabelDummyInserter => Run(Processor::LabelDummyInserter),
            S::SelfLoopPreprocessor => Run(Processor::SelfLoopPreProcessor),
            S::LayerConstraintPreprocessor => Run(Processor::LayerConstraintPreprocessor),
            S::PartitionMidprocessor => Unsupported("PartitionMidprocessor"),
            S::HighDegreeNodeLayerProcessor => Unsupported("HighDegreeNodeLayeringProcessor"),
            S::NodePromotion => Unsupported("NodePromotion"),
            S::LayerConstraintPostprocessor => Run(Processor::LayerConstraintPostprocessor),
            S::PartitionPostprocessor => Unsupported("PartitionPostprocessor"),
            S::HierarchicalPortConstraintProcessor => {
                Run(Processor::HierarchicalPortConstraintProcessor)
            }
            S::SemiInteractiveCrossminProcessor => Unsupported("SemiInteractiveCrossMinProcessor"),
            S::BreakingPointInserter => Unsupported("BreakingPointInserter"),
            S::LongEdgeSplitter => Run(Processor::LongEdgeSplitter),
            S::PortSideProcessor => Run(Processor::PortSideProcessor),
            S::InvertedPortProcessor => Run(Processor::InvertedPortProcessor),
            S::PortListSorter => Run(Processor::PortListSorter),
            S::SortByInputOrderOfModel => Run(Processor::SortByInputModelProcessor),
            S::NorthSouthPortPreprocessor => Unsupported("NorthSouthPortPreprocessor"),
            S::BreakingPointProcessor => Unsupported("BreakingPointProcessor"),
            S::OneSidedGreedySwitch => LayoutProcessor::GreedySwitch { one_sided: true },
            S::TwoSidedGreedySwitch => LayoutProcessor::GreedySwitch { one_sided: false },
            S::SelfLoopPortRestorer => Run(Processor::SelfLoopPortRestorer),
            S::AlternatingLayerUnzipper => Unsupported("AlternatingLayerUnzipper"),
            S::SingleEdgeGraphWrapper => Unsupported("SingleEdgeGraphWrapper"),
            S::InLayerConstraintProcessor => Run(Processor::InLayerConstraintProcessor),
            S::EndNodePortLabelManagementProcessor => Unsupported("LabelManagementProcessor"),
            S::LabelAndNodeSizeProcessor => Run(Processor::LabelAndNodeSizeProcessor),
            S::InnermostNodeMarginCalculator => Run(Processor::InnermostNodeMarginCalculator),
            S::SelfLoopRouter => Run(Processor::SelfLoopRouter),
            S::CommentNodeMarginCalculator => Unsupported("CommentNodeMarginCalculator"),
            S::EndLabelPreprocessor => Run(Processor::EndLabelPreprocessor),
            S::LabelDummySwitcher => Run(Processor::LabelDummySwitcher),
            S::CenterLabelManagementProcessor => Unsupported("LabelManagementProcessor"),
            S::LabelSideSelector => Run(Processor::LabelSideSelector),
            S::HyperedgeDummyMerger => Unsupported("HyperedgeDummyMerger"),
            S::HierarchicalPortDummySizeProcessor => {
                Run(Processor::HierarchicalPortDummySizeProcessor)
            }
            S::NodePlacementRepeater => Unsupported("NodePlacementRepeater"),
            S::LayerSizeAndGraphHeightCalculator => {
                Run(Processor::LayerSizeAndGraphHeightCalculator)
            }
            S::HierarchicalPortPositionProcessor => {
                Run(Processor::HierarchicalPortPositionProcessor)
            }
            S::ConstraintsPostprocessor => Unsupported("ConstraintsPostprocessor"),
            S::CommentPostprocessor => Unsupported("CommentPostprocessor"),
            S::HypernodeProcessor => Unsupported("HypernodesProcessor"),
            S::HierarchicalPortOrthogonalEdgeRouter => {
                Run(Processor::HierarchicalPortOrthogonalEdgeRouter)
            }
            S::LongEdgeJoiner => Run(Processor::LongEdgeJoiner),
            S::SelfLoopPostprocessor => Run(Processor::SelfLoopPostProcessor),
            S::BreakingPointRemover => Unsupported("BreakingPointRemover"),
            S::NorthSouthPortPostprocessor => Unsupported("NorthSouthPortPostprocessor"),
            S::HorizontalCompactor => Unsupported("HorizontalGraphCompactor"),
            S::LabelDummyRemover => Run(Processor::LabelDummyRemover),
            S::FinalSplineBendpointsCalculator => Unsupported("FinalSplineBendpointsCalculator"),
            S::EndLabelSorter => Run(Processor::EndLabelSorter),
            S::ReversedEdgeRestorer => Run(Processor::ReversedEdgeRestorer),
            S::EndLabelPostprocessor => Run(Processor::EndLabelPostprocessor),
            S::HierarchicalNodeResizer => Run(Processor::HierarchicalNodeResizingProcessor),
            S::DirectionPostprocessor => Run(Processor::GraphTransformer(Mode::ToInternalLtr)),
        }
    }
}

/// `LayeredPhases`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LayeredPhases {
    P1CycleBreaking,
    P2Layering,
    P3NodeOrdering,
    P4NodePlacement,
    P5EdgeRouting,
}

/// The number of phases.
const PHASES: usize = 5;

/// `LayoutProcessorConfiguration<LayeredPhases, LGraph>`: per slot (before
/// each phase, then after the last one) a set of processors.
#[derive(Clone, Debug, Default)]
pub(crate) struct LayoutProcessorConfiguration {
    slots: [Vec<IntermediateProcessorStrategy>; PHASES + 1],
}

impl LayoutProcessorConfiguration {
    fn add(&mut self, slot: usize, s: IntermediateProcessorStrategy) -> &mut Self {
        if !self.slots[slot].contains(&s) {
            self.slots[slot].push(s);
        }
        self
    }

    /// `addBefore(phase, processor)`.
    pub(crate) fn add_before(
        &mut self,
        phase: LayeredPhases,
        s: IntermediateProcessorStrategy,
    ) -> &mut Self {
        self.add(phase as usize, s)
    }

    /// `addAfter(phase, processor)`.
    pub(crate) fn add_after(
        &mut self,
        phase: LayeredPhases,
        s: IntermediateProcessorStrategy,
    ) -> &mut Self {
        self.add(phase as usize + 1, s)
    }

    /// `addAll(configuration)`.
    pub(crate) fn add_all(&mut self, other: &LayoutProcessorConfiguration) -> &mut Self {
        for (slot, set) in other.slots.iter().enumerate() {
            for &s in set {
                self.add(slot, s);
            }
        }
        self
    }

    /// The processors of a slot, sorted by `EnumBasedFactoryComparator`.
    fn sorted_slot(&self, slot: usize) -> Vec<IntermediateProcessorStrategy> {
        let mut v = self.slots[slot].clone();
        v.sort();
        v
    }
}

use IntermediateProcessorStrategy as S;
use LayeredPhases as P;

/// The phase implementation of each phase, with its processor configuration
/// (`ILayoutPhase.getLayoutProcessorConfiguration`).
fn phase_implementations(
    a: &Arena,
    g: GraphId,
) -> Vec<(LayoutProcessor, LayoutProcessorConfiguration)> {
    let props = &a[g].props;
    let graph_properties = props.get::<GraphPropertiesProp>();
    let mut phases = Vec::new();

    // P1: cycle breaking.
    let mut c = LayoutProcessorConfiguration::default();
    let p1 = match props.get::<CycleBreakingStrategyProp>() {
        CycleBreakingStrategy::DepthFirst => {
            c.add_after(P::P5EdgeRouting, S::ReversedEdgeRestorer);
            LayoutProcessor::Run(Processor::DepthFirstCycleBreaker)
        }
        other => panic!("unsupported cycle breaking strategy {}", other.name()),
    };
    phases.push((p1, c));

    // P2: layering.
    let mut c = LayoutProcessorConfiguration::default();
    let p2 = match props.get::<LayeringStrategyProp>() {
        LayeringStrategy::NetworkSimplex => {
            c.add_before(P::P1CycleBreaking, S::EdgeAndLayerConstraintEdgeReverser)
                .add_before(P::P2Layering, S::LayerConstraintPreprocessor)
                .add_before(P::P3NodeOrdering, S::LayerConstraintPostprocessor);
            LayoutProcessor::Run(Processor::NetworkSimplexLayerer)
        }
        other => panic!("unsupported layering strategy {}", other.name()),
    };
    phases.push((p2, c));

    // P3: crossing minimization.
    let mut c = LayoutProcessorConfiguration::default();
    let p3 = match props.get::<CrossingMinimizationStrategyProp>() {
        CrossingMinimizationStrategy::LayerSweep => {
            c.add_before(P::P3NodeOrdering, S::LongEdgeSplitter)
                .add_before(P::P4NodePlacement, S::InLayerConstraintProcessor)
                .add_after(P::P5EdgeRouting, S::LongEdgeJoiner);
            c.add_before(P::P3NodeOrdering, S::PortListSorter);
            LayoutProcessor::Run(Processor::LayerSweepCrossingMinimizer)
        }
        other => panic!(
            "unsupported crossing minimization strategy {}",
            other.name()
        ),
    };
    phases.push((p3, c));

    // P4: node placement.
    let mut c = LayoutProcessorConfiguration::default();
    let p4 = match props.get::<NodePlacementStrategyProp>() {
        NodePlacementStrategy::BrandesKoepf => {
            if graph_properties.contains(GraphProperties::ExternalPorts) {
                c.add_before(P::P5EdgeRouting, S::HierarchicalPortPositionProcessor);
            }
            LayoutProcessor::Run(Processor::BKNodePlacer)
        }
        other => panic!("unsupported node placement strategy {}", other.name()),
    };
    phases.push((p4, c));

    // P5: edge routing (`EdgeRouterFactory`).
    let p5 = match props.get::<EdgeRoutingProp>() {
        EdgeRouting::Polyline => panic!("unsupported edge routing POLYLINE"),
        EdgeRouting::Splines => panic!("unsupported edge routing SPLINES"),
        _ => LayoutProcessor::Run(Processor::OrthogonalEdgeRouter),
    };
    phases.push((p5, orthogonal_edge_router_configuration(a, g)));
    phases
}

/// `OrthogonalEdgeRouter.getLayoutProcessorConfiguration`.
fn orthogonal_edge_router_configuration(a: &Arena, g: GraphId) -> LayoutProcessorConfiguration {
    let graph_properties = a[g].props.get::<GraphPropertiesProp>();
    let mut c = LayoutProcessorConfiguration::default();
    let inverted_ports = |c: &mut LayoutProcessorConfiguration| {
        c.add_before(P::P3NodeOrdering, S::InvertedPortProcessor);
    };
    if graph_properties.contains(GraphProperties::Hyperedges) {
        c.add_before(P::P4NodePlacement, S::HyperedgeDummyMerger);
        inverted_ports(&mut c);
    }
    if graph_properties.contains(GraphProperties::NonFreePorts) || a[g].props.get::<FeedbackEdges>()
    {
        inverted_ports(&mut c);
        if graph_properties.contains(GraphProperties::NorthSouthPorts) {
            c.add_before(P::P3NodeOrdering, S::NorthSouthPortPreprocessor)
                .add_after(P::P5EdgeRouting, S::NorthSouthPortPostprocessor);
        }
    }
    if graph_properties.contains(GraphProperties::ExternalPorts) {
        c.add_before(P::P3NodeOrdering, S::HierarchicalPortConstraintProcessor)
            .add_before(P::P4NodePlacement, S::HierarchicalPortDummySizeProcessor)
            .add_after(P::P5EdgeRouting, S::HierarchicalPortOrthogonalEdgeRouter);
    }
    if graph_properties.contains(GraphProperties::SelfLoops) {
        c.add_before(P::P1CycleBreaking, S::SelfLoopPreprocessor)
            .add_after(P::P5EdgeRouting, S::SelfLoopPostprocessor)
            .add_before(P::P4NodePlacement, S::SelfLoopPortRestorer)
            .add_before(P::P4NodePlacement, S::SelfLoopRouter);
    }
    if graph_properties.contains(GraphProperties::Hypernodes) {
        c.add_after(P::P5EdgeRouting, S::HypernodeProcessor);
    }
    if graph_properties.contains(GraphProperties::CenterLabels) {
        c.add_before(P::P2Layering, S::LabelDummyInserter)
            .add_before(P::P4NodePlacement, S::LabelDummySwitcher)
            .add_before(P::P4NodePlacement, S::LabelSideSelector)
            .add_after(P::P5EdgeRouting, S::LabelDummyRemover);
    }
    if graph_properties.contains(GraphProperties::EndLabels) {
        c.add_before(P::P4NodePlacement, S::LabelSideSelector)
            .add_before(P::P4NodePlacement, S::EndLabelPreprocessor)
            .add_after(P::P5EdgeRouting, S::EndLabelPostprocessor);
    }
    c
}

/// `GraphConfigurator.MIN_EDGE_SPACING`.
const MIN_EDGE_SPACING: f64 = 2.0;

/// `configureGraphProperties(lgraph)`.
fn configure_graph_properties(a: &mut Arena, g: GraphId) {
    let edge_spacing = a[g].props.get::<SpacingEdgeEdge>();
    if edge_spacing < MIN_EDGE_SPACING {
        a[g].props.set::<SpacingEdgeEdge>(MIN_EDGE_SPACING);
    }
    let direction = a[g].props.get::<DirectionProp>();
    if direction == Direction::Undefined {
        let d = util::get_direction(a, g);
        a[g].props.set::<DirectionProp>(d);
    }
    let random_seed = a[g].props.get::<RandomSeed>();
    // `new Random()` (seed 0) is not reproducible; this port seeds it with 0.
    a[g].props
        .set::<Random>(Some(JavaRandom::new(random_seed as i64)));
    if !a[g].props.has::<NodePlacementFavorStraightEdges>() {
        let orthogonal = a[g].props.get::<EdgeRoutingProp>() == EdgeRouting::Orthogonal;
        a[g].props
            .set::<NodePlacementFavorStraightEdges>(orthogonal);
    }
    copy_port_contraints(a, g);
    // `InternalProperties.SPACINGS` holds a Java-only helper object.
}

/// `copyPortContraints(lgraph)`.
fn copy_port_contraints(a: &mut Arena, g: GraphId) {
    for n in a[g].layerless.clone() {
        copy_port_constraints(a, n);
    }
    for n in a.layered_nodes(g) {
        copy_port_constraints(a, n);
    }
}

/// `copyPortConstraints(node)`.
fn copy_port_constraints(a: &mut Arena, n: NodeId) {
    let original = a[n].props.get::<PortConstraintsProp>();
    a[n].props.set::<OriginalPortConstraints>(Some(original));
    if let Some(nested) = a[n].nested {
        copy_port_contraints(a, nested);
    }
}

/// `prepareGraphForLayout(lgraph)`: configures the graph and returns its
/// processors (`InternalProperties.PROCESSORS`).
pub(crate) fn prepare_graph_for_layout(a: &mut Arena, g: GraphId) -> Vec<LayoutProcessor> {
    configure_graph_properties(a, g);
    let phases = phase_implementations(a, g);
    let mut configuration = LayoutProcessorConfiguration::default();
    for (_, c) in &phases {
        configuration.add_all(c);
    }
    configuration.add_all(&phase_independent_configuration(a, g));
    let mut algorithm = Vec::new();
    for (i, (phase, _)) in phases.iter().enumerate() {
        algorithm.extend(configuration.sorted_slot(i).into_iter().map(S::create));
        algorithm.push(*phase);
    }
    algorithm.extend(configuration.sorted_slot(PHASES).into_iter().map(S::create));
    algorithm
}

/// `getPhaseIndependentLayoutProcessorConfiguration(lgraph)`.
fn phase_independent_configuration(a: &mut Arena, g: GraphId) -> LayoutProcessorConfiguration {
    let graph_properties = a[g].props.get::<GraphPropertiesProp>();
    let mut c = LayoutProcessorConfiguration::default();
    // BASELINE_PROCESSING_CONFIGURATION
    c.add_before(P::P4NodePlacement, S::InnermostNodeMarginCalculator)
        .add_before(P::P4NodePlacement, S::LabelAndNodeSizeProcessor)
        .add_before(P::P5EdgeRouting, S::LayerSizeAndGraphHeightCalculator)
        .add_after(P::P5EdgeRouting, S::EndLabelSorter);
    let props = &a[g].props;
    if props.get::<HierarchyHandlingProp>() == HierarchyHandling::IncludeChildren {
        c.add_after(P::P5EdgeRouting, S::HierarchicalNodeResizer);
    }
    if props.get::<FeedbackEdges>() {
        c.add_before(P::P1CycleBreaking, S::PortSideProcessor);
    } else {
        c.add_before(P::P3NodeOrdering, S::PortSideProcessor);
    }
    // LABEL_MANAGER is never set: no LABEL_MANAGEMENT_ADDITIONS.
    if props.get::<InteractiveLayout>() || props.get::<GeneratePositionAndLayerIds>() {
        c.add_after(P::P5EdgeRouting, S::ConstraintsPostprocessor);
    }
    match props.get::<DirectionProp>() {
        Direction::Left | Direction::Down | Direction::Up => {
            c.add_before(P::P1CycleBreaking, S::DirectionPreprocessor)
                .add_after(P::P5EdgeRouting, S::DirectionPostprocessor);
        }
        _ => {}
    }
    if graph_properties.contains(GraphProperties::Comments) {
        c.add_before(P::P1CycleBreaking, S::CommentPreprocessor)
            .add_before(P::P4NodePlacement, S::CommentNodeMarginCalculator)
            .add_after(P::P5EdgeRouting, S::CommentPostprocessor);
    }
    if props.get::<LayeringNodePromotionStrategy>() != NodePromotionStrategy::None {
        c.add_before(P::P3NodeOrdering, S::NodePromotion);
    }
    if graph_properties.contains(GraphProperties::Partitions) {
        c.add_before(P::P1CycleBreaking, S::PartitionPreprocessor);
        c.add_before(P::P2Layering, S::PartitionMidprocessor);
        c.add_before(P::P3NodeOrdering, S::PartitionPostprocessor);
    }
    if props.get::<CompactionPostCompactionStrategy>() != GraphCompactionStrategy::None
        && props.get::<EdgeRoutingProp>() != EdgeRouting::Polyline
    {
        c.add_after(P::P5EdgeRouting, S::HorizontalCompactor);
    }
    if props.get::<HighDegreeNodesTreatment>() {
        c.add_before(P::P3NodeOrdering, S::HighDegreeNodeLayerProcessor);
    }
    if props.get::<CrossingMinimizationSemiInteractive>() {
        c.add_before(P::P3NodeOrdering, S::SemiInteractiveCrossminProcessor);
    }
    if activate_greedy_switch_for(a, g) {
        let props = &a[g].props;
        let greedy_switch_type = if is_hierarchical_layout(a, g) {
            props.get::<CrossingMinimizationGreedySwitchHierarchicalType>()
        } else {
            props.get::<CrossingMinimizationGreedySwitchType>()
        };
        let internal = if greedy_switch_type == GreedySwitchType::OneSided {
            S::OneSidedGreedySwitch
        } else {
            S::TwoSidedGreedySwitch
        };
        c.add_before(P::P4NodePlacement, internal);
    }
    let props = &a[g].props;
    if props.get::<LayerUnzippingStrategyProp>() == LayerUnzippingStrategy::Alternating {
        c.add_before(P::P4NodePlacement, S::AlternatingLayerUnzipper);
    }
    match props.get::<WrappingStrategyProp>() {
        WrappingStrategy::SingleEdge => {
            c.add_before(P::P4NodePlacement, S::SingleEdgeGraphWrapper);
        }
        WrappingStrategy::MultiEdge => {
            c.add_before(P::P3NodeOrdering, S::BreakingPointInserter)
                .add_before(P::P4NodePlacement, S::BreakingPointProcessor)
                .add_after(P::P5EdgeRouting, S::BreakingPointRemover);
        }
        WrappingStrategy::Off => {}
    }
    if props.get::<ConsiderModelOrderStrategy>() != OrderingStrategy::None {
        c.add_before(P::P3NodeOrdering, S::SortByInputOrderOfModel);
    }
    // `NodeFlexibility.getNodeFlexibility(n)` is never null (the graph's
    // default applies), so any node will do.
    if !a[g].layerless.is_empty()
        && props.has::<NodePlacementNetworkSimplexNodeFlexibilityRecomputeNodePlacement>()
    {
        c.add_after(P::P4NodePlacement, S::NodePlacementRepeater);
    }
    c
}

/// `activateGreedySwitchFor(lgraph)`.
pub(crate) fn activate_greedy_switch_for(a: &Arena, g: GraphId) -> bool {
    let props = &a[g].props;
    if is_hierarchical_layout(a, g) {
        return a[g].parent.is_none()
            && props.get::<CrossingMinimizationGreedySwitchHierarchicalType>()
                != GreedySwitchType::Off;
    }
    let greedy_switch_type = props.get::<CrossingMinimizationGreedySwitchType>();
    // CrossingMinimizationStrategy.INTERACTIVE is not ported.
    let interactive_cross_min = props.get::<CrossingMinimizationSemiInteractive>();
    let activation_threshold = props.get::<CrossingMinimizationGreedySwitchActivationThreshold>();
    let graph_size = a[g].layerless.len() as i32;
    !interactive_cross_min
        && greedy_switch_type != GreedySwitchType::Off
        && (activation_threshold == 0 || activation_threshold > graph_size)
}

/// `isHierarchicalLayout(lgraph)`.
fn is_hierarchical_layout(a: &Arena, g: GraphId) -> bool {
    a[g].props.get::<HierarchyHandlingProp>() == HierarchyHandling::IncludeChildren
}
