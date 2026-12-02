//! `InternalProperties` of the rectangle packing algorithm.
//!
//! `ROWS` (the packed rows) is passed between the phases in the provider's
//! context instead (see `RectPackingContext`).

use crate::elk::layered::props::properties;

properties! {
    /// `ADDITIONAL_HEIGHT`: height added to the drawing to reach the minimum height.
    AdditionalHeight: Option<f64> = None, "additionalHeight";
    /// `DRAWING_HEIGHT`.
    DrawingHeight: Option<f64> = None, "drawingHeight";
    /// `DRAWING_WIDTH`.
    DrawingWidth: Option<f64> = None, "drawingWidth";
    /// `MIN_HEIGHT`: the minimum height of the parent.
    MinHeight: Option<f64> = None, "minHeight";
    /// `MIN_WIDTH`: the minimum width of the parent.
    MinWidth: Option<f64> = None, "minWidth";
    /// `TARGET_WIDTH`: the width the rows are packed in.
    TargetWidth: Option<f64> = None, "targetWidth";
    /// `MIN_ROW_INCREASE`.
    MinRowIncrease: f64 = 0.0, "minRowIncrease";
    /// `MAX_ROW_INCREASE`.
    MaxRowIncrease: f64 = 0.0, "maxRowIncrease";
    /// `MIN_ROW_DECREASE`.
    MinRowDecrease: f64 = 0.0, "minRowDecrease";
    /// `MAX_ROW_DECREASE`.
    MaxRowDecrease: f64 = 0.0, "maxRowDecrease";
}
