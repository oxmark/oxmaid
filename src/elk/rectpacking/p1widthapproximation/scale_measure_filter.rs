//! `ScaleMeasureFilter`: keeps the candidates with the largest scale measure.

use crate::elk::layered::p3order::abstract_barycenter_port_distributor::java_max;
use crate::elk::math::Spacing;
use crate::elk::rectpacking::util::drawing_data::DrawingData;
use crate::elk::rectpacking::util::drawing_util::compute_scale_measure;

/// `filterList(candidates, aspectRatio, padding)`.
pub(crate) fn filter_list(
    candidates: &[DrawingData],
    _aspect_ratio: f64,
    padding: Spacing,
) -> Vec<DrawingData> {
    let mut remaining_candidates = Vec::new();
    let mut max_scale = f64::NEG_INFINITY;
    let scale = |d: &DrawingData| {
        compute_scale_measure(
            d.get_drawing_width() + padding.horizontal(),
            d.get_drawing_height() + padding.vertical(),
            d.get_desired_aspect_ratio(),
        )
    };
    for opt in candidates {
        max_scale = java_max(max_scale, scale(opt));
    }
    for candidate in candidates {
        if scale(candidate) == max_scale {
            remaining_candidates.push(*candidate);
        }
    }
    remaining_candidates
}
