//! `HyperEdgeCycleDetector`: finds dependencies whose reversal or removal
//! makes the hyperedge segment dependency graph acyclic.

use super::hyper_edge_segment::{SegId, SegmentArena};
use super::hyper_edge_segment_dependency::{DepId, DependencyType};
use crate::elk::random::JavaRandom;

/// `detectCycles(segments, criticalOnly, random)`: the dependencies whose
/// removal or reversal makes the graph acyclic. With `critical_only`, only
/// critical dependencies are considered; otherwise critical dependencies are
/// never returned.
pub(crate) fn detect_cycles(
    sa: &mut SegmentArena,
    segments: &[SegId],
    critical_only: bool,
    random: &mut Option<JavaRandom>,
) -> Vec<DepId> {
    let mut result = Vec::new();
    let mut sources: Vec<SegId> = Vec::new();
    let mut sinks: Vec<SegId> = Vec::new();

    initialize(sa, segments, &mut sources, &mut sinks, critical_only);
    compute_linear_ordering_marks(sa, segments, sources, sinks, critical_only, random);

    for &source in segments {
        for &d in &sa.segs[source].outgoing_segment_dependencies {
            let dep = &sa.deps[d];
            if (!critical_only || dep.ty == DependencyType::Critical)
                && sa.segs[source].mark > sa.segs[sa.dep_target(d)].mark
            {
                result.push(d);
            }
        }
    }
    result
}

/// `initialize`: marks the segments from -1 to -n, sets their weights and
/// collects sources and sinks.
fn initialize(
    sa: &mut SegmentArena,
    segments: &[SegId],
    sources: &mut Vec<SegId>,
    sinks: &mut Vec<SegId>,
    critical_only: bool,
) {
    let mut next_mark = -1;
    for &s in segments {
        sa.segs[s].mark = next_mark;
        next_mark -= 1;

        let sum = |deps: &[DepId], critical: bool| -> i32 {
            deps.iter()
                .filter(|&&d| !critical || sa.deps[d].ty == DependencyType::Critical)
                .map(|&d| sa.deps[d].weight)
                .sum()
        };
        let seg = &sa.segs[s];
        let critical_in_weight = sum(&seg.incoming_segment_dependencies, true);
        let critical_out_weight = sum(&seg.outgoing_segment_dependencies, true);
        let mut in_weight = critical_in_weight;
        let mut out_weight = critical_out_weight;
        if !critical_only {
            in_weight = sum(&seg.incoming_segment_dependencies, false);
            out_weight = sum(&seg.outgoing_segment_dependencies, false);
        }

        let seg = &mut sa.segs[s];
        seg.in_dep_weight = in_weight;
        seg.critical_in_dep_weight = critical_in_weight;
        seg.out_dep_weight = out_weight;
        seg.critical_out_dep_weight = critical_out_weight;

        if out_weight == 0 {
            sinks.push(s);
        } else if in_weight == 0 {
            sources.push(s);
        }
    }
}

/// `TreeSet.remove`: removes the element whose mark equals `s`'s mark.
fn tree_remove(sa: &SegmentArena, unprocessed: &mut Vec<SegId>, s: SegId) {
    let mark = sa.segs[s].mark;
    if let Some(i) = unprocessed.iter().position(|&x| sa.segs[x].mark == mark) {
        unprocessed.remove(i);
    }
}

/// `computeLinearOrderingMarks`: distinct marks from a linear ordering, sinks
/// getting higher marks than sources.
fn compute_linear_ordering_marks(
    sa: &mut SegmentArena,
    segments: &[SegId],
    mut sources: Vec<SegId>,
    mut sinks: Vec<SegId>,
    critical_only: bool,
    random: &mut Option<JavaRandom>,
) {
    // A TreeSet ordered by mark; the marks of its elements do not change
    // while they are in it.
    let mut unprocessed: Vec<SegId> = segments.to_vec();
    unprocessed.sort_by_key(|&s| sa.segs[s].mark);
    let mut max_segments: Vec<SegId> = Vec::new();

    let mark_base = segments.len() as i32;
    let mut next_sink_mark = mark_base - 1;
    let mut next_source_mark = mark_base + 1;

    while !unprocessed.is_empty() {
        while !sinks.is_empty() {
            let sink = sinks.remove(0);
            tree_remove(sa, &mut unprocessed, sink);
            sa.segs[sink].mark = next_sink_mark;
            next_sink_mark -= 1;
            update_neighbors(sa, sink, &mut sources, &mut sinks, critical_only);
        }

        while !sources.is_empty() {
            let source = sources.remove(0);
            tree_remove(sa, &mut unprocessed, source);
            sa.segs[source].mark = next_source_mark;
            next_source_mark += 1;
            update_neighbors(sa, source, &mut sources, &mut sinks, critical_only);
        }

        let mut max_outflow = i32::MIN;
        for &s in &unprocessed {
            let seg = &sa.segs[s];
            if !critical_only && seg.critical_out_dep_weight > 0 && seg.critical_in_dep_weight <= 0
            {
                max_segments.clear();
                max_segments.push(s);
                break;
            }

            let outflow = seg.out_dep_weight - seg.in_dep_weight;
            if outflow >= max_outflow {
                if outflow > max_outflow {
                    max_segments.clear();
                    max_outflow = outflow;
                }
                max_segments.push(s);
            }
        }

        if !max_segments.is_empty() {
            let max_node = max_segments[random
                .as_mut()
                .expect("random")
                .next_int_bounded(max_segments.len() as i32)
                as usize];
            tree_remove(sa, &mut unprocessed, max_node);
            sa.segs[max_node].mark = next_source_mark;
            next_source_mark += 1;
            update_neighbors(sa, max_node, &mut sources, &mut sinks, critical_only);
            max_segments.clear();
        }
    }

    let shift_base = segments.len() as i32 + 1;
    for &s in segments {
        if sa.segs[s].mark < mark_base {
            sa.segs[s].mark += shift_base;
        }
    }
}

/// `updateNeighbors`: updates the weights of `node`'s neighbors as if it was
/// removed, collecting new sources and sinks.
fn update_neighbors(
    sa: &mut SegmentArena,
    node: SegId,
    sources: &mut Vec<SegId>,
    sinks: &mut Vec<SegId>,
    critical_only: bool,
) {
    for d in sa.segs[node].outgoing_segment_dependencies.clone() {
        let (ty, weight) = (sa.deps[d].ty, sa.deps[d].weight);
        if !critical_only || ty == DependencyType::Critical {
            let target = sa.dep_target(d);
            let t = &mut sa.segs[target];
            if t.mark < 0 && weight > 0 {
                t.in_dep_weight -= weight;
                if ty == DependencyType::Critical {
                    t.critical_in_dep_weight -= weight;
                }
                if t.in_dep_weight <= 0 && t.out_dep_weight > 0 {
                    sources.push(target);
                }
            }
        }
    }

    for d in sa.segs[node].incoming_segment_dependencies.clone() {
        let (ty, weight) = (sa.deps[d].ty, sa.deps[d].weight);
        if !critical_only || ty == DependencyType::Critical {
            let source = sa.dep_source(d);
            let s = &mut sa.segs[source];
            if s.mark < 0 && weight > 0 {
                s.out_dep_weight -= weight;
                if ty == DependencyType::Critical {
                    s.critical_out_dep_weight -= weight;
                }
                if s.out_dep_weight <= 0 && s.in_dep_weight > 0 {
                    sinks.push(source);
                }
            }
        }
    }
}
