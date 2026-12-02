//! `OrthogonalRoutingGenerator`: creates orthogonal bend points for the edges
//! between two layers (after Sander's hyperedge routing), in any of the
//! routing directions.

use std::collections::HashMap;

use super::direction::base_routing_direction_strategy::BaseRoutingDirectionStrategy;
use super::direction::routing_direction::RoutingDirection;
use super::hyper_edge_cycle_detector::detect_cycles;
use super::hyper_edge_segment::{java_min, SegId, SegmentArena};
use super::hyper_edge_segment_splitter::split_segments;
use crate::elk::layered::graph::{Arena, GraphId, NodeId, PortId};
use crate::elk::layered::options::{PortSide, PortType};
use crate::elk::layered::props::Random;
use crate::elk::random::JavaRandom;

/// Differences below this tolerance are treated as zero.
pub(crate) const TOLERANCE: f64 = 1e-3;
/// Returned by the conflict counting when a critical conflict is found.
const CRITICAL_CONFLICTS_DETECTED: i32 = -1;
/// Edge spacing factor giving the conflict threshold.
const CONFLICT_THRESHOLD_FACTOR: f64 = 0.5;
/// Factor giving the critical conflict threshold.
const CRITICAL_CONFLICT_THRESHOLD_FACTOR: f64 = 0.2;
/// Weight penalty for (non-critical) conflicts.
const CONFLICT_PENALTY: i32 = 1;
/// Weight penalty for crossings.
const CROSSING_PENALTY: i32 = 16;

/// `OrthogonalRoutingGenerator`.
#[derive(Clone, Debug)]
pub(crate) struct OrthogonalRoutingGenerator {
    routing_strategy: BaseRoutingDirectionStrategy,
    edge_spacing: f64,
    /// Horizontal segments closer than this are in conflict.
    conflict_threshold: f64,
    /// Horizontal segments closer than this overlap (per pair of layers).
    critical_conflict_threshold: f64,
}

impl OrthogonalRoutingGenerator {
    /// `new OrthogonalRoutingGenerator(direction, edgeSpacing, debugPrefix)`.
    pub fn new(direction: RoutingDirection, edge_spacing: f64) -> Self {
        OrthogonalRoutingGenerator {
            routing_strategy: BaseRoutingDirectionStrategy::for_routing_direction(direction),
            edge_spacing,
            conflict_threshold: CONFLICT_THRESHOLD_FACTOR * edge_spacing,
            critical_conflict_threshold: 0.0,
        }
    }

    /// `routeEdges(...)`: routes the edges between the two node lists (either
    /// may be absent) and returns the number of routing slots used.
    pub fn route_edges(
        &mut self,
        a: &mut Arena,
        layered_graph: GraphId,
        source_layer_nodes: Option<&[NodeId]>,
        target_layer_nodes: Option<&[NodeId]>,
        start_pos: f64,
    ) -> i32 {
        let mut sa = SegmentArena::default();
        let mut port_to_edge_segment_map: HashMap<PortId, SegId> = HashMap::new();
        let mut edge_segments: Vec<SegId> = Vec::new();

        self.create_hyper_edge_segments(
            a,
            &mut sa,
            source_layer_nodes,
            self.routing_strategy.get_source_port_side(),
            &mut edge_segments,
            &mut port_to_edge_segment_map,
        );
        self.create_hyper_edge_segments(
            a,
            &mut sa,
            target_layer_nodes,
            self.routing_strategy.get_target_port_side(),
            &mut edge_segments,
            &mut port_to_edge_segment_map,
        );

        self.critical_conflict_threshold = CRITICAL_CONFLICT_THRESHOLD_FACTOR
            * minimum_horizontal_segment_distance(&sa, &edge_segments);

        let mut critical_dependency_count = 0;
        for first_idx in 0..edge_segments.len().saturating_sub(1) {
            let first = edge_segments[first_idx];
            for &second in &edge_segments[first_idx + 1..] {
                critical_dependency_count +=
                    self.create_dependency_if_necessary(&mut sa, first, second);
            }
        }

        let mut random = a[layered_graph].props.get::<Random>();
        if critical_dependency_count >= 2 {
            self.break_critical_cycles(&mut sa, &mut edge_segments, &mut random);
        }
        break_non_critical_cycles(&mut sa, &edge_segments, &mut random);
        if random.is_some() {
            a[layered_graph].props.set::<Random>(random);
        }

        topological_numbering(&mut sa, &edge_segments);

        let mut rank_count = -1;
        for &node in &edge_segments {
            let seg = &sa.segs[node];
            if (seg.start_position - seg.end_position).abs() < TOLERANCE {
                continue;
            }
            rank_count = rank_count.max(seg.routing_slot);
            self.routing_strategy
                .calculate_bend_points(a, &sa, node, start_pos, self.edge_spacing);
        }

        self.routing_strategy.clear_created_junction_points();
        rank_count + 1
    }

    /// `createHyperEdgeSegments`: segments for the output ports on `port_side`.
    fn create_hyper_edge_segments(
        &self,
        a: &Arena,
        sa: &mut SegmentArena,
        nodes: Option<&[NodeId]>,
        port_side: PortSide,
        hyper_edges: &mut Vec<SegId>,
        port_to_hyper_edge_segment_map: &mut HashMap<PortId, SegId>,
    ) {
        let Some(nodes) = nodes else {
            return;
        };
        for &node in nodes {
            for port in a.ports_of_type_on_side(node, PortType::Output, port_side) {
                if !port_to_hyper_edge_segment_map.contains_key(&port) {
                    let hyper_edge = sa.new_segment(self.routing_strategy.direction);
                    hyper_edges.push(hyper_edge);
                    sa.add_port_positions(a, hyper_edge, port, port_to_hyper_edge_segment_map);
                }
            }
        }
    }

    /// `createDependencyIfNecessary(he1, he2)`: returns the number of critical
    /// dependencies added.
    pub fn create_dependency_if_necessary(
        &self,
        sa: &mut SegmentArena,
        he1: SegId,
        he2: SegId,
    ) -> i32 {
        let (s1, s2) = (&sa.segs[he1], &sa.segs[he2]);
        if (s1.start_position - s1.end_position).abs() < TOLERANCE
            || (s2.start_position - s2.end_position).abs() < TOLERANCE
        {
            return 0;
        }

        let conflicts1 = self.count_conflicts(
            &s1.outgoing_connection_coordinates,
            &s2.incoming_connection_coordinates,
        );
        let conflicts2 = self.count_conflicts(
            &s2.outgoing_connection_coordinates,
            &s1.incoming_connection_coordinates,
        );

        let critical_conflicts_detected =
            conflicts1 == CRITICAL_CONFLICTS_DETECTED || conflicts2 == CRITICAL_CONFLICTS_DETECTED;
        let mut critical_dependency_count = 0;

        if critical_conflicts_detected {
            if conflicts1 == CRITICAL_CONFLICTS_DETECTED {
                sa.create_and_add_critical(he2, he1);
                critical_dependency_count += 1;
            }
            if conflicts2 == CRITICAL_CONFLICTS_DETECTED {
                sa.create_and_add_critical(he1, he2);
                critical_dependency_count += 1;
            }
        } else {
            let mut crossings1 = count_crossings(
                &s1.outgoing_connection_coordinates,
                s2.start_position,
                s2.end_position,
            );
            crossings1 += count_crossings(
                &s2.incoming_connection_coordinates,
                s1.start_position,
                s1.end_position,
            );
            let mut crossings2 = count_crossings(
                &s2.outgoing_connection_coordinates,
                s1.start_position,
                s1.end_position,
            );
            crossings2 += count_crossings(
                &s1.incoming_connection_coordinates,
                s2.start_position,
                s2.end_position,
            );

            let dep_value1 = CONFLICT_PENALTY * conflicts1 + CROSSING_PENALTY * crossings1;
            let dep_value2 = CONFLICT_PENALTY * conflicts2 + CROSSING_PENALTY * crossings2;

            if dep_value1 < dep_value2 {
                sa.create_and_add_regular(he1, he2, dep_value2 - dep_value1);
            } else if dep_value1 > dep_value2 {
                sa.create_and_add_regular(he2, he1, dep_value1 - dep_value2);
            } else if dep_value1 > 0 && dep_value2 > 0 {
                sa.create_and_add_regular(he1, he2, 0);
                sa.create_and_add_regular(he2, he1, 0);
            }
        }

        critical_dependency_count
    }

    /// `countConflicts(posis1, posis2)`: the number of close positions, or
    /// [`CRITICAL_CONFLICTS_DETECTED`].
    fn count_conflicts(&self, posis1: &[f64], posis2: &[f64]) -> i32 {
        let mut conflicts = 0;

        if !posis1.is_empty() && !posis2.is_empty() {
            let (mut i1, mut i2) = (0, 0);
            let mut pos1 = posis1[0];
            let mut pos2 = posis2[0];
            loop {
                if pos1 > pos2 - self.critical_conflict_threshold
                    && pos1 < pos2 + self.critical_conflict_threshold
                {
                    return CRITICAL_CONFLICTS_DETECTED;
                } else if pos1 > pos2 - self.conflict_threshold
                    && pos1 < pos2 + self.conflict_threshold
                {
                    conflicts += 1;
                }

                if pos1 <= pos2 && i1 + 1 < posis1.len() {
                    i1 += 1;
                    pos1 = posis1[i1];
                } else if pos2 <= pos1 && i2 + 1 < posis2.len() {
                    i2 += 1;
                    pos2 = posis2[i2];
                } else {
                    break;
                }
            }
        }

        conflicts
    }

    /// `breakCriticalCycles`: splits segments to break critical cycles.
    fn break_critical_cycles(
        &self,
        sa: &mut SegmentArena,
        edge_segments: &mut Vec<SegId>,
        random: &mut Option<JavaRandom>,
    ) {
        let cycle_dependencies = detect_cycles(sa, edge_segments, true, random);
        split_segments(
            self,
            sa,
            &cycle_dependencies,
            edge_segments,
            self.critical_conflict_threshold,
        );
    }
}

/// `minimumHorizontalSegmentDistance`: the minimum distance between adjacent
/// source connections and between adjacent target connections.
fn minimum_horizontal_segment_distance(sa: &SegmentArena, edge_segments: &[SegId]) -> f64 {
    let min_incoming = minimum_difference(
        edge_segments
            .iter()
            .flat_map(|&s| sa.segs[s].incoming_connection_coordinates.iter().copied())
            .collect(),
    );
    let min_outgoing = minimum_difference(
        edge_segments
            .iter()
            .flat_map(|&s| sa.segs[s].outgoing_connection_coordinates.iter().copied())
            .collect(),
    );
    java_min(min_incoming, min_outgoing)
}

/// `minimumDifference`: the smallest difference between two of the numbers,
/// or `Double.MAX_VALUE`.
fn minimum_difference(mut numbers: Vec<f64>) -> f64 {
    numbers.sort_by(f64::total_cmp);
    numbers.dedup_by(|a, b| a.to_bits() == b.to_bits());

    let mut min_difference = f64::MAX;
    for w in numbers.windows(2) {
        min_difference = java_min(min_difference, w[1] - w[0]);
    }
    min_difference
}

/// `countCrossings(posis, start, end)`: the positions within `[start, end]`.
pub(crate) fn count_crossings(posis: &[f64], start: f64, end: f64) -> i32 {
    let mut crossings = 0;
    for &pos in posis {
        if pos > end {
            break;
        } else if pos >= start {
            crossings += 1;
        }
    }
    crossings
}

/// `breakNonCriticalCycles`: removes or reverses non-critical dependencies
/// to make the dependency graph acyclic (also used by self-loop routing).
pub(crate) fn break_non_critical_cycles(
    sa: &mut SegmentArena,
    edge_segments: &[SegId],
    random: &mut Option<JavaRandom>,
) {
    let cycle_dependencies = detect_cycles(sa, edge_segments, false, random);
    for d in cycle_dependencies {
        if sa.deps[d].weight == 0 {
            sa.remove_dependency(d);
        } else {
            sa.reverse_dependency(d);
        }
    }
}

/// `topologicalNumbering`: assigns routing slots.
fn topological_numbering(sa: &mut SegmentArena, segments: &[SegId]) {
    let mut sources: Vec<SegId> = Vec::new();
    let mut rightward_targets: Vec<SegId> = Vec::new();
    for &node in segments {
        let seg = &mut sa.segs[node];
        seg.in_dep_weight = seg.incoming_segment_dependencies.len() as i32;
        seg.out_dep_weight = seg.outgoing_segment_dependencies.len() as i32;
        if seg.in_dep_weight == 0 {
            sources.push(node);
        }
        if seg.out_dep_weight == 0 && seg.incoming_connection_coordinates.is_empty() {
            rightward_targets.push(node);
        }
    }

    let mut max_rank = -1;

    while !sources.is_empty() {
        let node = sources.remove(0);
        for d in sa.segs[node].outgoing_segment_dependencies.clone() {
            let target = sa.dep_target(d);
            let node_slot = sa.segs[node].routing_slot;
            let t = &mut sa.segs[target];
            t.routing_slot = t.routing_slot.max(node_slot + 1);
            max_rank = max_rank.max(t.routing_slot);
            t.in_dep_weight -= 1;
            if t.in_dep_weight == 0 {
                sources.push(target);
            }
        }
    }

    if max_rank > -1 {
        for &node in &rightward_targets {
            sa.segs[node].routing_slot = max_rank;
        }

        while !rightward_targets.is_empty() {
            let node = rightward_targets.remove(0);
            for d in sa.segs[node].incoming_segment_dependencies.clone() {
                let source = sa.dep_source(d);
                if !sa.segs[source].incoming_connection_coordinates.is_empty() {
                    continue;
                }
                let node_slot = sa.segs[node].routing_slot;
                let s = &mut sa.segs[source];
                s.routing_slot = s.routing_slot.min(node_slot - 1);
                s.out_dep_weight -= 1;
                if s.out_dep_weight == 0 {
                    rightward_targets.push(source);
                }
            }
        }
    }
}
