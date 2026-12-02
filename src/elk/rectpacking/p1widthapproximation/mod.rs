//! `org.eclipse.elk.alg.rectpacking.p1widthapproximation`: phase 1, the
//! approximation of the width the rectangles are packed in.

pub(crate) mod area_approximation;
pub(crate) mod area_filter;
pub(crate) mod aspect_ratio_filter;
pub(crate) mod best_candidate_filter;
pub(crate) mod calculations;
pub(crate) mod greedy_width_approximator;
pub(crate) mod scale_measure_filter;
pub(crate) mod target_width_width_approximator;
pub(crate) mod width_approximation_strategy;
