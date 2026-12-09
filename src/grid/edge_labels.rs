//! `grid/edgeLabels.ts`: edge labels become measured helper nodes before the
//! layout ([`prepare_grid_layout`]), and are placed on their routed edges
//! after it ([`position_grid_edge_labels`]), rerouting edges around them
//! when needed.

use std::collections::HashMap;

use super::geom::*;
use super::label_spacing::{
    grid_label_required_segment_length, GRID_EDGE_END_MARKER_CLEARANCE, GRID_LABEL_CLEARANCE,
};
use super::placement::compare_code_units;
use super::types::*;
use crate::dagre::mermaid::js_round;
use crate::dagre::v8_sort;
use crate::elk::mermaid::{Edge, LayoutData, Node, P};

const LABEL_CLEARANCE: f64 = GRID_LABEL_CLEARANCE;
const LABEL_GUTTER: f64 = 14.0;
const LABEL_GUTTER_STEP: f64 = 18.0;
const MAX_GUTTER_STEPS: usize = 16;
const MAX_DETOUR_LINE_CANDIDATES: usize = 128;
const MAX_DETOUR_CENTER_CANDIDATES: usize = 64;
const DEFAULT_MAX_INDEX_WORK: u64 = 2_000_000;
const EDGE_END_MARKER_CLEARANCE: f64 = GRID_EDGE_END_MARKER_CLEARANCE;
const LABEL_EPSILON: f64 = 1e-6;
const MIN_SELF_PARALLEL_GAP: f64 = 7.0;
const MIN_SELF_PARALLEL_OVERLAP: f64 = 8.0;

fn normalize(points: &[P]) -> (Vec<P>, Vec<Segment>) {
    normalize_polyline(points, LABEL_EPSILON)
}

fn normalized_points(points: &[P]) -> Vec<P> {
    normalize(points).0
}

#[derive(Clone, Copy, Debug)]
struct Interval {
    start: f64,
    end: f64,
}

#[derive(Clone, Copy, Debug)]
struct PlacedLabel {
    edge: usize,
    node: usize,
    center: P,
    rect: Rect,
}

#[derive(Clone, Copy, Debug)]
struct SegmentCandidate {
    segment: Segment,
    segment_index: usize,
    order: usize,
}

/// `EdgePointOverrides`: points by edge, in insertion order.
#[derive(Clone, Debug, Default)]
struct Overrides(Vec<(usize, Vec<P>)>);

impl Overrides {
    fn get(&self, edge: usize) -> Option<&Vec<P>> {
        self.0.iter().find(|(e, _)| *e == edge).map(|(_, p)| p)
    }
    fn has(&self, edge: usize) -> bool {
        self.0.iter().any(|(e, _)| *e == edge)
    }
    fn set(&mut self, edge: usize, points: Vec<P>) {
        match self.0.iter_mut().find(|(e, _)| *e == edge) {
            Some(entry) => entry.1 = points,
            None => self.0.push((edge, points)),
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Bounds {
    left: f64,
    right: f64,
    top: f64,
    bottom: f64,
}

fn range_overlap_length(a0: f64, a1: f64, b0: f64, b1: f64) -> f64 {
    let start = a0.min(a1).max(b0.min(b1));
    let end = a0.max(a1).min(b0.max(b1));
    (end - start).max(0.0)
}

/// `polylineHasSelfConflict`.
fn polyline_has_self_conflict(points: &[P]) -> bool {
    let (_, segments) = normalize(points);
    for (i, first) in segments.iter().enumerate() {
        for second in segments.iter().skip(i + 2) {
            if segments_cross(first, second) {
                return true;
            }
            if first.o != second.o || first.o == Ori::Z {
                continue;
            }
            let horizontal = first.o == Ori::H;
            let same_axis = if horizontal {
                (first.a.y - second.a.y).abs() <= LABEL_EPSILON
            } else {
                (first.a.x - second.a.x).abs() <= LABEL_EPSILON
            };
            let overlap = if horizontal {
                range_overlap_length(first.a.x, first.b.x, second.a.x, second.b.x)
            } else {
                range_overlap_length(first.a.y, first.b.y, second.a.y, second.b.y)
            };
            if same_axis && overlap > LABEL_EPSILON {
                return true;
            }
            let gap = if horizontal {
                (first.a.y - second.a.y).abs()
            } else {
                (first.a.x - second.a.x).abs()
            };
            if !same_axis && gap < MIN_SELF_PARALLEL_GAP && overlap >= MIN_SELF_PARALLEL_OVERLAP {
                return true;
            }
        }
    }
    false
}

/// What can end the placement search early.
enum Abort {
    /// `LabelIndexWorkLimitError`.
    WorkLimit,
    /// `LabelPlacementSearchExhaustedError`.
    Exhausted,
    Grid(GridError),
}

type Res<T> = Result<T, Abort>;

/// `LabelIndexWorkBudget`.
struct WorkBudget {
    used: u64,
    limit: u64,
}

impl WorkBudget {
    fn charge(&mut self, units: u64) -> Res<()> {
        if units == 0 {
            return Ok(());
        }
        if self.used + units > self.limit {
            return Err(Abort::WorkLimit);
        }
        self.used += units;
        Ok(())
    }
}

struct IndexEntry<T> {
    id: String,
    bounds: Bounds,
    data: T,
}

/// `CompressedBoundsIndex`: entries by id, swept in `left` order.
struct BoundsIndex<T: Copy> {
    entries: Vec<Option<IndexEntry<T>>>,
    by_id: HashMap<String, usize>,
    sorted: Vec<usize>,
    dirty: bool,
}

impl<T: Copy> BoundsIndex<T> {
    fn new() -> Self {
        BoundsIndex {
            entries: Vec::new(),
            by_id: HashMap::new(),
            sorted: Vec::new(),
            dirty: false,
        }
    }

    fn upsert(&mut self, id: String, bounds: Bounds, data: T) {
        self.dirty = true;
        if let Some(&slot) = self.by_id.get(&id) {
            self.entries[slot] = Some(IndexEntry { id, bounds, data });
            return;
        }
        self.by_id.insert(id.clone(), self.entries.len());
        self.entries.push(Some(IndexEntry { id, bounds, data }));
    }

    fn remove(&mut self, id: &str) {
        if let Some(slot) = self.by_id.remove(id) {
            self.entries[slot] = None;
            self.dirty = true;
        }
    }

    fn query(&mut self, bounds: &Bounds, budget: &mut WorkBudget, out: &mut Vec<T>) -> Res<()> {
        if self.dirty {
            let count = self.by_id.len() as u64;
            let log = ((count + 1) as f64).log2().ceil().max(1.0) as u64;
            budget.charge(count * log)?;
            self.sorted.clear();
            self.sorted.extend(
                self.entries
                    .iter()
                    .enumerate()
                    .filter(|(_, e)| e.is_some())
                    .map(|(i, _)| i),
            );
            let entries = &self.entries;
            self.sorted.sort_by(|&a, &b| {
                let (a, b) = (entries[a].as_ref().unwrap(), entries[b].as_ref().unwrap());
                a.bounds
                    .left
                    .partial_cmp(&b.bounds.left)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then_with(|| compare_code_units(&a.id, &b.id))
            });
            self.dirty = false;
        }
        for &slot in &self.sorted {
            budget.charge(1)?;
            let entry = self.entries[slot].as_ref().unwrap();
            if entry.bounds.left > bounds.right {
                break;
            }
            if bounds_overlap(&entry.bounds, bounds) {
                out.push(entry.data);
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
struct Obstacle {
    rect: Rect,
    node: Option<usize>,
}

#[derive(Clone, Copy)]
struct SegmentEntry {
    edge: usize,
    segment: Segment,
}

/// `EdgeGeometryCache`.
struct EdgeGeometry {
    points: Vec<P>,
    segments: Vec<Segment>,
    candidates: Vec<SegmentCandidate>,
    marker_rects: Vec<Rect>,
}

/// `EdgeLabelContext`.
struct Context {
    edge_by_id: HashMap<String, usize>,
    geometry: Vec<Option<EdgeGeometry>>,
    obstacles: BoundsIndex<Obstacle>,
    placed_labels: BoundsIndex<Obstacle>,
    borders: BoundsIndex<Rect>,
    segments: BoundsIndex<SegmentEntry>,
    search_bounds: Bounds,
}

fn rect_overlap(a: &Rect, b: &Rect) -> bool {
    a.left < b.right && a.right > b.left && a.top < b.bottom && a.bottom > b.top
}

/// `labelRectAt`.
fn label_rect_at(node: &Node, center: P) -> Rect {
    let w = node.width.unwrap_or(0.0);
    let h = node.height.unwrap_or(0.0);
    Rect {
        cx: center.x,
        cy: center.y,
        left: center.x - w / 2.0,
        right: center.x + w / 2.0,
        top: center.y - h / 2.0,
        bottom: center.y + h / 2.0,
    }
}

fn group_title_rect(node: &Node) -> Option<Rect> {
    let r = node.group_title_rect?;
    Some(Rect {
        cx: (r.left + r.right) / 2.0,
        cy: (r.top + r.bottom) / 2.0,
        left: r.left,
        right: r.right,
        top: r.top,
        bottom: r.bottom,
    })
}

fn bounds_for_rect(r: &Rect) -> Bounds {
    Bounds {
        left: r.left,
        right: r.right,
        top: r.top,
        bottom: r.bottom,
    }
}

fn bounds_for_segment(s: &Segment) -> Bounds {
    Bounds {
        left: s.a.x.min(s.b.x),
        right: s.a.x.max(s.b.x),
        top: s.a.y.min(s.b.y),
        bottom: s.a.y.max(s.b.y),
    }
}

fn bounds_for_points(points: &[P]) -> Option<Bounds> {
    let first = points.first()?;
    let mut b = Bounds {
        left: first.x,
        right: first.x,
        top: first.y,
        bottom: first.y,
    };
    for p in &points[1..] {
        b.left = b.left.min(p.x);
        b.right = b.right.max(p.x);
        b.top = b.top.min(p.y);
        b.bottom = b.bottom.max(p.y);
    }
    Some(b)
}

fn merge_bounds(a: &Bounds, b: &Bounds) -> Bounds {
    Bounds {
        left: a.left.min(b.left),
        right: a.right.max(b.right),
        top: a.top.min(b.top),
        bottom: a.bottom.max(b.bottom),
    }
}

fn bounds_overlap(a: &Bounds, b: &Bounds) -> bool {
    a.left <= b.right && a.right >= b.left && a.top <= b.bottom && a.bottom >= b.top
}

/// `candidateSegmentsFromSegments`.
fn candidate_segments_from(segments: &[Segment]) -> Vec<SegmentCandidate> {
    let n = segments.len();
    let indexes: Vec<usize> = if n <= 2 {
        (0..n).collect()
    } else {
        (1..n - 1).chain([0, n - 1]).collect()
    };
    indexes
        .into_iter()
        .enumerate()
        .map(|(order, segment_index)| SegmentCandidate {
            segment: segments[segment_index],
            segment_index,
            order,
        })
        .collect()
}

/// `markerClearanceRectsFromPoints`.
fn marker_rects_from_points(edge: &Edge, points: &[P]) -> Vec<Rect> {
    [false, true]
        .into_iter()
        .filter(|&end| has_terminal_marker(edge, end))
        .filter_map(|end| {
            terminal_marker_clearance_rect(
                points,
                end,
                EDGE_END_MARKER_CLEARANCE,
                7.0,
                LABEL_EPSILON,
            )
        })
        .collect()
}

/// `buildEdgeGeometry`.
fn build_edge_geometry(edge: &Edge, points: &[P]) -> EdgeGeometry {
    let (points, segments) = normalize(points);
    let candidates = candidate_segments_from(&segments);
    let marker_rects = marker_rects_from_points(edge, &points);
    EdgeGeometry {
        points,
        segments,
        candidates,
        marker_rects,
    }
}

fn segment_length(s: &Segment) -> f64 {
    if s.o == Ori::H {
        (s.b.x - s.a.x).abs()
    } else {
        (s.b.y - s.a.y).abs()
    }
}

/// `borderCutsRect`.
fn border_cuts_rect(rect: &Rect, border: &Rect) -> bool {
    let corners = [
        P::new(border.left, border.top),
        P::new(border.right, border.top),
        P::new(border.right, border.bottom),
        P::new(border.left, border.bottom),
    ];
    (0..4).any(|i| segment_intersects_rect_interior(corners[i], corners[(i + 1) % 4], rect))
}

fn has_finite_position(node: &Node) -> bool {
    node.x.is_some_and(f64::is_finite) && node.y.is_some_and(f64::is_finite)
}

fn edge_points(edge: &Edge) -> &[P] {
    edge.points.as_deref().unwrap_or(&[])
}

/// `rangeOverlaps`.
fn range_overlaps(a0: f64, a1: f64, b0: f64, b1: f64) -> bool {
    a0.min(a1).max(b0.min(b1)) < a0.max(a1).min(b0.max(b1)) - LABEL_EPSILON
}

fn clamp_interval(i: Interval, low: f64, high: f64) -> Option<Interval> {
    let start = clamp(i.start.min(i.end), low, high);
    let end = clamp(i.start.max(i.end), low, high);
    (end - start > LABEL_EPSILON).then_some(Interval { start, end })
}

/// `mergeBlockedLabelIntervals`.
fn merge_blocked(intervals: &[Interval], low: f64, high: f64) -> Vec<Interval> {
    let mut clamped: Vec<Interval> = intervals
        .iter()
        .filter_map(|&i| clamp_interval(i, low, high))
        .collect();
    v8_sort(&mut clamped, |a, b| {
        let d = a.start - b.start;
        if d != 0.0 && !d.is_nan() {
            d
        } else {
            a.end - b.end
        }
    });
    let mut merged: Vec<Interval> = Vec::with_capacity(clamped.len());
    for current in clamped {
        match merged.last_mut() {
            Some(prev) if current.start <= prev.end + LABEL_EPSILON => {
                prev.end = prev.end.max(current.end);
            }
            _ => merged.push(current),
        }
    }
    merged
}

fn round6_key(v: f64) -> u64 {
    // `Math.round(v * 1e6) / 1e6` as a `Set`/`Map` key (`-0` is `0`).
    (js_round(v * 1e6) / 1e6 + 0.0).to_bits()
}

/// `centerCandidatesFromIntervals`.
fn center_candidates(low: f64, high: f64, blocked: &[Interval], preferred: f64) -> Vec<f64> {
    if high - low <= LABEL_EPSILON {
        return Vec::new();
    }
    let mut allowed = Vec::new();
    let mut cursor = low;
    for interval in merge_blocked(blocked, low, high) {
        if interval.start - cursor > LABEL_EPSILON {
            allowed.push(Interval {
                start: cursor,
                end: interval.start,
            });
        }
        cursor = cursor.max(interval.end);
    }
    if high - cursor > LABEL_EPSILON {
        allowed.push(Interval {
            start: cursor,
            end: high,
        });
    }
    let mut candidates: Vec<(f64, f64, f64)> = allowed
        .iter()
        .map(|i| (clamp(preferred, i.start, i.end), i.start, i.end))
        .collect();
    v8_sort(&mut candidates, |a, b| {
        let pd = (a.0 - preferred).abs() - (b.0 - preferred).abs();
        if pd.abs() > LABEL_EPSILON {
            return pd;
        }
        let wd = b.2 - b.1 - (a.2 - a.1);
        if wd.abs() > LABEL_EPSILON {
            return wd;
        }
        a.0 - b.0
    });
    let mut seen: Vec<u64> = Vec::with_capacity(candidates.len());
    let mut values = Vec::with_capacity(candidates.len());
    for c in candidates {
        let key = round6_key(c.0);
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);
        values.push(c.0);
    }
    values
}

/// `obstacleRectForNode`.
fn obstacle_rect_for_node(node: &Node) -> Option<Rect> {
    if node.is_group || (node.is_edge_label && !has_finite_position(node)) {
        return None;
    }
    Some(rect_for_node(node))
}

fn segment_id(edge_id: &str, index: usize) -> String {
    let mut s = String::with_capacity(edge_id.len() + 4);
    s.push_str(edge_id);
    s.push(':');
    s.push_str(itoa(index).as_str());
    s
}

fn itoa(n: usize) -> String {
    n.to_string()
}

struct State<'a> {
    data: &'a mut LayoutData,
    ctx: Context,
    budget: WorkBudget,
    /// `placedLabelsByEdgeId`, in insertion order.
    placed: Vec<PlacedLabel>,
}

fn preferred_center(s: &Segment) -> f64 {
    if s.o == Ori::H {
        (s.a.x.min(s.b.x) + s.a.x.max(s.b.x)) / 2.0
    } else {
        (s.a.y.min(s.b.y) + s.a.y.max(s.b.y)) / 2.0
    }
}

fn center_on(s: &Segment, along: f64, cross: f64) -> P {
    if s.o == Ori::H {
        P::new(along, cross)
    } else {
        P::new(cross, along)
    }
}

/// `detourOffsets`.
fn detour_offsets(cross_half: f64) -> impl Iterator<Item = f64> {
    (0..MAX_GUTTER_STEPS).flat_map(move |step| {
        let offset = cross_half + LABEL_GUTTER + step as f64 * LABEL_GUTTER_STEP;
        [-offset, offset]
    })
}

/// `uniqueSortedCandidates`.
fn unique_sorted_candidates(values: &[f64], anchor: f64) -> Vec<f64> {
    let mut keys: Vec<u64> = Vec::with_capacity(values.len());
    let mut out: Vec<f64> = Vec::with_capacity(values.len());
    for &v in values {
        let key = round6_key(v);
        if !keys.contains(&key) {
            keys.push(key);
            out.push(v);
        }
    }
    v8_sort(&mut out, |a, b| {
        let d = (a - anchor).abs() - (b - anchor).abs();
        if d.abs() > LABEL_EPSILON {
            d
        } else {
            a - b
        }
    });
    out
}

fn detour_return_coordinate(source_line: f64, detour_line: f64, half: f64) -> f64 {
    let direction = if detour_line >= source_line {
        1.0
    } else {
        -1.0
    };
    detour_line + direction * (half + LABEL_CLEARANCE)
}

/// `DetourAxis`.
#[derive(Clone, Copy)]
struct Axis(bool);

impl Axis {
    fn of(s: &Segment) -> Axis {
        Axis(s.o == Ori::H)
    }
    fn along(self, p: P) -> f64 {
        if self.0 {
            p.x
        } else {
            p.y
        }
    }
    fn cross(self, p: P) -> f64 {
        if self.0 {
            p.y
        } else {
            p.x
        }
    }
    fn point(self, along: f64, cross: f64) -> P {
        if self.0 {
            P::new(along, cross)
        } else {
            P::new(cross, along)
        }
    }
    fn label_along(self, n: &Node) -> f64 {
        if self.0 {
            n.width.unwrap_or(0.0)
        } else {
            n.height.unwrap_or(0.0)
        }
    }
    fn label_cross(self, n: &Node) -> f64 {
        if self.0 {
            n.height.unwrap_or(0.0)
        } else {
            n.width.unwrap_or(0.0)
        }
    }
}

fn label_measured(n: &Node) -> bool {
    is_finite_positive(n.width) && is_finite_positive(n.height)
}

/// `buildLabelDetourPoints`.
fn build_label_detour_points(
    points: &[P],
    segment_index: usize,
    segment: &Segment,
    label: &Node,
    center_along: f64,
    detour_line: f64,
) -> Option<Vec<P>> {
    if !label_measured(label) || segment_index + 1 >= points.len() {
        return None;
    }
    let a = points[segment_index];
    let b = points[segment_index + 1];
    let axis = Axis::of(segment);
    let source_line = axis.cross(segment.a);
    let a_along = axis.along(a);
    let b_along = axis.along(b);
    let span = axis.label_along(label) + LABEL_CLEARANCE * 2.0;
    let detour_start = center_along - span / 2.0;
    let detour_end = center_along + span / 2.0;
    let before = detour_start < a_along.min(b_along) - LABEL_EPSILON;
    let after = detour_end > a_along.max(b_along) + LABEL_EPSILON;
    let dir = if b_along >= a_along { 1.0 } else { -1.0 };
    let inset =
        0f64.max(EDGE_END_MARKER_CLEARANCE.min((b_along - a_along).abs() / 2.0 - LABEL_EPSILON));
    let entry = a_along + dir * inset;
    let exit = b_along - dir * inset;
    let mut out: Vec<P> = Vec::with_capacity(points.len() + 8);
    out.extend_from_slice(&points[..segment_index]);
    out.push(a);
    if !before && !after {
        out.extend([
            axis.point(detour_start, source_line),
            axis.point(detour_start, detour_line),
            axis.point(detour_end, detour_line),
            axis.point(detour_end, source_line),
        ]);
    } else {
        let return_line =
            detour_return_coordinate(source_line, detour_line, axis.label_cross(label) / 2.0);
        if before {
            out.extend([
                axis.point(entry, source_line),
                axis.point(entry, return_line),
                axis.point(detour_start, return_line),
                axis.point(detour_start, detour_line),
            ]);
        } else {
            out.extend([
                axis.point(detour_start, source_line),
                axis.point(detour_start, detour_line),
            ]);
        }
        out.push(axis.point(detour_end, detour_line));
        if after {
            out.extend([
                axis.point(detour_end, return_line),
                axis.point(exit, return_line),
                axis.point(exit, source_line),
            ]);
        } else {
            out.push(axis.point(detour_end, source_line));
        }
    }
    out.push(b);
    out.extend_from_slice(&points[segment_index + 2..]);
    Some(normalized_points(&out))
}

/// `buildExtendedLabelDetourPoints`.
fn build_extended_label_detour_points(
    points: &[P],
    segment_index: usize,
    segment: &Segment,
    label: &Node,
    center_along: f64,
    detour_line: f64,
    separate: bool,
) -> Option<Vec<P>> {
    if !label_measured(label) || segment_index + 1 >= points.len() {
        return None;
    }
    let a = points[segment_index];
    let b = points[segment_index + 1];
    let divisor = if separate { 4.0 } else { 2.0 };
    let axis = Axis::of(segment);
    let source_line = axis.cross(segment.a);
    let a_along = axis.along(a);
    let b_along = axis.along(b);
    let span = axis.label_along(label) + LABEL_CLEARANCE * 2.0;
    let detour_start = center_along - span / 2.0;
    let detour_end = center_along + span / 2.0;
    let dir = if b_along >= a_along { 1.0 } else { -1.0 };
    let inset = 0f64
        .max(EDGE_END_MARKER_CLEARANCE.min((b_along - a_along).abs() / divisor - LABEL_EPSILON));
    let entry = a_along + dir * inset;
    let exit = b_along - dir * inset;
    let return_line =
        detour_return_coordinate(source_line, detour_line, axis.label_cross(label) / 2.0);
    let mut out: Vec<P> = Vec::with_capacity(points.len() + 8);
    out.extend_from_slice(&points[..segment_index]);
    out.extend([
        a,
        axis.point(entry, source_line),
        axis.point(entry, detour_line),
        axis.point(detour_start, detour_line),
        axis.point(detour_end, detour_line),
        axis.point(detour_end, return_line),
        axis.point(exit, return_line),
        axis.point(exit, source_line),
        b,
    ]);
    out.extend_from_slice(&points[segment_index + 2..]);
    Some(normalized_points(&out))
}

/// `externalDetourCenterCandidates`.
fn external_detour_center_candidates(s: &Segment, label: &Node) -> Vec<f64> {
    if !label_measured(label) {
        return Vec::new();
    }
    let (w, h) = (label.width.unwrap(), label.height.unwrap());
    if s.o == Ori::H {
        vec![
            s.a.x.min(s.b.x) - w / 2.0 - LABEL_GUTTER,
            s.a.x.max(s.b.x) + w / 2.0 + LABEL_GUTTER,
        ]
    } else {
        vec![
            s.a.y.min(s.b.y) - h / 2.0 - LABEL_GUTTER,
            s.a.y.max(s.b.y) + h / 2.0 + LABEL_GUTTER,
        ]
    }
}

/// `blockedIntersectionScore`: count and length.
fn blocked_intersection_score(points: &[P], rect: &Rect) -> (usize, f64) {
    let mut count = 0;
    let mut length = 0.0;
    for s in normalize(points).1 {
        if !segment_intersects_rect_interior(s.a, s.b, rect) {
            continue;
        }
        count += 1;
        if s.o == Ori::H {
            length += 0f64.max(s.a.x.max(s.b.x).min(rect.right) - s.a.x.min(s.b.x).max(rect.left));
        } else if s.o == Ori::V {
            length += 0f64.max(s.a.y.max(s.b.y).min(rect.bottom) - s.a.y.min(s.b.y).max(rect.top));
        }
    }
    (count, length)
}

fn reduces_blocked_intersections(candidate: &[P], rect: &Rect, baseline: (usize, f64)) -> bool {
    let score = blocked_intersection_score(candidate, rect);
    score.0 < baseline.0 || (score.0 == baseline.0 && score.1 < baseline.1 - LABEL_EPSILON)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    Top,
    Bottom,
    Left,
    Right,
}

/// `RerouteLane`.
#[derive(Clone)]
struct Lane {
    key: (Vec<usize>, Ori, Side),
    orientation: Ori,
    side: Side,
}

/// `rerouteLane`.
fn reroute_lane(
    data: &LayoutData,
    points: &[P],
    rect: &Rect,
    reservations: &[PlacedLabel],
) -> Option<Lane> {
    let (_, segments) = normalize(points);
    let s = segments
        .iter()
        .find(|c| segment_intersects_rect_interior(c.a, c.b, rect))?;
    if s.o == Ori::Z {
        return None;
    }
    let side = if s.o == Ori::H {
        if (s.a.y - rect.top).abs() <= (rect.bottom - s.a.y).abs() {
            Side::Top
        } else {
            Side::Bottom
        }
    } else if (s.a.x - rect.left).abs() <= (rect.right - s.a.x).abs() {
        Side::Left
    } else {
        Side::Right
    };
    let mut ids: Vec<usize> = reservations.iter().map(|r| r.edge).collect();
    ids.sort_by(|&a, &b| compare_code_units(&data.edges[a].id, &data.edges[b].id));
    Some(Lane {
        key: (ids, s.o, side),
        orientation: s.o,
        side,
    })
}

impl State<'_> {
    fn edge_by_id(&self, id: &str) -> Option<usize> {
        self.ctx.edge_by_id.get(id).copied()
    }

    /// `pointsForEdge`.
    fn points_for_edge(&self, edge: usize, overrides: Option<&Overrides>) -> Vec<P> {
        if let Some(p) = overrides.and_then(|o| o.get(edge)) {
            return normalized_points(p);
        }
        if let Some(g) = &self.ctx.geometry[edge] {
            return g.points.clone();
        }
        normalized_points(edge_points(&self.data.edges[edge]))
    }

    /// `markerClearanceRectsForEdge`.
    fn marker_rects_for_edge(&self, edge: usize, overrides: Option<&Overrides>) -> Vec<Rect> {
        if !overrides.is_some_and(|o| o.has(edge)) {
            if let Some(g) = &self.ctx.geometry[edge] {
                return g.marker_rects.clone();
            }
        }
        marker_rects_from_points(
            &self.data.edges[edge],
            &self.points_for_edge(edge, overrides),
        )
    }

    fn candidate_segments(&self, edge: usize) -> Vec<SegmentCandidate> {
        if let Some(g) = &self.ctx.geometry[edge] {
            return g.candidates.clone();
        }
        candidate_segments_from(&normalize(edge_points(&self.data.edges[edge])).1)
    }

    /// `storeEdgeGeometry`.
    fn store_edge_geometry(&mut self, edge: usize, geometry: EdgeGeometry) {
        let id = &self.data.edges[edge].id;
        if let Some(prev) = &self.ctx.geometry[edge] {
            for i in 0..prev.segments.len() {
                self.ctx.segments.remove(&segment_id(id, i));
            }
        }
        for (i, s) in geometry.segments.iter().enumerate() {
            self.ctx.segments.upsert(
                segment_id(id, i),
                bounds_for_segment(s),
                SegmentEntry { edge, segment: *s },
            );
        }
        self.ctx.geometry[edge] = Some(geometry);
    }

    /// `setEdgePoints`.
    fn set_edge_points(&mut self, edge: usize, points: &[P]) {
        let geometry = build_edge_geometry(&self.data.edges[edge], points);
        self.data.edges[edge].points = Some(geometry.points.clone());
        self.store_edge_geometry(edge, geometry);
    }

    fn upsert_placed_label(&mut self, placed: &PlacedLabel) {
        let id = format!("label:{}", self.data.nodes[placed.node].id);
        self.ctx.placed_labels.upsert(
            id,
            bounds_for_rect(&placed.rect),
            Obstacle {
                rect: placed.rect,
                node: Some(placed.node),
            },
        );
    }

    fn placed_for(&self, edge: usize) -> Option<&PlacedLabel> {
        self.placed.iter().find(|p| p.edge == edge)
    }

    /// `queryObstacleEntries`.
    fn query_obstacles(
        &mut self,
        bounds: &Bounds,
        exclude: Option<usize>,
        skip: Option<usize>,
    ) -> Res<Vec<Obstacle>> {
        let mut raw = Vec::new();
        self.ctx
            .obstacles
            .query(bounds, &mut self.budget, &mut raw)?;
        self.ctx
            .placed_labels
            .query(bounds, &mut self.budget, &mut raw)?;
        raw.retain(|o| match o.node {
            Some(n) => Some(n) != exclude && Some(n) != skip,
            None => true,
        });
        Ok(raw)
    }

    /// `queryForeignSegments`.
    fn query_foreign_segments(
        &mut self,
        bounds: &Bounds,
        self_edge: usize,
        overrides: Option<&Overrides>,
    ) -> Res<Vec<SegmentEntry>> {
        let mut raw = Vec::new();
        self.ctx
            .segments
            .query(bounds, &mut self.budget, &mut raw)?;
        raw.retain(|e| e.edge != self_edge && !overrides.is_some_and(|o| o.has(e.edge)));
        if let Some(overrides) = overrides {
            for (edge, points) in &overrides.0 {
                if *edge == self_edge {
                    continue;
                }
                let (_, segments) = normalize(points);
                for s in segments {
                    if bounds_overlap(&bounds_for_segment(&s), bounds) {
                        raw.push(SegmentEntry {
                            edge: *edge,
                            segment: s,
                        });
                    }
                }
            }
        }
        Ok(raw)
    }

    /// `foreignEdgeIdsIntersectingRect`, sorted by id.
    fn foreign_edges_intersecting_rect(
        &mut self,
        rect: &Rect,
        self_edge: usize,
        overrides: Option<&Overrides>,
    ) -> Res<Vec<usize>> {
        let mut ids: Vec<usize> = Vec::new();
        for e in self.query_foreign_segments(&bounds_for_rect(rect), self_edge, overrides)? {
            if segment_intersects_rect_interior(e.segment.a, e.segment.b, rect)
                && !ids.contains(&e.edge)
            {
                ids.push(e.edge);
            }
        }
        let edges = &self.data.edges;
        ids.sort_by(|&a, &b| compare_code_units(&edges[a].id, &edges[b].id));
        Ok(ids)
    }

    /// `rectSafeForLabel`.
    fn rect_safe_for_label(
        &mut self,
        rect: &Rect,
        edge: usize,
        label: usize,
        overrides: Option<&Overrides>,
        allowed: Option<&[usize]>,
    ) -> Res<bool> {
        let b = bounds_for_rect(rect);
        for o in self.query_obstacles(&b, Some(label), None)? {
            if rect_overlap(rect, &o.rect) {
                return Ok(false);
            }
        }
        let mut borders = Vec::new();
        self.ctx.borders.query(&b, &mut self.budget, &mut borders)?;
        if borders.iter().any(|border| border_cuts_rect(rect, border)) {
            return Ok(false);
        }
        if self
            .marker_rects_for_edge(edge, overrides)
            .iter()
            .any(|c| rect_overlap(rect, c))
        {
            return Ok(false);
        }
        for s in self.query_foreign_segments(&b, edge, overrides)? {
            if allowed.is_some_and(|a| a.contains(&s.edge)) {
                continue;
            }
            if segment_intersects_rect_interior(s.segment.a, s.segment.b, rect) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// `blockedCenterIntervals`.
    fn blocked_center_intervals(
        &mut self,
        edge: usize,
        label: usize,
        segment: &Segment,
        include_foreign: bool,
    ) -> Res<Option<(f64, f64, Vec<Interval>)>> {
        let node = &self.data.nodes[label];
        if !label_measured(node) {
            return Ok(None);
        }
        let (lw, lh) = (node.width.unwrap(), node.height.unwrap());
        let horizontal = segment.o == Ori::H;
        let along_half = if horizontal {
            lw / 2.0 + LABEL_CLEARANCE
        } else {
            lh / 2.0 + LABEL_CLEARANCE
        };
        let (low, high) = if horizontal {
            (
                segment.a.x.min(segment.b.x) + along_half,
                segment.a.x.max(segment.b.x) - along_half,
            )
        } else {
            (
                segment.a.y.min(segment.b.y) + along_half,
                segment.a.y.max(segment.b.y) - along_half,
            )
        };
        if high - low <= LABEL_EPSILON {
            return Ok(None);
        }
        let Some(band) = obstacle_band_bounds(segment, node) else {
            return Ok(None);
        };
        let mut blocked = Vec::new();
        let add_rect = |rect: &Rect, blocked: &mut Vec<Interval>| {
            if horizontal {
                let top = segment.a.y - lh / 2.0;
                let bottom = segment.a.y + lh / 2.0;
                if range_overlaps(top, bottom, rect.top, rect.bottom) {
                    blocked.push(Interval {
                        start: rect.left - lw / 2.0,
                        end: rect.right + lw / 2.0,
                    });
                }
            } else {
                let left = segment.a.x - lw / 2.0;
                let right = segment.a.x + lw / 2.0;
                if range_overlaps(left, right, rect.left, rect.right) {
                    blocked.push(Interval {
                        start: rect.top - lh / 2.0,
                        end: rect.bottom + lh / 2.0,
                    });
                }
            }
        };
        for o in self.query_obstacles(&band, Some(label), None)? {
            add_rect(&o.rect, &mut blocked);
        }
        for r in self.marker_rects_for_edge(edge, None) {
            add_rect(&r, &mut blocked);
        }
        if include_foreign {
            for f in self.query_foreign_segments(&band, edge, None)? {
                let e = f.segment;
                if horizontal {
                    let top = segment.a.y - lh / 2.0;
                    let bottom = segment.a.y + lh / 2.0;
                    if e.o == Ori::H {
                        if top < e.a.y && bottom > e.a.y {
                            blocked.push(Interval {
                                start: e.a.x.min(e.b.x) - lw / 2.0,
                                end: e.a.x.max(e.b.x) + lw / 2.0,
                            });
                        }
                    } else if range_overlaps(top, bottom, e.a.y.min(e.b.y), e.a.y.max(e.b.y)) {
                        blocked.push(Interval {
                            start: e.a.x - lw / 2.0,
                            end: e.a.x + lw / 2.0,
                        });
                    }
                    continue;
                }
                let left = segment.a.x - lw / 2.0;
                let right = segment.a.x + lw / 2.0;
                if e.o == Ori::V {
                    if left < e.a.x && right > e.a.x {
                        blocked.push(Interval {
                            start: e.a.y.min(e.b.y) - lh / 2.0,
                            end: e.a.y.max(e.b.y) + lh / 2.0,
                        });
                    }
                } else if range_overlaps(left, right, e.a.x.min(e.b.x), e.a.x.max(e.b.x)) {
                    blocked.push(Interval {
                        start: e.a.y - lh / 2.0,
                        end: e.a.y + lh / 2.0,
                    });
                }
            }
        }
        Ok(Some((low, high, blocked)))
    }

    /// `placementOnExistingSegment`.
    fn placement_on_existing_segment(
        &mut self,
        edge: usize,
        label: usize,
        segment: &Segment,
    ) -> Res<Option<P>> {
        let required = if segment.o == Ori::Z {
            0.0
        } else {
            grid_label_required_segment_length(&self.data.nodes[label], segment.o == Ori::H)
        };
        if segment_length(segment) < required {
            return Ok(None);
        }
        let Some((low, high, blocked)) =
            self.blocked_center_intervals(edge, label, segment, true)?
        else {
            return Ok(None);
        };
        for c in center_candidates(low, high, &blocked, preferred_center(segment)) {
            let center = if segment.o == Ori::H {
                P::new(c, segment.a.y)
            } else {
                P::new(segment.a.x, c)
            };
            let rect = label_rect_at(&self.data.nodes[label], center);
            if self.rect_safe_for_label(&rect, edge, label, None, None)? {
                return Ok(Some(center));
            }
        }
        Ok(None)
    }

    /// `placementOnExistingSegmentWithReroutes`.
    fn placement_on_existing_segment_with_reroutes(
        &mut self,
        edge: usize,
        label: usize,
        segment: &Segment,
    ) -> Res<Option<P>> {
        let Some((low, high, blocked)) =
            self.blocked_center_intervals(edge, label, segment, false)?
        else {
            return Ok(None);
        };
        for c in center_candidates(low, high, &blocked, preferred_center(segment)) {
            let center = if segment.o == Ori::H {
                P::new(c, segment.a.y)
            } else {
                P::new(segment.a.x, c)
            };
            let rect = label_rect_at(&self.data.nodes[label], center);
            let mut overrides = Overrides::default();
            let foreign = self.foreign_edges_intersecting_rect(&rect, edge, None)?;
            let mut ok = true;
            for f in foreign {
                match self.reroute_foreign_edge_around_rect(f, &rect, &mut overrides, None)? {
                    Some(points) => overrides.set(f, points),
                    None => {
                        ok = false;
                        break;
                    }
                }
            }
            if !ok || !self.rect_safe_for_label(&rect, edge, label, Some(&overrides), None)? {
                continue;
            }
            for (e, points) in &overrides.0 {
                self.set_edge_points(*e, points);
            }
            return Ok(Some(center));
        }
        Ok(None)
    }

    /// `polylineHitsProtectedObstacles`.
    fn polyline_hits_protected_obstacles(
        &mut self,
        points: &[P],
        skip: Option<usize>,
    ) -> Res<bool> {
        for s in normalize(points).1 {
            for o in self.query_obstacles(&bounds_for_segment(&s), None, skip)? {
                if segment_intersects_rect_interior(s.a, s.b, &o.rect) {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    /// `labelStillAnchored`.
    fn label_still_anchored(&self, edge: usize, points: &[P]) -> bool {
        match self.placed_for(edge) {
            None => true,
            Some(p) => orthogonal_polyline_contains_point(points, p.center, LABEL_EPSILON),
        }
    }

    /// `detourLineCandidates`.
    fn detour_line_candidates(
        &mut self,
        edge: usize,
        label: usize,
        segment: &Segment,
    ) -> Res<Vec<f64>> {
        let node = &self.data.nodes[label];
        if !label_measured(node) {
            return Ok(Vec::new());
        }
        let (lw, lh) = (node.width.unwrap(), node.height.unwrap());
        let horizontal = segment.o == Ori::H;
        let anchor = if horizontal { segment.a.y } else { segment.a.x };
        let cross_half = if horizontal { lh / 2.0 } else { lw / 2.0 };
        let mut candidates: Vec<f64> = detour_offsets(cross_half).map(|o| anchor + o).collect();
        let add_rect = |r: &Rect, c: &mut Vec<f64>| {
            if horizontal {
                c.push(r.top - cross_half - LABEL_GUTTER);
                c.push(r.bottom + cross_half + LABEL_GUTTER);
            } else {
                c.push(r.left - cross_half - LABEL_GUTTER);
                c.push(r.right + cross_half + LABEL_GUTTER);
            }
        };
        let query = detour_line_query_bounds(segment, node, &self.ctx.search_bounds);
        for o in self.query_obstacles(&query, Some(label), None)? {
            add_rect(&o.rect, &mut candidates);
        }
        for r in self.marker_rects_for_edge(edge, None) {
            add_rect(&r, &mut candidates);
        }
        let mut out = unique_sorted_candidates(&candidates, anchor);
        out.truncate(MAX_DETOUR_LINE_CANDIDATES);
        Ok(out)
    }

    /// `rerouteLineCandidates`.
    fn reroute_line_candidates(
        &mut self,
        segment: &Segment,
        blocked: &Rect,
        skip: Option<usize>,
        lane: Option<&Lane>,
    ) -> Res<Vec<f64>> {
        let horizontal = segment.o == Ori::H;
        let anchor = if horizontal { segment.a.y } else { segment.a.x };
        let mut candidates: Vec<f64> = detour_offsets(0.0)
            .map(|o| match (horizontal, o < 0.0) {
                (true, true) => blocked.top + o,
                (true, false) => blocked.bottom + o,
                (false, true) => blocked.left + o,
                (false, false) => blocked.right + o,
            })
            .collect();
        let query = reroute_line_query_bounds(segment, &self.ctx.search_bounds);
        for o in self.query_obstacles(&query, None, skip)? {
            if horizontal {
                candidates.push(o.rect.top - LABEL_GUTTER);
                candidates.push(o.rect.bottom + LABEL_GUTTER);
            } else {
                candidates.push(o.rect.left - LABEL_GUTTER);
                candidates.push(o.rect.right + LABEL_GUTTER);
            }
        }
        let mut sorted = unique_sorted_candidates(&candidates, anchor);
        if let Some(lane) = lane.filter(|l| l.orientation == segment.o) {
            sorted.retain(|&c| match lane.side {
                Side::Top => c < blocked.top,
                Side::Bottom => c > blocked.bottom,
                Side::Left => c < blocked.left,
                Side::Right => c > blocked.right,
            });
        }
        sorted.truncate(MAX_DETOUR_LINE_CANDIDATES);
        Ok(sorted)
    }

    /// `detourCenterCandidates`.
    fn detour_center_candidates(
        &mut self,
        edge: usize,
        label: usize,
        segment: &Segment,
        detour_line: f64,
    ) -> Res<Vec<f64>> {
        let node = &self.data.nodes[label];
        if !label_measured(node) {
            return Ok(Vec::new());
        }
        let (lw, lh) = (node.width.unwrap(), node.height.unwrap());
        let horizontal = segment.o == Ori::H;
        let detour = if horizontal {
            Segment {
                o: Ori::H,
                a: P::new(segment.a.x, detour_line),
                b: P::new(segment.b.x, detour_line),
            }
        } else {
            Segment {
                o: Ori::V,
                a: P::new(detour_line, segment.a.y),
                b: P::new(detour_line, segment.b.y),
            }
        };
        let preferred = preferred_center(segment);
        match self.blocked_center_intervals(edge, label, &detour, false)? {
            Some((low, high, blocked)) => Ok(center_candidates(low, high, &blocked, preferred)),
            None => {
                let mut candidates = vec![preferred];
                if let Some(q) = obstacle_band_bounds(&detour, &self.data.nodes[label]) {
                    for o in self.query_obstacles(&q, Some(label), None)? {
                        if horizontal {
                            candidates.push(o.rect.left - LABEL_GUTTER - lw / 2.0);
                            candidates.push(o.rect.right + LABEL_GUTTER + lw / 2.0);
                        } else {
                            candidates.push(o.rect.top - LABEL_GUTTER - lh / 2.0);
                            candidates.push(o.rect.bottom + LABEL_GUTTER + lh / 2.0);
                        }
                    }
                }
                let mut out = unique_sorted_candidates(&candidates, preferred);
                out.truncate(MAX_DETOUR_CENTER_CANDIDATES);
                Ok(out)
            }
        }
    }

    /// `rerouteSegmentAroundRect`.
    fn reroute_segment_around_rect(
        &mut self,
        edge: usize,
        points: &[P],
        segment_index: usize,
        blocked: &Rect,
        lane: Option<&Lane>,
    ) -> Res<Option<Vec<P>>> {
        let (npoints, segments) = normalize(points);
        let baseline = blocked_intersection_score(&npoints, blocked);
        let Some(&segment) = segments.get(segment_index) else {
            return Ok(None);
        };
        if segment.o == Ori::Z {
            return Ok(None);
        }
        let a = npoints[segment_index];
        let b = npoints[segment_index + 1];
        let skip = self.placed_for(edge).map(|p| p.node);
        let horizontal = segment.o == Ori::H;
        let (entry, exit) = if horizontal {
            (
                a.x.min(b.x).max(blocked.left - LABEL_CLEARANCE),
                a.x.max(b.x).min(blocked.right + LABEL_CLEARANCE),
            )
        } else {
            (
                a.y.min(b.y).max(blocked.top - LABEL_CLEARANCE),
                a.y.max(b.y).min(blocked.bottom + LABEL_CLEARANCE),
            )
        };
        if exit - entry <= LABEL_EPSILON {
            return Ok(None);
        }
        for line in self.reroute_line_candidates(&segment, blocked, skip, lane)? {
            let mut raw: Vec<P> = Vec::with_capacity(npoints.len() + 4);
            raw.extend_from_slice(&npoints[..segment_index]);
            raw.push(a);
            if horizontal {
                raw.extend([
                    P::new(entry, segment.a.y),
                    P::new(entry, line),
                    P::new(exit, line),
                    P::new(exit, segment.a.y),
                ]);
            } else {
                raw.extend([
                    P::new(segment.a.x, entry),
                    P::new(line, entry),
                    P::new(line, exit),
                    P::new(segment.a.x, exit),
                ]);
            }
            raw.push(b);
            raw.extend_from_slice(&npoints[segment_index + 2..]);
            let candidate = normalized_points(&raw);
            if polyline_intersects_rect(&candidate, blocked)
                && !reduces_blocked_intersections(&candidate, blocked, baseline)
            {
                continue;
            }
            if self.polyline_hits_protected_obstacles(&candidate, skip)? {
                continue;
            }
            if !self.label_still_anchored(edge, &candidate) {
                continue;
            }
            return Ok(Some(candidate));
        }
        Ok(None)
    }

    /// `rerouteForeignEdgeAroundRect`.
    fn reroute_foreign_edge_around_rect(
        &mut self,
        edge: usize,
        blocked: &Rect,
        overrides: &mut Overrides,
        lane: Option<&Lane>,
    ) -> Res<Option<Vec<P>>> {
        let mut current = self.points_for_edge(edge, Some(overrides));
        for _ in 0..8 {
            if !polyline_intersects_rect(&current, blocked) {
                return Ok(Some(current));
            }
            let npoints = normalized_points(&current);
            let index = (0..npoints.len().saturating_sub(1))
                .find(|&i| segment_intersects_rect_interior(npoints[i], npoints[i + 1], blocked));
            let Some(index) = index else {
                return Ok(Some(current));
            };
            match self.reroute_segment_around_rect(edge, &npoints, index, blocked, lane)? {
                Some(r) => current = r,
                None => return Ok(None),
            }
        }
        Ok((!polyline_intersects_rect(&current, blocked)).then_some(current))
    }

    /// `rerouteForeignEdgeAroundLabels`.
    fn reroute_foreign_edge_around_labels(
        &mut self,
        edge: usize,
        reservations: &[PlacedLabel],
        overrides: &mut Overrides,
    ) -> Res<Option<Vec<P>>> {
        let initial = self.points_for_edge(edge, Some(overrides));
        let mut current = initial.clone();
        for _ in 0..2 {
            let mut changed = false;
            for r in reservations {
                if !polyline_intersects_rect(&current, &r.rect) {
                    continue;
                }
                overrides.set(edge, current.clone());
                match self.reroute_foreign_edge_around_rect(edge, &r.rect, overrides, None)? {
                    Some(points) => {
                        current = points;
                        changed = true;
                    }
                    None => {
                        overrides.set(edge, initial);
                        return Ok(None);
                    }
                }
            }
            if reservations
                .iter()
                .all(|r| !polyline_intersects_rect(&current, &r.rect))
            {
                return Ok(Some(current));
            }
            if !changed {
                break;
            }
        }
        overrides.set(edge, initial);
        Ok(None)
    }

    /// Shared tail of the two detour placements: checks one candidate route
    /// and label center, and commits it.
    fn try_detour(
        &mut self,
        edge: usize,
        label: usize,
        segment: &Segment,
        candidate: Vec<P>,
        center_along: f64,
        detour_line: f64,
    ) -> Res<Option<P>> {
        let e = &self.data.edges[edge];
        if e.start == e.end && polyline_has_self_conflict(&candidate) {
            return Ok(None);
        }
        if self.polyline_hits_protected_obstacles(&candidate, Some(label))? {
            return Ok(None);
        }
        let center = center_on(segment, center_along, detour_line);
        let rect = label_rect_at(&self.data.nodes[label], center);
        let mut overrides = Overrides(vec![(edge, candidate.clone())]);
        let foreign = self.foreign_edges_intersecting_rect(&rect, edge, Some(&overrides))?;
        for f in foreign {
            match self.reroute_foreign_edge_around_rect(f, &rect, &mut overrides, None)? {
                Some(points) => overrides.set(f, points),
                None => return Ok(None),
            }
        }
        if !self.rect_safe_for_label(&rect, edge, label, Some(&overrides), None)? {
            return Ok(None);
        }
        self.set_edge_points(edge, &candidate);
        for (e, points) in &overrides.0 {
            if *e != edge {
                self.set_edge_points(*e, points);
            }
        }
        Ok(Some(center))
    }

    /// `labelPlacementWithExtendedDetour`.
    fn label_placement_with_extended_detour(
        &mut self,
        edge: usize,
        label: usize,
        candidate: &SegmentCandidate,
    ) -> Res<Option<P>> {
        if !label_measured(&self.data.nodes[label]) {
            return Ok(None);
        }
        let base = self.points_for_edge(edge, None);
        let segment = candidate.segment;
        let self_loop = {
            let e = &self.data.edges[edge];
            e.start == e.end
        };
        for line in self.detour_line_candidates(edge, label, &segment)? {
            let centers = unique_sorted_candidates(
                &external_detour_center_candidates(&segment, &self.data.nodes[label]),
                preferred_center(&segment),
            );
            for along in centers {
                let Some(points) = build_extended_label_detour_points(
                    &base,
                    candidate.segment_index,
                    &segment,
                    &self.data.nodes[label],
                    along,
                    line,
                    self_loop,
                ) else {
                    continue;
                };
                if let Some(c) = self.try_detour(edge, label, &segment, points, along, line)? {
                    return Ok(Some(c));
                }
            }
        }
        Ok(None)
    }

    /// `labelPlacementWithDetour`.
    fn label_placement_with_detour(
        &mut self,
        edge: usize,
        label: usize,
        candidate: &SegmentCandidate,
    ) -> Res<Option<P>> {
        if !label_measured(&self.data.nodes[label]) {
            return Ok(None);
        }
        let base = self.points_for_edge(edge, None);
        let segment = candidate.segment;
        for line in self.detour_line_candidates(edge, label, &segment)? {
            for along in self.detour_center_candidates(edge, label, &segment, line)? {
                let Some(points) = build_label_detour_points(
                    &base,
                    candidate.segment_index,
                    &segment,
                    &self.data.nodes[label],
                    along,
                    line,
                ) else {
                    continue;
                };
                if let Some(c) = self.try_detour(edge, label, &segment, points, along, line)? {
                    return Ok(Some(c));
                }
            }
        }
        Ok(None)
    }
}

/// `obstacleBandQueryBounds`.
fn obstacle_band_bounds(s: &Segment, label: &Node) -> Option<Bounds> {
    if !label_measured(label) {
        return None;
    }
    let (w, h) = (label.width.unwrap(), label.height.unwrap());
    Some(if s.o == Ori::H {
        Bounds {
            left: s.a.x.min(s.b.x) - w / 2.0,
            right: s.a.x.max(s.b.x) + w / 2.0,
            top: s.a.y - h / 2.0,
            bottom: s.a.y + h / 2.0,
        }
    } else {
        Bounds {
            left: s.a.x - w / 2.0,
            right: s.a.x + w / 2.0,
            top: s.a.y.min(s.b.y) - h / 2.0,
            bottom: s.a.y.max(s.b.y) + h / 2.0,
        }
    })
}

/// `detourLineQueryBounds`.
fn detour_line_query_bounds(s: &Segment, label: &Node, search: &Bounds) -> Bounds {
    if s.o == Ori::H {
        let pad = label.width.unwrap_or(0.0) + LABEL_CLEARANCE * 2.0 + LABEL_GUTTER;
        Bounds {
            left: s.a.x.min(s.b.x) - pad,
            right: s.a.x.max(s.b.x) + pad,
            top: search.top,
            bottom: search.bottom,
        }
    } else {
        let pad = label.height.unwrap_or(0.0) + LABEL_CLEARANCE * 2.0 + LABEL_GUTTER;
        Bounds {
            left: search.left,
            right: search.right,
            top: s.a.y.min(s.b.y) - pad,
            bottom: s.a.y.max(s.b.y) + pad,
        }
    }
}

/// `rerouteLineQueryBounds`.
fn reroute_line_query_bounds(s: &Segment, search: &Bounds) -> Bounds {
    if s.o == Ori::H {
        Bounds {
            left: s.a.x.min(s.b.x) - LABEL_CLEARANCE,
            right: s.a.x.max(s.b.x) + LABEL_CLEARANCE,
            top: search.top,
            bottom: search.bottom,
        }
    } else {
        Bounds {
            left: search.left,
            right: search.right,
            top: s.a.y.min(s.b.y) - LABEL_CLEARANCE,
            bottom: s.a.y.max(s.b.y) + LABEL_CLEARANCE,
        }
    }
}

/// `createEdgeLabelContext`.
fn create_context(data: &LayoutData, budget: &mut WorkBudget) -> Context {
    let _ = budget;
    let mut ctx = Context {
        edge_by_id: HashMap::with_capacity(data.edges.len()),
        geometry: (0..data.edges.len()).map(|_| None).collect(),
        obstacles: BoundsIndex::new(),
        placed_labels: BoundsIndex::new(),
        borders: BoundsIndex::new(),
        segments: BoundsIndex::new(),
        search_bounds: Bounds {
            left: 0.0,
            right: 0.0,
            top: 0.0,
            bottom: 0.0,
        },
    };
    let mut aggregate: Option<Bounds> = None;
    let mut remember = |b: &Bounds| {
        aggregate = Some(match &aggregate {
            Some(a) => merge_bounds(a, b),
            None => *b,
        });
    };
    for (i, node) in data.nodes.iter().enumerate() {
        if node.is_group {
            let border = rect_for_node(node);
            let bb = bounds_for_rect(&border);
            ctx.borders
                .upsert(format!("border:{}", node.id), bb, border);
            remember(&bb);
            if let Some(title) = group_title_rect(node) {
                let tb = bounds_for_rect(&title);
                ctx.obstacles.upsert(
                    format!("title:{}", node.id),
                    tb,
                    Obstacle {
                        rect: title,
                        node: None,
                    },
                );
                remember(&tb);
            }
            continue;
        }
        let Some(rect) = obstacle_rect_for_node(node) else {
            continue;
        };
        let b = bounds_for_rect(&rect);
        let entry = Obstacle {
            rect,
            node: Some(i),
        };
        if node.is_edge_label {
            ctx.placed_labels
                .upsert(format!("label:{}", node.id), b, entry);
        } else {
            ctx.obstacles.upsert(format!("node:{}", node.id), b, entry);
        }
        remember(&b);
    }
    let mut segment_bounds = Vec::new();
    for (k, edge) in data.edges.iter().enumerate() {
        ctx.edge_by_id.insert(edge.id.clone(), k);
        let g = build_edge_geometry(edge, edge_points(edge));
        if let Some(b) = bounds_for_points(&g.points) {
            segment_bounds.push(b);
        }
        // `storeEdgeGeometry`.
        if let Some(prev) = &ctx.geometry[k] {
            for i in 0..prev.segments.len() {
                ctx.segments.remove(&segment_id(&edge.id, i));
            }
        }
        for (i, s) in g.segments.iter().enumerate() {
            ctx.segments.upsert(
                segment_id(&edge.id, i),
                bounds_for_segment(s),
                SegmentEntry {
                    edge: k,
                    segment: *s,
                },
            );
        }
        ctx.geometry[k] = Some(g);
    }
    for b in &segment_bounds {
        remember(b);
    }
    let a = aggregate.unwrap_or(Bounds {
        left: 0.0,
        right: 0.0,
        top: 0.0,
        bottom: 0.0,
    });
    ctx.search_bounds = Bounds {
        left: a.left - 128.0,
        right: a.right + 128.0,
        top: a.top - 128.0,
        bottom: a.bottom + 128.0,
    };
    ctx
}

/// `parkDegenerateLabel`.
fn park_degenerate_label(
    data: &mut LayoutData,
    edge: usize,
    label: usize,
    by_id: &HashMap<&str, usize>,
) {
    let e = &data.edges[edge];
    let route = edge_points(e)
        .iter()
        .find(|p| p.x.is_finite() && p.y.is_finite())
        .copied();
    let source = e.start.as_deref().and_then(|s| by_id.get(s).copied());
    let target = e.end.as_deref().and_then(|s| by_id.get(s).copied());
    let fallback = route.map(|p| (Some(p.x), Some(p.y))).or_else(|| {
        let n = source
            .filter(|&s| has_finite_position(&data.nodes[s]))
            .or(target)?;
        Some((data.nodes[n].x, data.nodes[n].y))
    });
    let node = &mut data.nodes[label];
    match fallback {
        Some((Some(x), Some(y))) if x.is_finite() && y.is_finite() => {
            node.x = Some(x);
            node.y = Some(y);
        }
        _ => {
            node.x = None;
            node.y = None;
        }
    }
}

/// `placeLabelAtRouteMidpoint`.
fn place_label_at_route_midpoint(
    data: &mut LayoutData,
    edge: usize,
    label: usize,
    by_id: &HashMap<&str, usize>,
) {
    let mut longest: Option<Segment> = None;
    for s in normalize(edge_points(&data.edges[edge])).1 {
        if s.o == Ori::Z {
            continue;
        }
        if longest.is_none_or_shorter(&s) {
            longest = Some(s);
        }
    }
    let Some(s) = longest else {
        park_degenerate_label(data, edge, label, by_id);
        return;
    };
    data.nodes[label].x = Some((s.a.x + s.b.x) / 2.0);
    data.nodes[label].y = Some((s.a.y + s.b.y) / 2.0);
}

trait LongestSegment {
    fn is_none_or_shorter(&self, s: &Segment) -> bool;
}

impl LongestSegment for Option<Segment> {
    fn is_none_or_shorter(&self, s: &Segment) -> bool {
        match self {
            None => true,
            Some(l) => segment_length(s) > segment_length(l),
        }
    }
}

/// `prepareGridLayout`: labelled edges get a helper node holding their
/// label (`labelRect`), the edge's own label is cleared. Returns the new
/// helper nodes' indices, for measuring.
pub(crate) fn prepare_grid_layout(data: &mut LayoutData) {
    let mut ids: std::collections::HashSet<String> =
        data.nodes.iter().map(|n| n.id.clone()).collect();
    let mut new_nodes = Vec::new();
    for edge in &mut data.edges {
        let Some(label) = edge.label.as_ref().filter(|l| !l.is_empty()).cloned() else {
            continue;
        };
        if let Some(existing) = edge.label_node_id.as_deref().and_then(|id| {
            data.nodes
                .iter()
                .chain(new_nodes.iter())
                .position(|n: &Node| n.id == id && n.is_edge_label)
        }) {
            let _ = existing;
            edge.label = None;
            continue;
        }
        let base = edge.label_node_id.clone().unwrap_or_else(|| {
            format!(
                "{GRID_LABEL_PREFIX}{}-{}-{}",
                edge.start.as_deref().unwrap_or(""),
                edge.end.as_deref().unwrap_or(""),
                edge.id
            )
        });
        let mut candidate = base.clone();
        let mut suffix = 1;
        while ids.contains(&candidate) {
            candidate = format!("{base}-{suffix}");
            suffix += 1;
        }
        ids.insert(candidate.clone());
        new_nodes.push(Node {
            id: candidate.clone(),
            label: Some(label),
            shape: Some("labelRect".into()),
            width: Some(0.0),
            height: Some(0.0),
            is_edge_label: true,
            ..Node::default()
        });
        edge.label_node_id = Some(candidate);
        edge.label = None;
    }
    data.nodes.extend(new_nodes);
}

fn same_points(a: &[P], b: &[P]) -> bool {
    // `JSON.stringify(a) === JSON.stringify(b)`.
    a.len() == b.len()
        && a.iter().zip(b).all(|(p, q)| {
            let eq = |x: f64, y: f64| x == y || (!x.is_finite() && !y.is_finite());
            eq(p.x, q.x) && eq(p.y, q.y)
        })
}

/// `positionGridEdgeLabels`.
pub(crate) fn position_grid_edge_labels(data: &mut LayoutData) -> Result<(), GridError> {
    let by_id: HashMap<&str, usize> = data
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.id.as_str(), i))
        .collect();
    let label_nodes: Vec<usize> = (0..data.nodes.len())
        .filter(|&i| data.nodes[i].is_edge_label)
        .collect();
    let base_label_positions: Vec<(Option<f64>, Option<f64>)> = label_nodes
        .iter()
        .map(|&i| (data.nodes[i].x, data.nodes[i].y))
        .collect();
    // Work items: (edge, label node).
    let mut prepared: Vec<(usize, usize)> = Vec::new();
    for (k, edge) in data.edges.iter().enumerate() {
        let Some(&label) = edge.label_node_id.as_deref().and_then(|id| by_id.get(id)) else {
            continue;
        };
        if !label_measured(&data.nodes[label]) {
            continue;
        }
        prepared.push((k, label));
    }
    let by_id: HashMap<String, usize> =
        by_id.into_iter().map(|(k, v)| (k.to_string(), v)).collect();
    let by_id: HashMap<&str, usize> = by_id.iter().map(|(k, v)| (k.as_str(), *v)).collect();
    for &i in &label_nodes {
        data.nodes[i].x = None;
        data.nodes[i].y = None;
    }
    if prepared.is_empty() {
        return Ok(());
    }
    let base_points: Vec<Option<Vec<P>>> = data.edges.iter().map(|e| e.points.clone()).collect();
    let restore_base_points = |data: &mut LayoutData| {
        for (e, p) in data.edges.iter_mut().zip(&base_points) {
            e.points = p.clone();
        }
    };
    let mut work: Vec<(usize, usize)> = Vec::new();
    for &(edge, label) in &prepared {
        if !normalize(edge_points(&data.edges[edge])).1.is_empty() {
            work.push((edge, label));
        } else {
            park_degenerate_label(data, edge, label, &by_id);
        }
    }
    // Already in source order (`sourceIndex`).
    if work.is_empty() {
        return Ok(());
    }
    let mut budget = WorkBudget {
        used: 0,
        limit: DEFAULT_MAX_INDEX_WORK,
    };
    let midpoints = |data: &mut LayoutData| {
        restore_base_points(data);
        for &(edge, label) in &work {
            place_label_at_route_midpoint(data, edge, label, &by_id);
        }
    };
    for pass in 1..=2 {
        let ctx = create_context(data, &mut budget);
        let mut state = State {
            data,
            ctx,
            budget,
            placed: Vec::new(),
        };
        let outcome = run_pass(&mut state, &work, pass);
        budget = state.budget;
        match outcome {
            Ok(()) => return Ok(()),
            Err(Abort::WorkLimit) => {
                midpoints(data);
                return Ok(());
            }
            Err(Abort::Grid(e)) => {
                restore_base_points(data);
                for (&i, &(x, y)) in label_nodes.iter().zip(&base_label_positions) {
                    let finite = x.is_some_and(f64::is_finite) && y.is_some_and(f64::is_finite);
                    data.nodes[i].x = if finite { x } else { None };
                    data.nodes[i].y = if finite { y } else { None };
                }
                return Err(e);
            }
            Err(Abort::Exhausted) => {
                restore_base_points(data);
                for &(_, label) in &work {
                    data.nodes[label].x = None;
                    data.nodes[label].y = None;
                }
            }
        }
    }
    midpoints(data);
    Ok(())
}

fn run_pass(state: &mut State, work: &[(usize, usize)], pass: usize) -> Res<()> {
    let n_edges = state.data.edges.len();
    let pass_start: Vec<Vec<P>> = (0..n_edges)
        .map(|e| state.points_for_edge(e, None))
        .collect();
    for &(edge, label) in work {
        let mut segments = state.candidate_segments(edge);
        // Stable: longest first, then candidate order.
        v8_sort(&mut segments, |a, b| {
            let d = segment_length(&b.segment) - segment_length(&a.segment);
            if d.abs() > LABEL_EPSILON {
                d
            } else {
                a.order as f64 - b.order as f64
            }
        });
        let mut center = None;
        for c in &segments {
            center = state.placement_on_existing_segment(edge, label, &c.segment)?;
            if center.is_some() {
                break;
            }
        }
        if center.is_none() {
            for c in &segments {
                center =
                    state.placement_on_existing_segment_with_reroutes(edge, label, &c.segment)?;
                if center.is_some() {
                    break;
                }
            }
        }
        if pass == 2 && center.is_none() {
            for c in &segments {
                center = state.label_placement_with_detour(edge, label, c)?;
                if center.is_some() {
                    break;
                }
            }
        }
        if pass == 2 && center.is_none() {
            for c in &segments {
                center = state.label_placement_with_extended_detour(edge, label, c)?;
                if center.is_some() {
                    break;
                }
            }
        }
        let Some(center) = center else {
            return Err(Abort::Exhausted);
        };
        state.data.nodes[label].x = Some(center.x);
        state.data.nodes[label].y = Some(center.y);
        let placed = PlacedLabel {
            edge,
            node: label,
            center,
            rect: label_rect_at(&state.data.nodes[label], center),
        };
        match state.placed.iter_mut().find(|p| p.edge == edge) {
            Some(p) => *p = placed,
            None => state.placed.push(placed),
        }
        state.upsert_placed_label(&placed);
    }

    let frozen: Vec<PlacedLabel> = state.placed.clone();
    let mut proposed = Overrides::default();
    for e in 0..n_edges {
        let now = state.points_for_edge(e, None);
        if !same_points(&now, &pass_start[e]) {
            proposed.set(e, now);
        }
        state.set_edge_points(e, &pass_start[e]);
    }
    for (e, points) in &proposed.0 {
        if state.placed_for(*e).is_none() {
            continue;
        }
        state.set_edge_points(*e, points);
    }
    let mut impacted: Vec<bool> = vec![false; n_edges];
    for (e, _) in &proposed.0 {
        impacted[*e] = true;
    }
    for e in 0..n_edges {
        let points = state.points_for_edge(e, None);
        if frozen
            .iter()
            .any(|r| r.edge != e && polyline_intersects_rect(&points, &r.rect))
        {
            impacted[e] = true;
        }
        if state.placed_for(e).is_some() && !state.label_still_anchored(e, &points) {
            impacted[e] = true;
        }
    }

    let mut lane_ordinals: Vec<((Vec<usize>, Ori, Side), usize)> = Vec::new();
    let mut allowed: Vec<(usize, Vec<usize>)> = Vec::new();
    for e in 0..n_edges {
        if !impacted[e] {
            continue;
        }
        let mut points = state.points_for_edge(e, None);
        let mut overrides = Overrides(vec![(e, points.clone())]);
        let blocking: Vec<PlacedLabel> = frozen
            .iter()
            .filter(|r| r.edge != e && polyline_intersects_rect(&points, &r.rect))
            .copied()
            .collect();
        if let Some(first) = blocking.first() {
            let mut combined = first.rect;
            for r in &blocking[1..] {
                let left = combined.left.min(r.rect.left);
                let right = combined.right.max(r.rect.right);
                let top = combined.top.min(r.rect.top);
                let bottom = combined.bottom.max(r.rect.bottom);
                combined = Rect {
                    cx: (left + right) / 2.0,
                    cy: (top + bottom) / 2.0,
                    left,
                    right,
                    top,
                    bottom,
                };
            }
            let lane = reroute_lane(state.data, &points, &combined, &blocking);
            let ordinal = lane
                .as_ref()
                .and_then(|l| lane_ordinals.iter().find(|(k, _)| *k == l.key))
                .map_or(0, |(_, o)| *o);
            let padding = (ordinal + 2) as f64 * 12.0;
            let blocked = Rect {
                cx: combined.cx,
                cy: combined.cy,
                left: combined.left - padding,
                right: combined.right + padding,
                top: combined.top - padding,
                bottom: combined.bottom + padding,
            };
            let mut rerouted = state.reroute_foreign_edge_around_rect(
                e,
                &blocked,
                &mut overrides,
                lane.as_ref(),
            )?;
            let used_scoped = rerouted.is_some();
            if rerouted.is_none() {
                rerouted =
                    state.reroute_foreign_edge_around_labels(e, &blocking, &mut overrides)?;
            }
            if let Some(r) = rerouted {
                points = r;
                overrides.set(e, points.clone());
                if let (Some(lane), true) = (&lane, used_scoped) {
                    match lane_ordinals.iter_mut().find(|(k, _)| *k == lane.key) {
                        Some(entry) => entry.1 = ordinal + 1,
                        None => lane_ordinals.push((lane.key.clone(), ordinal + 1)),
                    }
                }
            } else {
                for r in &blocking {
                    if !polyline_intersects_rect(&points, &r.rect) {
                        continue;
                    }
                    match allowed.iter_mut().find(|(k, _)| *k == r.edge) {
                        Some((_, set)) => {
                            if !set.contains(&e) {
                                set.push(e);
                            }
                        }
                        None => allowed.push((r.edge, vec![e])),
                    }
                }
            }
        }
        if !state.label_still_anchored(e, &points) {
            return Err(Abort::Grid(GridError::new(
                GridErrorCode::RouteNotFound,
                format_args!(
                    "Label anchor was lost for edge \"{}\"",
                    state.data.edges[e].id
                ),
            )));
        }
        state.set_edge_points(e, &points);
    }
    for &(edge, label) in work {
        let Some(reservation) = state.placed_for(edge).copied() else {
            return Err(pass_error(state, edge, pass));
        };
        let points = state.points_for_edge(edge, None);
        let allowed_here = allowed
            .iter()
            .find(|(k, _)| *k == edge)
            .map(|(_, v)| v.clone());
        if !state.label_still_anchored(edge, &points)
            || !state.rect_safe_for_label(
                &reservation.rect,
                edge,
                label,
                None,
                allowed_here.as_deref(),
            )?
        {
            return Err(pass_error(state, edge, pass));
        }
    }
    Ok(())
}

fn pass_error(state: &State, edge: usize, pass: usize) -> Abort {
    let _ = (state, edge);
    Abort::Grid(GridError::new(
        GridErrorCode::RouteNotFound,
        format_args!("Label pass {pass} did not validate"),
    ))
}
