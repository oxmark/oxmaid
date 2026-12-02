//! `BestCandidateFilter`: keeps the best candidates by one criterion.

use crate::elk::math::Spacing;
use crate::elk::rectpacking::util::drawing_data::DrawingData;

/// `filterList(candidates, aspectRatio, padding)`.
pub(crate) type BestCandidateFilter =
    fn(candidates: &[DrawingData], aspect_ratio: f64, padding: Spacing) -> Vec<DrawingData>;
