//! `AreaApproximation`: places the rectangles one after the other at the
//! best of four candidate positions, to approximate the drawing's width.

use super::calculations;
use super::scale_measure_filter;
use super::{area_filter, aspect_ratio_filter, best_candidate_filter::BestCandidateFilter};
use crate::elk::graph::{ElkGraph, ElkIndex};
use crate::elk::math::Spacing;
use crate::elk::rectpacking::options::optimization_goal::OptimizationGoal;
use crate::elk::rectpacking::util::drawing_data::DrawingData;
use crate::elk::rectpacking::util::drawing_data_descriptor::DrawingDataDescriptor as D;

/// `AreaApproximation`.
pub(crate) struct AreaApproximation {
    /// Desired aspect ratio.
    aspect_ratio: f64,
    /// Optimization goal.
    goal: OptimizationGoal,
    /// Shift when placing behind or below the last placed rectangle.
    lp_shift: bool,
}

impl AreaApproximation {
    /// `new AreaApproximation(aspectRatio, goal, lpShift)`.
    pub fn new(aspect_ratio: f64, goal: OptimizationGoal, lp_shift: bool) -> Self {
        AreaApproximation {
            aspect_ratio,
            goal,
            lp_shift,
        }
    }

    /// `approxBoundingBox(rectangles, nodeNodeSpacing, padding)`: places the
    /// rectangles and returns the resulting drawing.
    pub fn approx_bounding_box(
        &self,
        g: &mut ElkGraph,
        rectangles: &[ElkIndex],
        node_node_spacing: f64,
        padding: Spacing,
    ) -> DrawingData {
        // Place first box.
        let first_rect = rectangles[0];
        g.nodes[first_rect as usize].x = 0.0;
        g.nodes[first_rect as usize].y = 0.0;
        let mut placed_rects = vec![first_rect];
        let mut last_placed = first_rect;
        let mut current_values = DrawingData::new(
            self.aspect_ratio,
            g.nodes[first_rect as usize].width,
            g.nodes[first_rect as usize].height,
            D::WholeDrawing,
        );

        // Place the other boxes.
        for &to_place in &rectangles[1..] {
            // Determine drawing metrics for different candidate positions/placement options
            let opt1 = self.calc_values_for_opt(
                g,
                D::CandidatePositionLastPlacedRight,
                to_place,
                last_placed,
                &current_values,
                &placed_rects,
                node_node_spacing,
            );
            let opt2 = self.calc_values_for_opt(
                g,
                D::CandidatePositionLastPlacedBelow,
                to_place,
                last_placed,
                &current_values,
                &placed_rects,
                node_node_spacing,
            );
            let opt3 = self.calc_values_for_opt(
                g,
                D::CandidatePositionWholeDrawingRight,
                to_place,
                last_placed,
                &current_values,
                &placed_rects,
                node_node_spacing,
            );
            let opt4 = self.calc_values_for_opt(
                g,
                D::CandidatePositionWholeDrawingBelow,
                to_place,
                last_placed,
                &current_values,
                &placed_rects,
                node_node_spacing,
            );

            let mut best_opt = self
                .find_best_candidate(g, opt1, opt2, opt3, opt4, to_place, last_placed, padding)
                .expect("a best candidate");
            g.nodes[to_place as usize].x = best_opt.get_next_xcoordinate();
            g.nodes[to_place as usize].y = best_opt.get_next_ycoordinate();
            best_opt.set_placement_option(D::WholeDrawing);
            current_values = best_opt;
            last_placed = to_place;
            placed_rects.push(to_place);
        }

        current_values
    }

    /// `findBestCandidate(opt1, opt2, opt3, opt4, toPlace, lastPlaced,
    /// padding)`: filters the candidates by the criteria of the goal.
    #[allow(clippy::too_many_arguments)]
    fn find_best_candidate(
        &self,
        g: &ElkGraph,
        opt1: DrawingData,
        opt2: DrawingData,
        opt3: DrawingData,
        opt4: DrawingData,
        to_place: ElkIndex,
        last_placed: ElkIndex,
        padding: Spacing,
    ) -> Option<DrawingData> {
        let mut candidates = vec![opt1, opt2, opt3, opt4];
        // Sets the order of the filters according to the given goal.
        let filters: [BestCandidateFilter; 3] = match self.goal {
            OptimizationGoal::MaxScaleDriven => [
                scale_measure_filter::filter_list,
                area_filter::filter_list,
                aspect_ratio_filter::filter_list,
            ],
            OptimizationGoal::AspectRatioDriven => [
                aspect_ratio_filter::filter_list,
                area_filter::filter_list,
                scale_measure_filter::filter_list,
            ],
            OptimizationGoal::AreaDriven => [
                area_filter::filter_list,
                scale_measure_filter::filter_list,
                aspect_ratio_filter::filter_list,
            ],
        };
        // Filter the candidates according to the order of the filters.
        for filter in filters {
            if candidates.len() > 1 {
                candidates = filter(&candidates, self.aspect_ratio, padding);
            }
        }

        // Only one candidate remains.
        if candidates.len() == 1 {
            return Some(candidates[candidates.len() - 1]);
        }
        // Two or more options have the same value for every benchmark: the
        // first two are compared.
        if candidates.len() >= 2 {
            return Some(Self::check_special_cases(
                g,
                candidates[0],
                candidates[1],
                last_placed,
                to_place,
            ));
        }
        None
    }

    /// `checkSpecialCases(drawing1, drawing2, lastPlaced, toPlace)`: the
    /// better of two equally good drawings.
    fn check_special_cases(
        g: &ElkGraph,
        drawing1: DrawingData,
        drawing2: DrawingData,
        last_placed: ElkIndex,
        to_place: ElkIndex,
    ) -> DrawingData {
        let first_opt = drawing1.get_placement_option();
        let second_opt = drawing2.get_placement_option();

        let below = |o: D| {
            o == D::CandidatePositionLastPlacedBelow || o == D::CandidatePositionWholeDrawingBelow
        };
        let right = |o: D| {
            o == D::CandidatePositionLastPlacedRight || o == D::CandidatePositionWholeDrawingRight
        };
        let last_placed_opt = |o: D| {
            o == D::CandidatePositionLastPlacedRight || o == D::CandidatePositionLastPlacedBelow
        };
        let first_opt_lpb_or_cdb = below(first_opt);
        let second_opt_lpb_or_cdb = below(second_opt);
        let first_opt_lpr_or_cdr = right(first_opt);
        let second_opt_lpr_or_cdr = right(second_opt);
        let first_opt_lpr_or_lpb = last_placed_opt(first_opt);
        let second_opt_lpr_or_lpb = last_placed_opt(second_opt);

        if first_opt_lpb_or_cdb && second_opt_lpb_or_cdb {
            // If placing it LPB and WDB produces the same values. Take WDB.
            if drawing1.get_placement_option() == D::CandidatePositionWholeDrawingBelow {
                return drawing1;
            } else {
                return drawing2;
            }
        } else if first_opt_lpr_or_cdr && second_opt_lpr_or_cdr {
            // If placing it LPR and WDR produces the same values. Take WDR.
            if drawing1.get_placement_option() == D::CandidatePositionWholeDrawingRight {
                return drawing1;
            } else {
                return drawing2;
            }
        } else if first_opt_lpr_or_lpb && second_opt_lpr_or_lpb {
            // If LPR AND LPB produce the same values, take the option producing
            // less area with the last placed rectangle and rectangle to place.
            let (lpr_opt, lpb_opt) = if first_opt == D::CandidatePositionLastPlacedRight {
                (drawing1, drawing2)
            } else {
                (drawing2, drawing1)
            };
            let area_lpr = calculations::calculate_area_lpr(g, last_placed, to_place, &lpr_opt);
            let area_lpb = calculations::calculate_area_lpb(g, last_placed, to_place, &lpb_opt);

            if area_lpr <= area_lpb {
                if drawing1.get_placement_option() == D::CandidatePositionLastPlacedRight {
                    return drawing1;
                } else {
                    return drawing2;
                }
            } else if drawing1.get_placement_option() == D::CandidatePositionLastPlacedBelow {
                return drawing1;
            } else {
                return drawing2;
            }
        }
        drawing1
    }

    /// `calcValuesForOpt(option, toPlace, lastPlaced, drawing, placedRects,
    /// nodeNodeSpacing)`: the drawing after placing `to_place` at the option.
    #[allow(clippy::too_many_arguments)]
    fn calc_values_for_opt(
        &self,
        g: &ElkGraph,
        option: D,
        to_place: ElkIndex,
        last_placed: ElkIndex,
        drawing: &DrawingData,
        placed_rects: &[ElkIndex],
        node_node_spacing: f64,
    ) -> DrawingData {
        let x;
        let y;
        let drawing_width = drawing.get_drawing_width();
        let drawing_height = drawing.get_drawing_height();
        let height_to_place = g.nodes[to_place as usize].height;
        let width_to_place = g.nodes[to_place as usize].width;
        let lp = &g.nodes[last_placed as usize];
        let width;
        let height;
        match option {
            D::CandidatePositionLastPlacedRight => {
                x = lp.x + lp.width + node_node_spacing;
                if self.lp_shift {
                    y = calculations::calculate_y_for_lpr(
                        g,
                        x,
                        placed_rects,
                        last_placed,
                        node_node_spacing,
                    );
                } else {
                    y = lp.y;
                }
                width = calculations::get_width_lpr_or_lpb(drawing_width, x, width_to_place);
                height = calculations::get_height_lpr_or_lpb(drawing_height, y, height_to_place);
            }
            D::CandidatePositionLastPlacedBelow => {
                y = lp.y + lp.height + node_node_spacing;
                if self.lp_shift {
                    x = calculations::calculate_x_for_lpb(
                        g,
                        y,
                        placed_rects,
                        last_placed,
                        node_node_spacing,
                    );
                } else {
                    x = lp.x;
                }
                width = calculations::get_width_lpr_or_lpb(drawing_width, x, width_to_place);
                height = calculations::get_height_lpr_or_lpb(drawing_height, y, height_to_place);
            }
            D::CandidatePositionWholeDrawingRight => {
                x = drawing_width + node_node_spacing;
                y = 0.0;
                width = drawing_width + node_node_spacing + width_to_place;
                height =
                    crate::elk::layered::p3order::abstract_barycenter_port_distributor::java_max(
                        drawing_height,
                        height_to_place,
                    );
            }
            D::CandidatePositionWholeDrawingBelow => {
                x = 0.0;
                y = drawing_height + node_node_spacing;
                width =
                    crate::elk::layered::p3order::abstract_barycenter_port_distributor::java_max(
                        drawing_width,
                        width_to_place,
                    );
                height = drawing_height + node_node_spacing + height_to_place;
            }
            D::WholeDrawing => panic!("IllegalPlacementOption."),
        }
        // LPR and LPB have more values to be set in newDrawing.
        DrawingData::with_next(self.aspect_ratio, width, height, option, x, y)
    }
}
