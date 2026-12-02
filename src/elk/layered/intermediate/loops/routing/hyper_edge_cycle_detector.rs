//! A private copy of the parts of `HyperEdgeSegment`,
//! `HyperEdgeSegmentDependency`, `HyperEdgeCycleDetector` and
//! `OrthogonalRoutingGenerator.breakNonCriticalCycles` that the self loop
//! routing slot assigner uses. Only regular dependencies exist here.

use std::collections::VecDeque;

use crate::elk::random::JavaRandom;

/// `HyperEdgeSegment` (the fields the slot assigner uses).
#[derive(Clone, Debug, Default)]
pub(crate) struct Segment {
    pub mark: i32,
    pub in_weight: i32,
    pub out_weight: i32,
    pub critical_in_weight: i32,
    pub critical_out_weight: i32,
    pub routing_slot: i32,
    /// Dependency indices, in list order.
    pub outgoing: Vec<usize>,
    pub incoming: Vec<usize>,
}

/// `HyperEdgeSegmentDependency` (always `REGULAR`).
#[derive(Clone, Debug)]
pub(crate) struct Dependency {
    pub source: Option<usize>,
    pub target: Option<usize>,
    pub weight: i32,
}

/// The segments and dependencies of a crossing graph.
#[derive(Clone, Debug, Default)]
pub(crate) struct SegmentGraph {
    pub segments: Vec<Segment>,
    pub deps: Vec<Dependency>,
}

impl SegmentGraph {
    /// `new HyperEdgeSegment(null)`.
    pub fn add_segment(&mut self) -> usize {
        self.segments.push(Segment::default());
        self.segments.len() - 1
    }

    /// `HyperEdgeSegmentDependency.createAndAddRegular(source, target, weight)`.
    pub fn create_and_add_regular(&mut self, source: usize, target: usize, weight: i32) -> usize {
        let d = self.deps.len();
        self.deps.push(Dependency {
            source: None,
            target: None,
            weight,
        });
        self.set_source(d, Some(source));
        self.set_target(d, Some(target));
        d
    }

    fn set_source(&mut self, d: usize, s: Option<usize>) {
        if let Some(old) = self.deps[d].source {
            let list = &mut self.segments[old].outgoing;
            if let Some(i) = list.iter().position(|&x| x == d) {
                list.remove(i);
            }
        }
        self.deps[d].source = s;
        if let Some(s) = s {
            self.segments[s].outgoing.push(d);
        }
    }

    fn set_target(&mut self, d: usize, t: Option<usize>) {
        if let Some(old) = self.deps[d].target {
            let list = &mut self.segments[old].incoming;
            if let Some(i) = list.iter().position(|&x| x == d) {
                list.remove(i);
            }
        }
        self.deps[d].target = t;
        if let Some(t) = t {
            self.segments[t].incoming.push(d);
        }
    }

    /// `HyperEdgeSegmentDependency.remove()`.
    fn remove_dep(&mut self, d: usize) {
        self.set_source(d, None);
        self.set_target(d, None);
    }

    /// `HyperEdgeSegmentDependency.reverse()`.
    fn reverse_dep(&mut self, d: usize) {
        let (s, t) = (self.deps[d].source, self.deps[d].target);
        self.set_source(d, t);
        self.set_target(d, s);
    }

    /// `OrthogonalRoutingGenerator.breakNonCriticalCycles(edgeSegments, random)`.
    pub fn break_non_critical_cycles(&mut self, random: &mut JavaRandom) {
        let cycle_deps = self.detect_cycles(random);
        for d in cycle_deps {
            if self.deps[d].weight == 0 {
                self.remove_dep(d);
            } else {
                self.reverse_dep(d);
            }
        }
    }

    /// `HyperEdgeCycleDetector.detectCycles(segments, false, random)`.
    fn detect_cycles(&mut self, random: &mut JavaRandom) -> Vec<usize> {
        let mut result = Vec::new();
        let mut sources = VecDeque::new();
        let mut sinks = VecDeque::new();
        self.initialize(&mut sources, &mut sinks);
        self.compute_linear_ordering_marks(&mut sources, &mut sinks, random);
        for s in 0..self.segments.len() {
            for &d in &self.segments[s].outgoing {
                let t = self.deps[d].target.expect("target");
                if self.segments[s].mark > self.segments[t].mark {
                    result.push(d);
                }
            }
        }
        result
    }

    fn initialize(&mut self, sources: &mut VecDeque<usize>, sinks: &mut VecDeque<usize>) {
        let mut next_mark = -1;
        for s in 0..self.segments.len() {
            self.segments[s].mark = next_mark;
            next_mark -= 1;
            // No critical dependencies exist here.
            let in_weight: i32 = self.segments[s]
                .incoming
                .iter()
                .map(|&d| self.deps[d].weight)
                .sum();
            let out_weight: i32 = self.segments[s]
                .outgoing
                .iter()
                .map(|&d| self.deps[d].weight)
                .sum();
            let seg = &mut self.segments[s];
            seg.in_weight = in_weight;
            seg.critical_in_weight = 0;
            seg.out_weight = out_weight;
            seg.critical_out_weight = 0;
            if out_weight == 0 {
                sinks.push_back(s);
            } else if in_weight == 0 {
                sources.push_back(s);
            }
        }
    }

    fn compute_linear_ordering_marks(
        &mut self,
        sources: &mut VecDeque<usize>,
        sinks: &mut VecDeque<usize>,
        random: &mut JavaRandom,
    ) {
        // A TreeSet ordered by mark; marks of unprocessed segments do not
        // change while they are in the set.
        let mut unprocessed: Vec<usize> = (0..self.segments.len()).collect();
        unprocessed.sort_by_key(|&s| self.segments[s].mark);
        let mut max_segments: Vec<usize> = Vec::new();
        let mark_base = self.segments.len() as i32;
        let mut next_sink_mark = mark_base - 1;
        let mut next_source_mark = mark_base + 1;

        let remove = |u: &mut Vec<usize>, s: usize| {
            if let Some(i) = u.iter().position(|&x| x == s) {
                u.remove(i);
            }
        };

        while !unprocessed.is_empty() {
            while let Some(sink) = sinks.pop_front() {
                remove(&mut unprocessed, sink);
                self.segments[sink].mark = next_sink_mark;
                next_sink_mark -= 1;
                self.update_neighbors(sink, sources, sinks);
            }
            while let Some(source) = sources.pop_front() {
                remove(&mut unprocessed, source);
                self.segments[source].mark = next_source_mark;
                next_source_mark += 1;
                self.update_neighbors(source, sources, sinks);
            }
            let mut max_outflow = i32::MIN;
            for &s in &unprocessed {
                let seg = &self.segments[s];
                if seg.critical_out_weight > 0 && seg.critical_in_weight <= 0 {
                    max_segments.clear();
                    max_segments.push(s);
                    break;
                }
                let outflow = seg.out_weight - seg.in_weight;
                if outflow >= max_outflow {
                    if outflow > max_outflow {
                        max_segments.clear();
                        max_outflow = outflow;
                    }
                    max_segments.push(s);
                }
            }
            if !max_segments.is_empty() {
                let max_node =
                    max_segments[random.next_int_bounded(max_segments.len() as i32) as usize];
                remove(&mut unprocessed, max_node);
                self.segments[max_node].mark = next_source_mark;
                next_source_mark += 1;
                self.update_neighbors(max_node, sources, sinks);
                max_segments.clear();
            }
        }

        let shift_base = self.segments.len() as i32 + 1;
        for seg in &mut self.segments {
            if seg.mark < mark_base {
                seg.mark += shift_base;
            }
        }
    }

    fn update_neighbors(
        &mut self,
        node: usize,
        sources: &mut VecDeque<usize>,
        sinks: &mut VecDeque<usize>,
    ) {
        for i in 0..self.segments[node].outgoing.len() {
            let d = self.segments[node].outgoing[i];
            let (t, w) = (self.deps[d].target.expect("target"), self.deps[d].weight);
            let target = &mut self.segments[t];
            if target.mark < 0 && w > 0 {
                target.in_weight -= w;
                if target.in_weight <= 0 && target.out_weight > 0 {
                    sources.push_back(t);
                }
            }
        }
        for i in 0..self.segments[node].incoming.len() {
            let d = self.segments[node].incoming[i];
            let (s, w) = (self.deps[d].source.expect("source"), self.deps[d].weight);
            let source = &mut self.segments[s];
            if source.mark < 0 && w > 0 {
                source.out_weight -= w;
                if source.out_weight <= 0 && source.in_weight > 0 {
                    sinks.push_back(s);
                }
            }
        }
    }
}
