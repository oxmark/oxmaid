//! `AreaFilter`: keeps the candidates with the smallest area.

use crate::elk::layered::p3order::abstract_barycenter_port_distributor::java_min;
use crate::elk::math::Spacing;
use crate::elk::rectpacking::util::drawing_data::DrawingData;

/// `filterList(candidates, aspectRatio, padding)`.
pub(crate) fn filter_list(
    candidates: &[DrawingData],
    _aspect_ratio: f64,
    padding: Spacing,
) -> Vec<DrawingData> {
    let mut remaining_candidates = Vec::new();
    let mut min_area = f64::INFINITY;
    for opt in candidates {
        min_area = java_min(
            min_area,
            (opt.get_drawing_width() + padding.horizontal())
                * (opt.get_drawing_height() + padding.vertical()),
        );
    }
    for candidate in candidates {
        if (candidate.get_drawing_width() + padding.horizontal())
            * (candidate.get_drawing_height() + padding.vertical())
            == min_area
        {
            remaining_candidates.push(*candidate);
        }
    }
    remaining_candidates
}
