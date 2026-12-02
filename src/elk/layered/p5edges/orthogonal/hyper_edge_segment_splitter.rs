//! `HyperEdgeSegmentSplitter`: breaks critical dependency cycles by splitting
//! hyperedge segments in two.

use super::hyper_edge_segment::{SegId, SegmentArena};
use super::hyper_edge_segment_dependency::DepId;
use super::orthogonal_routing_generator::{count_crossings, OrthogonalRoutingGenerator};

/// `FreeArea`: a free area between two horizontal segments.
#[derive(Clone, Copy, Debug)]
struct FreeArea {
    start_position: f64,
    end_position: f64,
    size: f64,
}

impl FreeArea {
    fn new(start_position: f64, end_position: f64) -> Self {
        FreeArea {
            start_position,
            end_position,
            size: end_position - start_position,
        }
    }
}

/// `AreaRating`.
#[derive(Clone, Copy, Debug)]
struct AreaRating {
    dependencies: i32,
    crossings: i32,
}

/// `splitSegments(dependenciesToResolve, segments, criticalConflictThreshold)`.
pub(crate) fn split_segments(
    generator: &OrthogonalRoutingGenerator,
    sa: &mut SegmentArena,
    dependencies_to_resolve: &[DepId],
    segments: &mut Vec<SegId>,
    critical_conflict_threshold: f64,
) {
    if dependencies_to_resolve.is_empty() {
        return;
    }

    let mut free_areas = find_free_areas(sa, segments, critical_conflict_threshold);
    let mut segments_to_split = decide_which_segments_to_split(sa, dependencies_to_resolve);

    segments_to_split.sort_by(|&a, &b| sa.segs[a].get_length().total_cmp(&sa.segs[b].get_length()));
    for segment in segments_to_split {
        split(
            generator,
            sa,
            segment,
            segments,
            &mut free_areas,
            critical_conflict_threshold,
        );
    }
}

/// `findFreeAreas`: the spaces between horizontal segments large enough for
/// another horizontal segment.
fn find_free_areas(
    sa: &SegmentArena,
    segments: &[SegId],
    critical_conflict_threshold: f64,
) -> Vec<FreeArea> {
    let mut free_areas = Vec::new();
    let mut sorted: Vec<f64> = segments
        .iter()
        .flat_map(|&s| sa.segs[s].incoming_connection_coordinates.iter().copied())
        .chain(
            segments
                .iter()
                .flat_map(|&s| sa.segs[s].outgoing_connection_coordinates.iter().copied()),
        )
        .collect();
    sorted.sort_by(f64::total_cmp);

    for i in 1..sorted.len() {
        if sorted[i] - sorted[i - 1] >= 2.0 * critical_conflict_threshold {
            free_areas.push(FreeArea::new(
                sorted[i - 1] + critical_conflict_threshold,
                sorted[i] - critical_conflict_threshold,
            ));
        }
    }
    free_areas
}

/// `decideWhichSegmentsToSplit`: one segment per dependency, in insertion
/// order (a `LinkedHashSet` whose equality is the segments' mark).
fn decide_which_segments_to_split(sa: &mut SegmentArena, dependencies: &[DepId]) -> Vec<SegId> {
    let mut segments_to_split: Vec<SegId> = Vec::new();
    for &d in dependencies {
        let source_segment = sa.dep_source(d);
        let target_segment = sa.dep_target(d);
        let contains = |s: SegId| {
            segments_to_split
                .iter()
                .any(|&x| sa.segs[x].mark == sa.segs[s].mark)
        };
        if contains(source_segment) || contains(target_segment) {
            continue;
        }

        let mut segment_to_split = source_segment;
        let mut segment_causing_split = target_segment;
        if sa.segs[source_segment].represents_hyperedge()
            && !sa.segs[target_segment].represents_hyperedge()
        {
            segment_to_split = target_segment;
            segment_causing_split = source_segment;
        }

        segments_to_split.push(segment_to_split);
        sa.segs[segment_to_split].split_by = Some(segment_causing_split);
    }
    segments_to_split
}

/// `split`: splits the segment at the best position.
fn split(
    generator: &OrthogonalRoutingGenerator,
    sa: &mut SegmentArena,
    segment: SegId,
    segments: &mut Vec<SegId>,
    free_areas: &mut Vec<FreeArea>,
    critical_conflict_threshold: f64,
) {
    let split_position = compute_position_to_split_and_update_free_areas(
        sa,
        segment,
        free_areas,
        critical_conflict_threshold,
    );
    let partner = sa.split_at(segment, split_position);
    segments.push(partner);
    update_dependencies(generator, sa, segment, segments);
}

/// `updateDependencies`: re-creates the dependencies of a freshly split
/// segment and its split partner.
fn update_dependencies(
    generator: &OrthogonalRoutingGenerator,
    sa: &mut SegmentArena,
    segment: SegId,
    segments: &[SegId],
) {
    let split_causing_segment = sa.segs[segment].split_by.expect("splitBy");
    let split_partner = sa.segs[segment].split_partner.expect("splitPartner");

    sa.create_and_add_critical(segment, split_causing_segment);
    sa.create_and_add_critical(split_causing_segment, split_partner);

    for &other in segments {
        if other != split_causing_segment && other != segment && other != split_partner {
            generator.create_dependency_if_necessary(sa, other, segment);
            generator.create_dependency_if_necessary(sa, other, split_partner);
        }
    }
}

/// `computePositionToSplitAndUpdateFreeAreas`.
fn compute_position_to_split_and_update_free_areas(
    sa: &mut SegmentArena,
    segment: SegId,
    free_areas: &mut Vec<FreeArea>,
    critical_conflict_threshold: f64,
) -> f64 {
    let mut first_possible_area_index: i32 = -1;
    let mut last_possible_area_index: i32 = -1;

    for (i, curr_area) in free_areas.iter().enumerate() {
        if curr_area.start_position > sa.segs[segment].end_position {
            break;
        } else if curr_area.end_position >= sa.segs[segment].start_position {
            if first_possible_area_index < 0 {
                first_possible_area_index = i as i32;
            }
            last_possible_area_index = i as i32;
        }
    }

    let mut split_position = center(
        sa.segs[segment].start_position,
        sa.segs[segment].end_position,
    );

    if first_possible_area_index >= 0 {
        let best_area_index = choose_best_area_index(
            sa,
            segment,
            free_areas,
            first_possible_area_index as usize,
            last_possible_area_index as usize,
        );
        let best = free_areas[best_area_index];
        split_position = center(best.start_position, best.end_position);
        use_area(free_areas, best_area_index, critical_conflict_threshold);
    }

    split_position
}

/// `chooseBestAreaIndex`: the best area between the two indices (inclusive).
fn choose_best_area_index(
    sa: &mut SegmentArena,
    segment: SegId,
    free_areas: &[FreeArea],
    from_index: usize,
    to_index: usize,
) -> usize {
    let mut best_area_index = from_index;

    if from_index < to_index {
        let (split_segment, split_partner) = sa.simulate_split(segment);

        let mut best_area = free_areas[best_area_index];
        let mut best_rating = rate_area(sa, segment, split_segment, split_partner, &best_area);

        for (i, &curr_area) in free_areas
            .iter()
            .enumerate()
            .take(to_index + 1)
            .skip(from_index + 1)
        {
            let curr_rating = rate_area(sa, segment, split_segment, split_partner, &curr_area);
            if is_better(&curr_area, &curr_rating, &best_area, &best_rating) {
                best_area = curr_area;
                best_rating = curr_rating;
                best_area_index = i;
            }
        }
    }

    best_area_index
}

/// `rateArea`: what would happen if the split segments were linked through `area`.
fn rate_area(
    sa: &mut SegmentArena,
    segment: SegId,
    split_segment: SegId,
    split_partner: SegId,
    area: &FreeArea,
) -> AreaRating {
    let area_centre = center(area.start_position, area.end_position);

    let out = &mut sa.segs[split_segment].outgoing_connection_coordinates;
    out.clear();
    out.push(area_centre);
    let inc = &mut sa.segs[split_partner].incoming_connection_coordinates;
    inc.clear();
    inc.push(area_centre);

    let mut rating = AreaRating {
        dependencies: 0,
        crossings: 0,
    };

    for d in sa.segs[segment].incoming_segment_dependencies.clone() {
        let other = sa.dep_source(d);
        update_considering_both_orderings(sa, &mut rating, split_segment, other);
        update_considering_both_orderings(sa, &mut rating, split_partner, other);
    }

    for d in sa.segs[segment].outgoing_segment_dependencies.clone() {
        let other = sa.dep_target(d);
        update_considering_both_orderings(sa, &mut rating, split_segment, other);
        update_considering_both_orderings(sa, &mut rating, split_partner, other);
    }

    rating.dependencies += 2;

    let split_by = sa.segs[segment].split_by.expect("splitBy");
    rating.crossings += count_crossings_for_single_ordering(sa, split_segment, split_by);
    rating.crossings += count_crossings_for_single_ordering(sa, split_by, split_partner);

    rating
}

/// `updateConsideringBothOrderings`.
fn update_considering_both_orderings(
    sa: &SegmentArena,
    rating: &mut AreaRating,
    s1: SegId,
    s2: SegId,
) {
    let crossings_s1_left_of_s2 = count_crossings_for_single_ordering(sa, s1, s2);
    let crossings_s2_left_of_s1 = count_crossings_for_single_ordering(sa, s2, s1);

    if crossings_s1_left_of_s2 == crossings_s2_left_of_s1 {
        if crossings_s1_left_of_s2 > 0 {
            rating.dependencies += 2;
            rating.crossings += crossings_s1_left_of_s2;
        }
    } else {
        rating.dependencies += 1;
        rating.crossings += crossings_s1_left_of_s2.min(crossings_s2_left_of_s1);
    }
}

/// `countCrossingsForSingleOrdering(left, right)`.
fn count_crossings_for_single_ordering(sa: &SegmentArena, left: SegId, right: SegId) -> i32 {
    let (l, r) = (&sa.segs[left], &sa.segs[right]);
    count_crossings(
        &l.outgoing_connection_coordinates,
        r.start_position,
        r.end_position,
    ) + count_crossings(
        &r.incoming_connection_coordinates,
        l.start_position,
        l.end_position,
    )
}

/// `isBetter`.
fn is_better(
    curr_area: &FreeArea,
    curr_rating: &AreaRating,
    best_area: &FreeArea,
    best_rating: &AreaRating,
) -> bool {
    // Crossings first, then dependencies, then the area size.
    curr_rating.crossings < best_rating.crossings
        || (curr_rating.crossings == best_rating.crossings
            && (curr_rating.dependencies < best_rating.dependencies
                || (curr_rating.dependencies == best_rating.dependencies
                    && curr_area.size > best_area.size)))
}

/// `useArea`: the used area falls into two parts that may still be usable.
fn use_area(
    free_areas: &mut Vec<FreeArea>,
    used_area_index: usize,
    critical_conflict_threshold: f64,
) {
    let old_area = free_areas.remove(used_area_index);

    if old_area.size / 2.0 >= critical_conflict_threshold {
        let mut insert_index = used_area_index;
        let old_area_centre = center(old_area.start_position, old_area.end_position);

        let new_end1 = old_area_centre - critical_conflict_threshold;
        if old_area.start_position <= old_area_centre - critical_conflict_threshold {
            free_areas.insert(
                insert_index,
                FreeArea::new(old_area.start_position, new_end1),
            );
            insert_index += 1;
        }

        let new_start2 = old_area_centre + critical_conflict_threshold;
        if new_start2 <= old_area.end_position {
            free_areas.insert(
                insert_index,
                FreeArea::new(new_start2, old_area.end_position),
            );
        }
    }
}

/// `center(p1, p2)`.
fn center(p1: f64, p2: f64) -> f64 {
    (p1 + p2) / 2.0
}
