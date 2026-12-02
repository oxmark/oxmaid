//! `RectPackingOptions` and `RectPackingMetaDataProvider`: the options of
//! the rectangle packing algorithm with their defaults.

use super::optimization_goal::OptimizationGoal;
use crate::elk::layered::props::properties;
use crate::elk::rectpacking::p1widthapproximation::width_approximation_strategy::WidthApproximationStrategy;
use crate::elk::rectpacking::p2packing::packing_strategy::PackingStrategy;
use crate::elk::rectpacking::p3whitespaceelimination::white_space_elimination_strategy::WhiteSpaceEliminationStrategy;

properties! {
    /// `TRYBOX`: try a box layout when the regions are not stackable.
    Trybox: bool = false, "org.eclipse.elk.rectpacking.trybox";
    /// `CURRENT_POSITION`.
    CurrentPosition: i32 = -1, "org.eclipse.elk.rectpacking.currentPosition";
    /// `DESIRED_POSITION`.
    DesiredPosition: i32 = -1, "org.eclipse.elk.rectpacking.desiredPosition";
    /// `IN_NEW_ROW`.
    InNewRow: bool = false, "org.eclipse.elk.rectpacking.inNewRow";
    /// `ORDER_BY_SIZE`.
    OrderBySize: bool = false, "org.eclipse.elk.rectpacking.orderBySize";
    /// `WIDTH_APPROXIMATION_STRATEGY`.
    WidthApproximationStrategyProp: WidthApproximationStrategy = WidthApproximationStrategy::Greedy, "org.eclipse.elk.rectpacking.widthApproximation.strategy";
    /// `WIDTH_APPROXIMATION_TARGET_WIDTH`.
    WidthApproximationTargetWidth: f64 = -1.0, "org.eclipse.elk.rectpacking.widthApproximation.targetWidth";
    /// `WIDTH_APPROXIMATION_OPTIMIZATION_GOAL`.
    WidthApproximationOptimizationGoal: OptimizationGoal = OptimizationGoal::MaxScaleDriven, "org.eclipse.elk.rectpacking.widthApproximation.optimizationGoal";
    /// `WIDTH_APPROXIMATION_LAST_PLACE_SHIFT`.
    WidthApproximationLastPlaceShift: bool = true, "org.eclipse.elk.rectpacking.widthApproximation.lastPlaceShift";
    /// `PACKING_STRATEGY`.
    PackingStrategyProp: PackingStrategy = PackingStrategy::Compaction, "org.eclipse.elk.rectpacking.packing.strategy";
    /// `PACKING_COMPACTION_ROW_HEIGHT_REEVALUATION`.
    PackingCompactionRowHeightReevaluation: bool = false, "org.eclipse.elk.rectpacking.packing.compaction.rowHeightReevaluation";
    /// `PACKING_COMPACTION_ITERATIONS`.
    PackingCompactionIterations: i32 = 1, "org.eclipse.elk.rectpacking.packing.compaction.iterations";
    /// `WHITE_SPACE_ELIMINATION_STRATEGY`.
    WhiteSpaceEliminationStrategyProp: WhiteSpaceEliminationStrategy = WhiteSpaceEliminationStrategy::None, "org.eclipse.elk.rectpacking.whiteSpaceElimination.strategy";
}

/// The `RectPackingOptions` that override a `CoreOptions` default (same ids
/// as the core options, so they are not registered again).
pub(crate) mod defaults {
    use crate::elk::layered::props::properties;
    use crate::elk::math::Spacing;

    properties! {
        /// `RectPackingOptions.ASPECT_RATIO`.
        AspectRatio: f64 = 1.3, "org.eclipse.elk.aspectRatio";
        /// `RectPackingOptions.PADDING`.
        Padding: Spacing = Spacing::uniform(15.0), "org.eclipse.elk.padding";
        /// `RectPackingOptions.SPACING_NODE_NODE`.
        SpacingNodeNode: f64 = 15.0, "org.eclipse.elk.spacing.nodeNode";
    }
}
