//! `DrawingDataDescriptor`: the placement options of a rectangle relative to
//! the drawing.

/// `DrawingDataDescriptor`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DrawingDataDescriptor {
    CandidatePositionLastPlacedRight,
    CandidatePositionLastPlacedBelow,
    CandidatePositionWholeDrawingRight,
    CandidatePositionWholeDrawingBelow,
    WholeDrawing,
}
