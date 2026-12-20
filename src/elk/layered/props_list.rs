// Generated from ELK 0.12.2 by reflecting over InternalProperties, LayeredOptions and
// CoreOptions (in that order of precedence for ids declared twice).

properties! {
    /// `InternalProperties.ORIGIN`.
    OriginProp: Option<Origin> = None, "origin";
    /// `InternalProperties.COORDINATE_SYSTEM_ORIGIN`.
    CoordinateSystemOrigin: Option<GraphId> = None, "coordinateOrigin";
    /// `InternalProperties.COMPOUND_NODE`.
    CompoundNode: bool = false, "compoundNode";
    /// `InternalProperties.INSIDE_CONNECTIONS`.
    InsideConnections: bool = false, "insideConnections";
    /// `InternalProperties.ORIGINAL_BENDPOINTS`.
    OriginalBendpoints: Option<KVectorChain> = None, "originalBendpoints";
    /// `InternalProperties.ORIGINAL_DUMMY_NODE_POSITION`.
    OriginalDummyNodePosition: Option<f64> = None, "originalDummyNodePosition";
    /// `InternalProperties.ORIGINAL_LABEL_EDGE`.
    OriginalLabelEdge: Option<EdgeId> = None, "originalLabelEdge";
    /// `InternalProperties.REPRESENTED_LABELS`.
    RepresentedLabels: Option<Vec<LabelId>> = None, "representedLabels";
    /// `InternalProperties.END_LABEL_EDGE`.
    EndLabelEdge: Option<EdgeId> = None, "endLabel.origin";
    /// `InternalProperties.LABEL_SIDE`.
    LabelSideProp: LabelSide = LabelSide::Unknown, "labelSide";
    /// `InternalProperties.MAX_EDGE_THICKNESS`.
    MaxEdgeThickness: f64 = 0.0, "maxEdgeThickness";
    /// `InternalProperties.REVERSED`.
    Reversed: bool = false, "reversed";
    /// `InternalProperties.RANDOM`.
    Random: Option<JavaRandom> = None, "random";
    /// `InternalProperties.LONG_EDGE_SOURCE`.
    LongEdgeSource: Option<PortId> = None, "longEdgeSource";
    /// `InternalProperties.LONG_EDGE_TARGET`.
    LongEdgeTarget: Option<PortId> = None, "longEdgeTarget";
    /// `InternalProperties.LONG_EDGE_HAS_LABEL_DUMMIES`.
    LongEdgeHasLabelDummies: bool = false, "longEdgeHasLabelDummies";
    /// `InternalProperties.LONG_EDGE_BEFORE_LABEL_DUMMY`.
    LongEdgeBeforeLabelDummy: bool = false, "longEdgeBeforeLabelDummy";
    /// `InternalProperties.EDGE_CONSTRAINT`.
    EdgeConstraintProp: EdgeConstraint = EdgeConstraint::None, "edgeConstraint";
    /// `InternalProperties.IN_LAYER_LAYOUT_UNIT`.
    InLayerLayoutUnit: Option<NodeId> = None, "inLayerLayoutUnit";
    /// `InternalProperties.IN_LAYER_CONSTRAINT`.
    InLayerConstraintProp: InLayerConstraint = InLayerConstraint::None, "inLayerConstraint";
    /// `InternalProperties.IN_LAYER_SUCCESSOR_CONSTRAINTS`.
    InLayerSuccessorConstraints: Vec<NodeId> = Vec::new(), "inLayerSuccessorConstraint";
    /// `InternalProperties.IN_LAYER_SUCCESSOR_CONSTRAINTS_BETWEEN_NON_DUMMIES`.
    InLayerSuccessorConstraintsBetweenNonDummies: bool = false, "inLayerSuccessorConstraintBetweenNonDummies";
    /// `InternalProperties.PORT_DUMMY`.
    PortDummy: Option<NodeId> = None, "portDummy";
    /// `InternalProperties.CROSSING_HINT`.
    CrossingHint: i32 = 0, "crossingHint";
    /// `InternalProperties.GRAPH_PROPERTIES` (Java default `RegularEnumSet[]`).
    GraphPropertiesProp: EnumSet<GraphProperties> = EnumSet::none(), "graphProperties";
    /// `InternalProperties.EXT_PORT_SIDE`.
    ExtPortSide: PortSide = PortSide::Undefined, "externalPortSide";
    /// `InternalProperties.EXT_PORT_SIZE`.
    ExtPortSize: KVector = KVector::new(0.0, 0.0), "externalPortSize";
    /// `InternalProperties.EXT_PORT_REPLACED_DUMMIES`.
    ExtPortReplacedDummies: Option<Vec<NodeId>> = None, "externalPortReplacedDummies";
    /// `InternalProperties.EXT_PORT_REPLACED_DUMMY`.
    ExtPortReplacedDummy: Option<NodeId> = None, "externalPortReplacedDummy";
    /// `InternalProperties.EXT_PORT_CONNECTIONS` (Java default `RegularEnumSet[]`).
    ExtPortConnections: EnumSet<PortSide> = EnumSet::none(), "externalPortConnections";
    /// `InternalProperties.PORT_RATIO_OR_POSITION`.
    PortRatioOrPosition: f64 = 0.0, "portRatioOrPosition";
    /// `InternalProperties.BARYCENTER_ASSOCIATES`.
    BarycenterAssociates: Option<Vec<NodeId>> = None, "barycenterAssociates";
    /// `InternalProperties.TOP_COMMENTS`.
    TopComments: Option<Vec<NodeId>> = None, "TopSideComments";
    /// `InternalProperties.BOTTOM_COMMENTS`.
    BottomComments: Option<Vec<NodeId>> = None, "BottomSideComments";
    /// `InternalProperties.COMMENT_CONN_PORT`.
    CommentConnPort: Option<PortId> = None, "CommentConnectionPort";
    /// `InternalProperties.INPUT_COLLECT`.
    InputCollect: bool = false, "inputCollect";
    /// `InternalProperties.OUTPUT_COLLECT`.
    OutputCollect: bool = false, "outputCollect";
    /// `InternalProperties.CYCLIC`.
    Cyclic: bool = false, "cyclic";
    /// `InternalProperties.TARGET_OFFSET`.
    TargetOffset: Option<KVector> = None, "targetOffset";
    /// `InternalProperties.SPLINE_LABEL_SIZE`.
    SplineLabelSize: KVector = KVector::new(0.0, 0.0), "splineLabelSize";
    /// `InternalProperties.PARTITION_DUMMY`.
    PartitionDummy: bool = false, "partitionConstraint";
    /// `InternalProperties.SPLINE_SURVIVING_EDGE`.
    SplineSurvivingEdge: Option<EdgeId> = None, "splines.survivingEdge";
    /// `InternalProperties.SPLINE_EDGE_CHAIN`.
    SplineEdgeChain: Option<Vec<EdgeId>> = None, "splines.edgeChain";
    /// `InternalProperties.ORIGINAL_PORT_CONSTRAINTS`.
    OriginalPortConstraints: Option<PortConstraints> = None, "originalPortConstraints";
    /// `InternalProperties.SPLINE_NS_PORT_Y_COORD`.
    SplineNsPortYCoord: Option<f64> = None, "splines.nsPortY";
    /// `InternalProperties.MODEL_ORDER`.
    ModelOrder: Option<i32> = None, "modelOrder";
    /// `InternalProperties.MAX_MODEL_ORDER_NODES`.
    MaxModelOrderNodes: Option<i32> = None, "modelOrder.maximum";
    /// `InternalProperties.CB_NUM_MODEL_ORDER_GROUPS`.
    CbNumModelOrderGroups: Option<i32> = None, "modelOrderGroups.cb.number";
    /// `InternalProperties.LONG_EDGE_TARGET_NODE`.
    LongEdgeTargetNode: Option<NodeId> = None, "longEdgeTargetNode";
    /// `InternalProperties.FIRST_TRY_WITH_INITIAL_ORDER`.
    FirstTryWithInitialOrder: bool = false, "firstTryWithInitialOrder";
    /// `InternalProperties.HIDDEN_NODES`.
    HiddenNodes: Option<Vec<NodeId>> = None, "layerConstraints.hiddenNodes";
    /// `InternalProperties.ORIGINAL_OPPOSITE_PORT`.
    OriginalOppositePort: Option<PortId> = None, "layerConstraints.opposidePort";
    /// `InternalProperties.TARGET_NODE_MODEL_ORDER`.
    TargetNodeModelOrder: Vec<(NodeId, i32)> = Vec::new(), "targetNode.modelOrder";
    /// `InternalProperties.TARJAN_LOWLINK`.
    TarjanLowlink: i32 = 2147483647, "tarjan.lowlink";
    /// `InternalProperties.TARJAN_ID`.
    TarjanId: i32 = -1, "tarjan.id";
    /// `InternalProperties.TARJAN_ON_STACK`.
    TarjanOnStack: bool = false, "tarjan.onstack";
    /// `InternalProperties.IS_PART_OF_CYCLE`.
    IsPartOfCycle: bool = false, "partOfCycle";
    /// `InternalProperties.WEIGHT`.
    Weight: Option<f64> = None, "medianHeuristic.weight";
    /// `LayeredOptions.SPACING_COMMENT_COMMENT`.
    SpacingCommentComment: f64 = 10.0, "org.eclipse.elk.spacing.commentComment";
    /// `LayeredOptions.SPACING_COMMENT_NODE`.
    SpacingCommentNode: f64 = 10.0, "org.eclipse.elk.spacing.commentNode";
    /// `LayeredOptions.SPACING_COMPONENT_COMPONENT`.
    SpacingComponentComponent: f64 = 20.0, "org.eclipse.elk.spacing.componentComponent";
    /// `LayeredOptions.SPACING_EDGE_EDGE`.
    SpacingEdgeEdge: f64 = 10.0, "org.eclipse.elk.spacing.edgeEdge";
    /// `LayeredOptions.SPACING_EDGE_LABEL`.
    SpacingEdgeLabel: f64 = 2.0, "org.eclipse.elk.spacing.edgeLabel";
    /// `LayeredOptions.SPACING_EDGE_NODE`.
    SpacingEdgeNode: f64 = 10.0, "org.eclipse.elk.spacing.edgeNode";
    /// `LayeredOptions.SPACING_LABEL_LABEL`.
    SpacingLabelLabel: f64 = 0.0, "org.eclipse.elk.spacing.labelLabel";
    /// `LayeredOptions.SPACING_LABEL_PORT_HORIZONTAL`.
    SpacingLabelPortHorizontal: f64 = 1.0, "org.eclipse.elk.spacing.labelPortHorizontal";
    /// `LayeredOptions.SPACING_LABEL_PORT_VERTICAL`.
    SpacingLabelPortVertical: f64 = 1.0, "org.eclipse.elk.spacing.labelPortVertical";
    /// `LayeredOptions.SPACING_LABEL_NODE`.
    SpacingLabelNode: f64 = 5.0, "org.eclipse.elk.spacing.labelNode";
    /// `LayeredOptions.SPACING_NODE_NODE`.
    SpacingNodeNode: f64 = 20.0, "org.eclipse.elk.spacing.nodeNode";
    /// `LayeredOptions.SPACING_NODE_SELF_LOOP`.
    SpacingNodeSelfLoop: f64 = 10.0, "org.eclipse.elk.spacing.nodeSelfLoop";
    /// `LayeredOptions.SPACING_PORT_PORT`.
    SpacingPortPort: f64 = 10.0, "org.eclipse.elk.spacing.portPort";
    /// `LayeredOptions.SPACING_BASE_VALUE`.
    SpacingBaseValue: Option<f64> = None, "org.eclipse.elk.layered.spacing.baseValue";
    /// `LayeredOptions.SPACING_EDGE_EDGE_BETWEEN_LAYERS`.
    SpacingEdgeEdgeBetweenLayers: f64 = 10.0, "org.eclipse.elk.layered.spacing.edgeEdgeBetweenLayers";
    /// `LayeredOptions.SPACING_EDGE_NODE_BETWEEN_LAYERS`.
    SpacingEdgeNodeBetweenLayers: f64 = 10.0, "org.eclipse.elk.layered.spacing.edgeNodeBetweenLayers";
    /// `LayeredOptions.SPACING_NODE_NODE_BETWEEN_LAYERS`.
    SpacingNodeNodeBetweenLayers: f64 = 20.0, "org.eclipse.elk.layered.spacing.nodeNodeBetweenLayers";
    /// `LayeredOptions.PRIORITY`.
    /// Note: CoreOptions.PRIORITY default null.
    Priority: i32 = 0, "org.eclipse.elk.priority";
    /// `LayeredOptions.PRIORITY_DIRECTION`.
    PriorityDirection: i32 = 0, "org.eclipse.elk.layered.priority.direction";
    /// `LayeredOptions.PRIORITY_SHORTNESS`.
    PriorityShortness: i32 = 0, "org.eclipse.elk.layered.priority.shortness";
    /// `LayeredOptions.PRIORITY_STRAIGHTNESS`.
    PriorityStraightness: i32 = 0, "org.eclipse.elk.layered.priority.straightness";
    /// `LayeredOptions.WRAPPING_STRATEGY`.
    WrappingStrategyProp: WrappingStrategy = WrappingStrategy::Off, "org.eclipse.elk.layered.wrapping.strategy";
    /// `LayeredOptions.WRAPPING_ADDITIONAL_EDGE_SPACING`.
    WrappingAdditionalEdgeSpacing: f64 = 10.0, "org.eclipse.elk.layered.wrapping.additionalEdgeSpacing";
    /// `LayeredOptions.WRAPPING_CORRECTION_FACTOR`.
    WrappingCorrectionFactor: f64 = 1.0, "org.eclipse.elk.layered.wrapping.correctionFactor";
    /// `LayeredOptions.WRAPPING_CUTTING_STRATEGY`.
    WrappingCuttingStrategy: CuttingStrategy = CuttingStrategy::Msd, "org.eclipse.elk.layered.wrapping.cutting.strategy";
    /// `LayeredOptions.WRAPPING_CUTTING_CUTS`.
    WrappingCuttingCuts: Option<Vec<i32>> = None, "org.eclipse.elk.layered.wrapping.cutting.cuts";
    /// `LayeredOptions.WRAPPING_CUTTING_MSD_FREEDOM`.
    WrappingCuttingMsdFreedom: i32 = 1, "org.eclipse.elk.layered.wrapping.cutting.msd.freedom";
    /// `LayeredOptions.WRAPPING_VALIDIFY_STRATEGY`.
    WrappingValidifyStrategy: ValidifyStrategy = ValidifyStrategy::Greedy, "org.eclipse.elk.layered.wrapping.validify.strategy";
    /// `LayeredOptions.WRAPPING_VALIDIFY_FORBIDDEN_INDICES`.
    WrappingValidifyForbiddenIndices: Option<Vec<i32>> = None, "org.eclipse.elk.layered.wrapping.validify.forbiddenIndices";
    /// `LayeredOptions.WRAPPING_MULTI_EDGE_IMPROVE_CUTS`.
    WrappingMultiEdgeImproveCuts: bool = true, "org.eclipse.elk.layered.wrapping.multiEdge.improveCuts";
    /// `LayeredOptions.WRAPPING_MULTI_EDGE_DISTANCE_PENALTY`.
    WrappingMultiEdgeDistancePenalty: f64 = 2.0, "org.eclipse.elk.layered.wrapping.multiEdge.distancePenalty";
    /// `LayeredOptions.WRAPPING_MULTI_EDGE_IMPROVE_WRAPPED_EDGES`.
    WrappingMultiEdgeImproveWrappedEdges: bool = true, "org.eclipse.elk.layered.wrapping.multiEdge.improveWrappedEdges";
    /// `LayeredOptions.LAYER_UNZIPPING_STRATEGY`.
    LayerUnzippingStrategyProp: LayerUnzippingStrategy = LayerUnzippingStrategy::None, "org.eclipse.elk.layered.layerUnzipping.strategy";
    /// `LayeredOptions.LAYER_UNZIPPING_MINIMIZE_EDGE_LENGTH`.
    LayerUnzippingMinimizeEdgeLength: bool = false, "org.eclipse.elk.layered.layerUnzipping.minimizeEdgeLength";
    /// `LayeredOptions.LAYER_UNZIPPING_LAYER_SPLIT`.
    LayerUnzippingLayerSplit: i32 = 2, "org.eclipse.elk.layered.layerUnzipping.layerSplit";
    /// `LayeredOptions.LAYER_UNZIPPING_RESET_ON_LONG_EDGES`.
    LayerUnzippingResetOnLongEdges: bool = true, "org.eclipse.elk.layered.layerUnzipping.resetOnLongEdges";
    /// `LayeredOptions.NODE_PLACEMENT_NETWORK_SIMPLEX_NODE_FLEXIBILITY`.
    NodePlacementNetworkSimplexNodeFlexibility: Option<NodeFlexibility> = None, "org.eclipse.elk.layered.nodePlacement.networkSimplex.nodeFlexibility";
    /// `LayeredOptions.NODE_PLACEMENT_NETWORK_SIMPLEX_NODE_FLEXIBILITY_DEFAULT`.
    NodePlacementNetworkSimplexNodeFlexibilityDefault: NodeFlexibility = NodeFlexibility::None, "org.eclipse.elk.layered.nodePlacement.networkSimplex.nodeFlexibility.default";
    /// `LayeredOptions.NODE_PLACEMENT_NETWORK_SIMPLEX_NODE_FLEXIBILITY_RECOMPUTE_NODE_PLACEMENT`.
    NodePlacementNetworkSimplexNodeFlexibilityRecomputeNodePlacement: Option<NodePlacementStrategy> = None, "org.eclipse.elk.layered.nodePlacement.networkSimplex.nodeFlexibility.recomputeNodePlacement";
    /// `LayeredOptions.EDGE_ROUTING_SPLINES_MODE`.
    EdgeRoutingSplinesMode: SplineRoutingMode = SplineRoutingMode::Sloppy, "org.eclipse.elk.layered.edgeRouting.splines.mode";
    /// `LayeredOptions.EDGE_ROUTING_SPLINES_SLOPPY_LAYER_SPACING_FACTOR`.
    EdgeRoutingSplinesSloppyLayerSpacingFactor: f64 = 0.2, "org.eclipse.elk.layered.edgeRouting.splines.sloppy.layerSpacingFactor";
    /// `LayeredOptions.TOPDOWN_LAYOUT`.
    TopdownLayout: bool = false, "org.eclipse.elk.topdownLayout";
    /// `LayeredOptions.TOPDOWN_SCALE_FACTOR`.
    TopdownScaleFactor: f64 = 1.0, "org.eclipse.elk.topdown.scaleFactor";
    /// `LayeredOptions.TOPDOWN_HIERARCHICAL_NODE_WIDTH`.
    TopdownHierarchicalNodeWidth: f64 = 150.0, "org.eclipse.elk.topdown.hierarchicalNodeWidth";
    /// `LayeredOptions.TOPDOWN_HIERARCHICAL_NODE_ASPECT_RATIO`.
    TopdownHierarchicalNodeAspectRatio: f64 = 1.414, "org.eclipse.elk.topdown.hierarchicalNodeAspectRatio";
    /// `LayeredOptions.TOPDOWN_NODE_TYPE`.
    /// Note: CoreOptions.TOPDOWN_NODE_TYPE default null.
    TopdownNodeType: TopdownNodeTypes = TopdownNodeTypes::HierarchicalNode, "org.eclipse.elk.topdown.nodeType";
    /// `LayeredOptions.PADDING` (Java default `[top=12.0,left=12.0,bottom=12.0,right=12.0]`).
    Padding: Spacing = Spacing::new(12.0, 12.0, 12.0, 12.0), "org.eclipse.elk.padding";
    /// `LayeredOptions.EDGE_ROUTING`.
    /// Note: CoreOptions.EDGE_ROUTING default UNDEFINED.
    EdgeRoutingProp: EdgeRouting = EdgeRouting::Orthogonal, "org.eclipse.elk.edgeRouting";
    /// `LayeredOptions.PORT_BORDER_OFFSET`.
    /// Note: CoreOptions.PORT_BORDER_OFFSET default null.
    PortBorderOffset: f64 = 0.0, "org.eclipse.elk.port.borderOffset";
    /// `LayeredOptions.RANDOM_SEED`.
    /// Note: CoreOptions.RANDOM_SEED default null.
    RandomSeed: i32 = 1, "org.eclipse.elk.randomSeed";
    /// `LayeredOptions.ASPECT_RATIO`.
    /// Note: CoreOptions.ASPECT_RATIO default null.
    AspectRatio: f64 = 1.600000023841858, "org.eclipse.elk.aspectRatio";
    /// `LayeredOptions.NO_LAYOUT`.
    NoLayout: bool = false, "org.eclipse.elk.noLayout";
    /// `LayeredOptions.PORT_CONSTRAINTS`.
    PortConstraintsProp: PortConstraints = PortConstraints::Undefined, "org.eclipse.elk.portConstraints";
    /// `LayeredOptions.PORT_SIDE`.
    PortSideProp: PortSide = PortSide::Undefined, "org.eclipse.elk.port.side";
    /// `LayeredOptions.DEBUG_MODE`.
    DebugMode: bool = false, "org.eclipse.elk.debugMode";
    /// `LayeredOptions.ALIGNMENT`.
    AlignmentProp: Alignment = Alignment::Automatic, "org.eclipse.elk.alignment";
    /// `LayeredOptions.HIERARCHY_HANDLING`.
    HierarchyHandlingProp: HierarchyHandling = HierarchyHandling::Inherit, "org.eclipse.elk.hierarchyHandling";
    /// `LayeredOptions.SEPARATE_CONNECTED_COMPONENTS`.
    /// Note: CoreOptions.SEPARATE_CONNECTED_COMPONENTS default null.
    SeparateConnectedComponents: bool = true, "org.eclipse.elk.separateConnectedComponents";
    /// `LayeredOptions.INSIDE_SELF_LOOPS_ACTIVATE`.
    InsideSelfLoopsActivate: bool = false, "org.eclipse.elk.insideSelfLoops.activate";
    /// `LayeredOptions.INSIDE_SELF_LOOPS_YO`.
    InsideSelfLoopsYo: bool = false, "org.eclipse.elk.insideSelfLoops.yo";
    /// `LayeredOptions.NODE_SIZE_CONSTRAINTS` (Java default `RegularEnumSet[]`).
    NodeSizeConstraints: EnumSet<SizeConstraint> = EnumSet::none(), "org.eclipse.elk.nodeSize.constraints";
    /// `LayeredOptions.NODE_SIZE_OPTIONS` (Java default `RegularEnumSet[DEFAULT_MINIMUM_SIZE]`).
    NodeSizeOptions: EnumSet<SizeOptions> = EnumSet::of(&[SizeOptions::DefaultMinimumSize]), "org.eclipse.elk.nodeSize.options";
    /// `LayeredOptions.NODE_SIZE_FIXED_GRAPH_SIZE`.
    NodeSizeFixedGraphSize: bool = false, "org.eclipse.elk.nodeSize.fixedGraphSize";
    /// `LayeredOptions.DIRECTION`.
    DirectionProp: Direction = Direction::Undefined, "org.eclipse.elk.direction";
    /// `LayeredOptions.NODE_LABELS_PLACEMENT` (Java default `RegularEnumSet[]`).
    NodeLabelsPlacement: EnumSet<NodeLabelPlacement> = EnumSet::none(), "org.eclipse.elk.nodeLabels.placement";
    /// `LayeredOptions.NODE_LABELS_PADDING` (Java default `[top=5.0,left=5.0,bottom=5.0,right=5.0]`).
    NodeLabelsPadding: Spacing = Spacing::new(5.0, 5.0, 5.0, 5.0), "org.eclipse.elk.nodeLabels.padding";
    /// `LayeredOptions.PORT_LABELS_PLACEMENT` (Java default `RegularEnumSet[OUTSIDE]`).
    PortLabelsPlacement: EnumSet<PortLabelPlacement> = EnumSet::of(&[PortLabelPlacement::Outside]), "org.eclipse.elk.portLabels.placement";
    /// `LayeredOptions.PORT_LABELS_NEXT_TO_PORT_IF_POSSIBLE`.
    PortLabelsNextToPortIfPossible: bool = false, "org.eclipse.elk.portLabels.nextToPortIfPossible";
    /// `LayeredOptions.PORT_LABELS_TREAT_AS_GROUP`.
    PortLabelsTreatAsGroup: bool = true, "org.eclipse.elk.portLabels.treatAsGroup";
    /// `LayeredOptions.PORT_ALIGNMENT_DEFAULT`.
    /// Note: CoreOptions.PORT_ALIGNMENT_DEFAULT default DISTRIBUTED.
    PortAlignmentDefault: PortAlignment = PortAlignment::Justified, "org.eclipse.elk.portAlignment.default";
    /// `LayeredOptions.PORT_ALIGNMENT_NORTH`.
    PortAlignmentNorth: Option<PortAlignment> = None, "org.eclipse.elk.portAlignment.north";
    /// `LayeredOptions.PORT_ALIGNMENT_SOUTH`.
    PortAlignmentSouth: Option<PortAlignment> = None, "org.eclipse.elk.portAlignment.south";
    /// `CoreOptions.SPACING_INDIVIDUAL` (not generated: no JSON form in the step oracle).
    SpacingIndividual: Option<IndividualSpacings> = None, "org.eclipse.elk.spacing.individual";
    /// `LayeredOptions.PORT_ALIGNMENT_WEST`.
    PortAlignmentWest: Option<PortAlignment> = None, "org.eclipse.elk.portAlignment.west";
    /// `LayeredOptions.PORT_ALIGNMENT_EAST`.
    PortAlignmentEast: Option<PortAlignment> = None, "org.eclipse.elk.portAlignment.east";
    /// `LayeredOptions.UNNECESSARY_BENDPOINTS`.
    UnnecessaryBendpoints: bool = false, "org.eclipse.elk.layered.unnecessaryBendpoints";
    /// `LayeredOptions.LAYERING_STRATEGY`.
    LayeringStrategyProp: LayeringStrategy = LayeringStrategy::NetworkSimplex, "org.eclipse.elk.layered.layering.strategy";
    /// `LayeredOptions.LAYERING_NODE_PROMOTION_STRATEGY`.
    LayeringNodePromotionStrategy: NodePromotionStrategy = NodePromotionStrategy::None, "org.eclipse.elk.layered.layering.nodePromotion.strategy";
    /// `LayeredOptions.THOROUGHNESS`.
    Thoroughness: i32 = 7, "org.eclipse.elk.layered.thoroughness";
    /// `LayeredOptions.LAYERING_LAYER_CONSTRAINT`.
    LayeringLayerConstraint: LayerConstraint = LayerConstraint::None, "org.eclipse.elk.layered.layering.layerConstraint";
    /// `LayeredOptions.CYCLE_BREAKING_STRATEGY`.
    CycleBreakingStrategyProp: CycleBreakingStrategy = CycleBreakingStrategy::Greedy, "org.eclipse.elk.layered.cycleBreaking.strategy";
    /// `LayeredOptions.CROSSING_MINIMIZATION_STRATEGY`.
    CrossingMinimizationStrategyProp: CrossingMinimizationStrategy = CrossingMinimizationStrategy::LayerSweep, "org.eclipse.elk.layered.crossingMinimization.strategy";
    /// `LayeredOptions.CROSSING_MINIMIZATION_FORCE_NODE_MODEL_ORDER`.
    CrossingMinimizationForceNodeModelOrder: bool = false, "org.eclipse.elk.layered.crossingMinimization.forceNodeModelOrder";
    /// `LayeredOptions.CROSSING_MINIMIZATION_GREEDY_SWITCH_ACTIVATION_THRESHOLD`.
    CrossingMinimizationGreedySwitchActivationThreshold: i32 = 40, "org.eclipse.elk.layered.crossingMinimization.greedySwitch.activationThreshold";
    /// `LayeredOptions.CROSSING_MINIMIZATION_GREEDY_SWITCH_TYPE`.
    CrossingMinimizationGreedySwitchType: GreedySwitchType = GreedySwitchType::TwoSided, "org.eclipse.elk.layered.crossingMinimization.greedySwitch.type";
    /// `LayeredOptions.CROSSING_MINIMIZATION_GREEDY_SWITCH_HIERARCHICAL_TYPE`.
    CrossingMinimizationGreedySwitchHierarchicalType: GreedySwitchType = GreedySwitchType::Off, "org.eclipse.elk.layered.crossingMinimization.greedySwitchHierarchical.type";
    /// `LayeredOptions.CROSSING_MINIMIZATION_SEMI_INTERACTIVE`.
    CrossingMinimizationSemiInteractive: bool = false, "org.eclipse.elk.layered.crossingMinimization.semiInteractive";
    /// `LayeredOptions.MERGE_EDGES`.
    MergeEdges: bool = false, "org.eclipse.elk.layered.mergeEdges";
    /// `LayeredOptions.MERGE_HIERARCHY_EDGES`.
    MergeHierarchyEdges: bool = true, "org.eclipse.elk.layered.mergeHierarchyEdges";
    /// `LayeredOptions.INTERACTIVE_REFERENCE_POINT`.
    InteractiveReferencePointProp: InteractiveReferencePoint = InteractiveReferencePoint::Center, "org.eclipse.elk.layered.interactiveReferencePoint";
    /// `LayeredOptions.NODE_PLACEMENT_STRATEGY`.
    NodePlacementStrategyProp: NodePlacementStrategy = NodePlacementStrategy::BrandesKoepf, "org.eclipse.elk.layered.nodePlacement.strategy";
    /// `LayeredOptions.NODE_PLACEMENT_BK_FIXED_ALIGNMENT`.
    NodePlacementBkFixedAlignment: FixedAlignment = FixedAlignment::None, "org.eclipse.elk.layered.nodePlacement.bk.fixedAlignment";
    /// `LayeredOptions.FEEDBACK_EDGES`.
    FeedbackEdges: bool = false, "org.eclipse.elk.layered.feedbackEdges";
    /// `LayeredOptions.NODE_PLACEMENT_LINEAR_SEGMENTS_DEFLECTION_DAMPENING`.
    NodePlacementLinearSegmentsDeflectionDampening: f64 = 0.3, "org.eclipse.elk.layered.nodePlacement.linearSegments.deflectionDampening";
    /// `LayeredOptions.EDGE_ROUTING_SELF_LOOP_DISTRIBUTION`.
    EdgeRoutingSelfLoopDistribution: SelfLoopDistributionStrategy = SelfLoopDistributionStrategy::North, "org.eclipse.elk.layered.edgeRouting.selfLoopDistribution";
    /// `LayeredOptions.EDGE_ROUTING_SELF_LOOP_ORDERING`.
    EdgeRoutingSelfLoopOrdering: SelfLoopOrderingStrategy = SelfLoopOrderingStrategy::Stacked, "org.eclipse.elk.layered.edgeRouting.selfLoopOrdering";
    /// `LayeredOptions.CONTENT_ALIGNMENT` (Java default `RegularEnumSet[V_TOP, H_LEFT]`).
    ContentAlignmentProp: EnumSet<ContentAlignment> = EnumSet::of(&[ContentAlignment::VTop, ContentAlignment::HLeft]), "org.eclipse.elk.contentAlignment";
    /// `LayeredOptions.NODE_PLACEMENT_BK_EDGE_STRAIGHTENING`.
    NodePlacementBkEdgeStraightening: EdgeStraighteningStrategy = EdgeStraighteningStrategy::ImproveStraightness, "org.eclipse.elk.layered.nodePlacement.bk.edgeStraightening";
    /// `LayeredOptions.COMPACTION_POST_COMPACTION_STRATEGY`.
    CompactionPostCompactionStrategy: GraphCompactionStrategy = GraphCompactionStrategy::None, "org.eclipse.elk.layered.compaction.postCompaction.strategy";
    /// `LayeredOptions.COMPACTION_POST_COMPACTION_CONSTRAINTS`.
    CompactionPostCompactionConstraints: ConstraintCalculationStrategy = ConstraintCalculationStrategy::Scanline, "org.eclipse.elk.layered.compaction.postCompaction.constraints";
    /// `LayeredOptions.COMPACTION_CONNECTED_COMPONENTS`.
    CompactionConnectedComponents: bool = false, "org.eclipse.elk.layered.compaction.connectedComponents";
    /// `LayeredOptions.HIGH_DEGREE_NODES_TREATMENT`.
    HighDegreeNodesTreatment: bool = false, "org.eclipse.elk.layered.highDegreeNodes.treatment";
    /// `LayeredOptions.HIGH_DEGREE_NODES_THRESHOLD`.
    HighDegreeNodesThreshold: i32 = 16, "org.eclipse.elk.layered.highDegreeNodes.threshold";
    /// `LayeredOptions.HIGH_DEGREE_NODES_TREE_HEIGHT`.
    HighDegreeNodesTreeHeight: i32 = 5, "org.eclipse.elk.layered.highDegreeNodes.treeHeight";
    /// `LayeredOptions.NODE_SIZE_MINIMUM`.
    NodeSizeMinimum: KVector = KVector::new(0.0, 0.0), "org.eclipse.elk.nodeSize.minimum";
    /// `LayeredOptions.JUNCTION_POINTS`.
    JunctionPoints: Option<KVectorChain> = Some(Vec::new()), "org.eclipse.elk.junctionPoints";
    /// `LayeredOptions.EDGE_THICKNESS`.
    EdgeThickness: f64 = 1.0, "org.eclipse.elk.edge.thickness";
    /// `LayeredOptions.EDGE_LABELS_PLACEMENT`.
    EdgeLabelsPlacement: EdgeLabelPlacement = EdgeLabelPlacement::Center, "org.eclipse.elk.edgeLabels.placement";
    /// `LayeredOptions.EDGE_LABELS_INLINE`.
    EdgeLabelsInline: bool = false, "org.eclipse.elk.edgeLabels.inline";
    /// `LayeredOptions.CROSSING_MINIMIZATION_HIERARCHICAL_SWEEPINESS`.
    CrossingMinimizationHierarchicalSweepiness: f64 = 0.1, "org.eclipse.elk.layered.crossingMinimization.hierarchicalSweepiness";
    /// `LayeredOptions.PORT_INDEX`.
    PortIndex: Option<i32> = None, "org.eclipse.elk.port.index";
    /// `LayeredOptions.COMMENT_BOX`.
    CommentBox: bool = false, "org.eclipse.elk.commentBox";
    /// `LayeredOptions.HYPERNODE`.
    Hypernode: bool = false, "org.eclipse.elk.hypernode";
    /// `LayeredOptions.PORT_ANCHOR`.
    PortAnchor: Option<KVector> = None, "org.eclipse.elk.port.anchor";
    /// `LayeredOptions.PARTITIONING_ACTIVATE`.
    PartitioningActivate: bool = false, "org.eclipse.elk.partitioning.activate";
    /// `LayeredOptions.PARTITIONING_PARTITION`.
    PartitioningPartition: Option<i32> = None, "org.eclipse.elk.partitioning.partition";
    /// `LayeredOptions.LAYERING_MIN_WIDTH_UPPER_BOUND_ON_WIDTH`.
    LayeringMinWidthUpperBoundOnWidth: i32 = 4, "org.eclipse.elk.layered.layering.minWidth.upperBoundOnWidth";
    /// `LayeredOptions.LAYERING_MIN_WIDTH_UPPER_LAYER_ESTIMATION_SCALING_FACTOR`.
    LayeringMinWidthUpperLayerEstimationScalingFactor: i32 = 2, "org.eclipse.elk.layered.layering.minWidth.upperLayerEstimationScalingFactor";
    /// `LayeredOptions.POSITION`.
    Position: Option<KVector> = None, "org.eclipse.elk.position";
    /// `LayeredOptions.ALLOW_NON_FLOW_PORTS_TO_SWITCH_SIDES`.
    AllowNonFlowPortsToSwitchSides: bool = false, "org.eclipse.elk.layered.allowNonFlowPortsToSwitchSides";
    /// `LayeredOptions.LAYERING_NODE_PROMOTION_MAX_ITERATIONS`.
    LayeringNodePromotionMaxIterations: i32 = 0, "org.eclipse.elk.layered.layering.nodePromotion.maxIterations";
    /// `LayeredOptions.EDGE_LABELS_SIDE_SELECTION`.
    EdgeLabelsSideSelection: EdgeLabelSideSelection = EdgeLabelSideSelection::SmartDown, "org.eclipse.elk.layered.edgeLabels.sideSelection";
    /// `LayeredOptions.EDGE_LABELS_CENTER_LABEL_PLACEMENT_STRATEGY`.
    EdgeLabelsCenterLabelPlacementStrategy: CenterEdgeLabelPlacementStrategy = CenterEdgeLabelPlacementStrategy::MedianLayer, "org.eclipse.elk.layered.edgeLabels.centerLabelPlacementStrategy";
    /// `LayeredOptions.MARGINS` (Java default `[top=0.0,left=0.0,bottom=0.0,right=0.0]`).
    Margins: Spacing = Spacing::new(0.0, 0.0, 0.0, 0.0), "org.eclipse.elk.margins";
    /// `LayeredOptions.LAYERING_COFFMAN_GRAHAM_LAYER_BOUND`.
    LayeringCoffmanGrahamLayerBound: i32 = 2147483647, "org.eclipse.elk.layered.layering.coffmanGraham.layerBound";
    /// `LayeredOptions.NODE_PLACEMENT_FAVOR_STRAIGHT_EDGES`.
    NodePlacementFavorStraightEdges: bool = false, "org.eclipse.elk.layered.nodePlacement.favorStraightEdges";
    /// `LayeredOptions.SPACING_PORTS_SURROUNDING` (Java default `[top=0.0,left=0.0,bottom=0.0,right=0.0]`).
    SpacingPortsSurrounding: Spacing = Spacing::new(0.0, 0.0, 0.0, 0.0), "org.eclipse.elk.spacing.portsSurrounding";
    /// `LayeredOptions.DIRECTION_CONGRUENCY`.
    DirectionCongruencyProp: DirectionCongruency = DirectionCongruency::ReadingDirection, "org.eclipse.elk.layered.directionCongruency";
    /// `LayeredOptions.PORT_SORTING_STRATEGY`.
    PortSortingStrategyProp: PortSortingStrategy = PortSortingStrategy::InputOrder, "org.eclipse.elk.layered.portSortingStrategy";
    /// `LayeredOptions.EDGE_ROUTING_POLYLINE_SLOPED_EDGE_ZONE_WIDTH`.
    EdgeRoutingPolylineSlopedEdgeZoneWidth: f64 = 2.0, "org.eclipse.elk.layered.edgeRouting.polyline.slopedEdgeZoneWidth";
    /// `LayeredOptions.CROSSING_MINIMIZATION_IN_LAYER_PRED_OF`.
    CrossingMinimizationInLayerPredOf: Option<String> = None, "org.eclipse.elk.layered.crossingMinimization.inLayerPredOf";
    /// `LayeredOptions.CROSSING_MINIMIZATION_IN_LAYER_SUCC_OF`.
    CrossingMinimizationInLayerSuccOf: Option<String> = None, "org.eclipse.elk.layered.crossingMinimization.inLayerSuccOf";
    /// `LayeredOptions.LAYERING_LAYER_CHOICE_CONSTRAINT`.
    LayeringLayerChoiceConstraint: Option<i32> = None, "org.eclipse.elk.layered.layering.layerChoiceConstraint";
    /// `LayeredOptions.CROSSING_MINIMIZATION_POSITION_CHOICE_CONSTRAINT`.
    CrossingMinimizationPositionChoiceConstraint: Option<i32> = None, "org.eclipse.elk.layered.crossingMinimization.positionChoiceConstraint";
    /// `LayeredOptions.INTERACTIVE_LAYOUT`.
    InteractiveLayout: bool = false, "org.eclipse.elk.interactiveLayout";
    /// `LayeredOptions.LAYERING_LAYER_ID`.
    LayeringLayerId: i32 = -1, "org.eclipse.elk.layered.layering.layerId";
    /// `LayeredOptions.CROSSING_MINIMIZATION_POSITION_ID`.
    CrossingMinimizationPositionId: i32 = -1, "org.eclipse.elk.layered.crossingMinimization.positionId";
    /// `LayeredOptions.CONSIDER_MODEL_ORDER_STRATEGY`.
    ConsiderModelOrderStrategy: OrderingStrategy = OrderingStrategy::None, "org.eclipse.elk.layered.considerModelOrder.strategy";
    /// `LayeredOptions.CONSIDER_MODEL_ORDER_LONG_EDGE_STRATEGY`.
    ConsiderModelOrderLongEdgeStrategy: LongEdgeOrderingStrategy = LongEdgeOrderingStrategy::DummyNodeOver, "org.eclipse.elk.layered.considerModelOrder.longEdgeStrategy";
    /// `LayeredOptions.CONSIDER_MODEL_ORDER_CROSSING_COUNTER_NODE_INFLUENCE`.
    ConsiderModelOrderCrossingCounterNodeInfluence: f64 = 0.0, "org.eclipse.elk.layered.considerModelOrder.crossingCounterNodeInfluence";
    /// `LayeredOptions.CONSIDER_MODEL_ORDER_CROSSING_COUNTER_PORT_INFLUENCE`.
    ConsiderModelOrderCrossingCounterPortInfluence: f64 = 0.0, "org.eclipse.elk.layered.considerModelOrder.crossingCounterPortInfluence";
    /// `LayeredOptions.CONSIDER_MODEL_ORDER_NO_MODEL_ORDER`.
    ConsiderModelOrderNoModelOrder: bool = false, "org.eclipse.elk.layered.considerModelOrder.noModelOrder";
    /// `LayeredOptions.CONSIDER_MODEL_ORDER_COMPONENTS`.
    ConsiderModelOrderComponents: ComponentOrderingStrategy = ComponentOrderingStrategy::None, "org.eclipse.elk.layered.considerModelOrder.components";
    /// `LayeredOptions.CONSIDER_MODEL_ORDER_PORT_MODEL_ORDER`.
    ConsiderModelOrderPortModelOrder: bool = false, "org.eclipse.elk.layered.considerModelOrder.portModelOrder";
    /// `LayeredOptions.CONSIDER_MODEL_ORDER_GROUP_MODEL_ORDER_CYCLE_BREAKING_ID`.
    ConsiderModelOrderGroupModelOrderCycleBreakingId: i32 = 0, "org.eclipse.elk.layered.considerModelOrder.groupModelOrder.cycleBreakingId";
    /// `LayeredOptions.CONSIDER_MODEL_ORDER_GROUP_MODEL_ORDER_CROSSING_MINIMIZATION_ID`.
    ConsiderModelOrderGroupModelOrderCrossingMinimizationId: i32 = 0, "org.eclipse.elk.layered.considerModelOrder.groupModelOrder.crossingMinimizationId";
    /// `LayeredOptions.CONSIDER_MODEL_ORDER_GROUP_MODEL_ORDER_COMPONENT_GROUP_ID`.
    ConsiderModelOrderGroupModelOrderComponentGroupId: i32 = 0, "org.eclipse.elk.layered.considerModelOrder.groupModelOrder.componentGroupId";
    /// `LayeredOptions.CONSIDER_MODEL_ORDER_GROUP_MODEL_ORDER_CB_GROUP_ORDER_STRATEGY`.
    ConsiderModelOrderGroupModelOrderCbGroupOrderStrategy: GroupOrderStrategy = GroupOrderStrategy::OnlyWithinGroup, "org.eclipse.elk.layered.considerModelOrder.groupModelOrder.cbGroupOrderStrategy";
    /// `LayeredOptions.CONSIDER_MODEL_ORDER_GROUP_MODEL_ORDER_CM_GROUP_ORDER_STRATEGY`.
    ConsiderModelOrderGroupModelOrderCmGroupOrderStrategy: GroupOrderStrategy = GroupOrderStrategy::OnlyWithinGroup, "org.eclipse.elk.layered.considerModelOrder.groupModelOrder.cmGroupOrderStrategy";
    /// `LayeredOptions.CONSIDER_MODEL_ORDER_GROUP_MODEL_ORDER_CM_ENFORCED_GROUP_ORDERS`.
    ConsiderModelOrderGroupModelOrderCmEnforcedGroupOrders: Vec<i32> = Vec::new(), "org.eclipse.elk.layered.considerModelOrder.groupModelOrder.cmEnforcedGroupOrders";
    /// `LayeredOptions.CONSIDER_MODEL_ORDER_GROUP_MODEL_ORDER_CB_PREFERRED_SOURCE_ID`.
    ConsiderModelOrderGroupModelOrderCbPreferredSourceId: Option<i32> = None, "org.eclipse.elk.layered.considerModelOrder.groupModelOrder.cbPreferredSourceId";
    /// `LayeredOptions.CONSIDER_MODEL_ORDER_GROUP_MODEL_ORDER_CB_PREFERRED_TARGET_ID`.
    ConsiderModelOrderGroupModelOrderCbPreferredTargetId: Option<i32> = None, "org.eclipse.elk.layered.considerModelOrder.groupModelOrder.cbPreferredTargetId";
    /// `LayeredOptions.GENERATE_POSITION_AND_LAYER_IDS`.
    GeneratePositionAndLayerIds: bool = false, "org.eclipse.elk.layered.generatePositionAndLayerIds";
    /// `CoreOptions.ALGORITHM`.
    Algorithm: Option<String> = None, "org.eclipse.elk.algorithm";
    /// `CoreOptions.BEND_POINTS`.
    BendPoints: Option<KVectorChain> = None, "org.eclipse.elk.bendPoints";
    /// `CoreOptions.EXPAND_NODES`.
    ExpandNodes: bool = false, "org.eclipse.elk.expandNodes";
    /// `CoreOptions.INTERACTIVE`.
    Interactive: bool = false, "org.eclipse.elk.interactive";
    /// `CoreOptions.OMIT_NODE_MICRO_LAYOUT`.
    OmitNodeMicroLayout: bool = false, "org.eclipse.elk.omitNodeMicroLayout";
    /// `CoreOptions.SOFTWRAPPING_FUZZINESS`.
    SoftwrappingFuzziness: f64 = 0.0, "org.eclipse.elk.softwrappingFuzziness";
    /// `CoreOptions.SCALE_FACTOR`.
    ScaleFactor: f64 = 1.0, "org.eclipse.elk.scaleFactor";
    /// `CoreOptions.CHILD_AREA_WIDTH`.
    ChildAreaWidth: Option<f64> = None, "org.eclipse.elk.childAreaWidth";
    /// `CoreOptions.CHILD_AREA_HEIGHT`.
    ChildAreaHeight: Option<f64> = None, "org.eclipse.elk.childAreaHeight";
    /// `CoreOptions.ANIMATE`.
    Animate: bool = true, "org.eclipse.elk.animate";
    /// `CoreOptions.ANIM_TIME_FACTOR`.
    AnimTimeFactor: i32 = 100, "org.eclipse.elk.animTimeFactor";
    /// `CoreOptions.LAYOUT_ANCESTORS`.
    LayoutAncestors: bool = false, "org.eclipse.elk.layoutAncestors";
    /// `CoreOptions.MAX_ANIM_TIME`.
    MaxAnimTime: i32 = 4000, "org.eclipse.elk.maxAnimTime";
    /// `CoreOptions.MIN_ANIM_TIME`.
    MinAnimTime: i32 = 400, "org.eclipse.elk.minAnimTime";
    /// `CoreOptions.PROGRESS_BAR`.
    ProgressBar: bool = false, "org.eclipse.elk.progressBar";
    /// `CoreOptions.VALIDATE_GRAPH`.
    ValidateGraph: bool = false, "org.eclipse.elk.validateGraph";
    /// `CoreOptions.VALIDATE_OPTIONS`.
    ValidateOptions: bool = true, "org.eclipse.elk.validateOptions";
    /// `CoreOptions.ZOOM_TO_FIT`.
    ZoomToFit: bool = false, "org.eclipse.elk.zoomToFit";
    /// `CoreOptions.FONT_NAME`.
    FontName: Option<String> = None, "org.eclipse.elk.font.name";
    /// `CoreOptions.FONT_SIZE`.
    FontSize: Option<i32> = None, "org.eclipse.elk.font.size";
    /// `CoreOptions.TOPDOWN_SIZE_CATEGORIES`.
    TopdownSizeCategories: i32 = 3, "org.eclipse.elk.topdown.sizeCategories";
    /// `CoreOptions.TOPDOWN_SIZE_CATEGORIES_HIERARCHICAL_NODE_WEIGHT`.
    TopdownSizeCategoriesHierarchicalNodeWeight: i32 = 4, "org.eclipse.elk.topdown.sizeCategoriesHierarchicalNodeWeight";
    /// `CoreOptions.TOPDOWN_SCALE_CAP`.
    TopdownScaleCap: f64 = 1.0, "org.eclipse.elk.topdown.scaleCap";
    /// `CoreOptions.EDGE_TYPE`.
    EdgeTypeProp: EdgeType = EdgeType::None, "org.eclipse.elk.edge.type";
}

// Not declared here (processor-private types; declare next to the processor):
// - InternalProperties.PROCESSORS (processors): List<ILayoutProcessor<LGraph>> = null
// - InternalProperties.END_LABELS (endLabels): Map<LPort, LabelCell> = null
// - InternalProperties.CROSS_HIERARCHY_MAP (crossHierarchyMap): Multimap<LEdge, CrossHierarchyEdge> = null
// - InternalProperties.SPACINGS (spacings): Spacings = null
// - InternalProperties.BREAKING_POINT_INFO (breakingPoint.info): BreakingPointInserter$BPInfo = null
// - InternalProperties.SPLINE_ROUTE_START (splines.route.start): List<alg.layered.p5SplineSegment> = null
// - InternalProperties.SELF_LOOP_HOLDER (selfLoopHolder): SelfLoopHolder = null
// - CoreOptions.RESOLVED_ALGORITHM (org.eclipse.elk.resolvedAlgorithm): LayoutAlgorithmData = null
// - CoreOptions.LABEL_MANAGER (org.eclipse.elk.labelManager): ILabelManager = null
// - CoreOptions.BOX_PACKING_MODE (org.eclipse.elk.box.packingMode): BoxLayoutProvider$PackingMode = SIMPLE
// - CoreOptions.JSON_SHAPE_COORDS (org.eclipse.elk.json.shapeCoords): ShapeCoords = INHERIT
// - CoreOptions.JSON_EDGE_COORDS (org.eclipse.elk.json.edgeCoords): EdgeCoords = INHERIT
// - CoreOptions.TOPDOWN_SIZE_APPROXIMATOR (org.eclipse.elk.topdown.sizeApproximator): ITopdownSizeApproximator = null
