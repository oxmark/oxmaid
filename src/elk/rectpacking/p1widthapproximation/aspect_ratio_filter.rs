//! `AspectRatioFilter`: keeps the candidates closest to the desired aspect
//! ratio.

use crate::elk::layered::p3order::abstract_barycenter_port_distributor::java_min;
use crate::elk::math::Spacing;
use crate::elk::rectpacking::util::drawing_data::DrawingData;

/// `filterList(candidates, aspectRatio, padding)`.
pub(crate) fn filter_list(
    candidates: &[DrawingData],
    aspect_ratio: f64,
    padding: Spacing,
) -> Vec<DrawingData> {
    let mut remaining_candidates = Vec::new();
    let mut smallest_deviation = f64::INFINITY;
    let deviation = |d: &DrawingData| {
        ((d.get_drawing_width() + padding.horizontal())
            / (d.get_drawing_height() + padding.vertical())
            - aspect_ratio)
            .abs()
    };
    for opt in candidates {
        smallest_deviation = java_min(smallest_deviation, deviation(opt));
    }
    for candidate in candidates {
        if deviation(candidate) == smallest_deviation {
            remaining_candidates.push(*candidate);
        }
    }
    remaining_candidates
}
