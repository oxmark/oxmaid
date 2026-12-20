//! `direction/crossingIndex.ts`: sorted indexes that answer the post-processing
//! passes' crossing, line and box queries without scanning every segment.

use crate::grid::hash::HashMap;

use super::super::{jmax, jmin, Pt};
use super::geometry::{
    distance_to_segment, same_axis_overlap, segment_overlaps_rect, segments_strictly_cross,
    RectEntry, Seg,
};

/// `countBelow`: how many sorted values are `< limit` (or `<= limit`).
fn count_below(values: &[f64], limit: f64, or_equal: bool) -> usize {
    let (mut low, mut high) = (0, values.len());
    while low < high {
        let mid = (low + high) >> 1;
        let v = values[mid];
        if v < limit || (or_equal && v == limit) {
            low = mid + 1;
        } else {
            high = mid;
        }
    }
    low
}

struct Span {
    at: f64,
    from: f64,
    to: f64,
}

/// `StabCounter`: a Fenwick tree of spans sorted by their line.
struct StabCounter {
    at: Vec<f64>,
    from: Vec<Vec<f64>>,
    to: Vec<Vec<f64>>,
}

fn sorted_f64(mut v: Vec<f64>) -> Vec<f64> {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    v
}

impl StabCounter {
    fn new(spans: Vec<Span>) -> StabCounter {
        let mut kept: Vec<Span> = spans
            .into_iter()
            .filter(|s| s.from < s.to && !s.at.is_nan())
            .collect();
        kept.sort_by(|a, b| a.at.partial_cmp(&b.at).unwrap_or(std::cmp::Ordering::Equal));
        let at: Vec<f64> = kept.iter().map(|s| s.at).collect();
        let mut from = vec![Vec::new()];
        let mut to = vec![Vec::new()];
        for node in 1..=kept.len() {
            let held = &kept[node - (node & node.wrapping_neg())..node];
            from.push(sorted_f64(held.iter().map(|s| s.from).collect()));
            to.push(sorted_f64(held.iter().map(|s| s.to).collect()));
        }
        StabCounter { at, from, to }
    }

    fn below(&self, end: usize, through: f64) -> i64 {
        let mut count = 0i64;
        let mut node = end;
        while node > 0 {
            count += count_below(&self.from[node], through, false) as i64
                - count_below(&self.to[node], through, true) as i64;
            node -= node & node.wrapping_neg();
        }
        count
    }

    #[allow(clippy::neg_cmp_op_on_partial_ord)] // NaN bounds count nothing, as in TS.
    fn count(&self, after: f64, before: f64, through: f64) -> i64 {
        if !(after < before) {
            return 0;
        }
        let start = count_below(&self.at, after, true);
        let end = count_below(&self.at, before, false);
        if end > start {
            self.below(end, through) - self.below(start, through)
        } else {
            0
        }
    }
}

/// `CountTable`: remembers the counter's answers.
struct CountTable {
    counter: StabCounter,
    memo: std::cell::RefCell<HashMap<[u64; 3], i64>>,
}

fn key_bits(v: f64) -> u64 {
    if v == 0.0 {
        0
    } else {
        v.to_bits()
    }
}

impl CountTable {
    fn count(&self, after: f64, before: f64, through: f64) -> i64 {
        if after.is_nan() || before.is_nan() || through.is_nan() {
            return self.counter.count(after, before, through);
        }
        let key = [key_bits(after), key_bits(before), key_bits(through)];
        if let Some(&c) = self.memo.borrow().get(&key) {
            return c;
        }
        let c = self.counter.count(after, before, through);
        self.memo.borrow_mut().insert(key, c);
        c
    }
}

/// `buildSegmentCrossingIndex`.
pub(crate) struct CrossingIndex {
    crossing_verticals: CountTable,
    crossing_horizontals: CountTable,
    epsilon: f64,
}

impl CrossingIndex {
    pub fn new<'a>(segments: impl IntoIterator<Item = &'a Seg>, epsilon: f64) -> CrossingIndex {
        let mut horizontal = Vec::new();
        let mut vertical = Vec::new();
        for s in segments {
            if s.horizontal {
                horizontal.push(Span {
                    at: s.a.y,
                    from: jmin(s.a.x, s.b.x) + epsilon,
                    to: jmax(s.a.x, s.b.x) - epsilon,
                });
            } else {
                vertical.push(Span {
                    at: s.a.x,
                    from: jmin(s.a.y, s.b.y) + epsilon,
                    to: jmax(s.a.y, s.b.y) - epsilon,
                });
            }
        }
        CrossingIndex {
            crossing_verticals: CountTable {
                counter: StabCounter::new(vertical),
                memo: Default::default(),
            },
            crossing_horizontals: CountTable {
                counter: StabCounter::new(horizontal),
                memo: Default::default(),
            },
            epsilon,
        }
    }

    pub fn count<'a>(&self, queried: impl IntoIterator<Item = &'a Seg>) -> i64 {
        let e = self.epsilon;
        let mut count = 0;
        for s in queried {
            count += if s.horizontal {
                self.crossing_verticals
                    .count(jmin(s.a.x, s.b.x) + e, jmax(s.a.x, s.b.x) - e, s.a.y)
            } else {
                self.crossing_horizontals.count(
                    jmin(s.a.y, s.b.y) + e,
                    jmax(s.a.y, s.b.y) - e,
                    s.a.x,
                )
            };
        }
        count
    }

    pub fn count_one(&self, s: &Seg) -> i64 {
        self.count(std::iter::once(s))
    }
}

/// `countSegmentCrossings`.
pub(crate) fn count_segment_crossings(first: &[Seg], second: &[Seg], epsilon: f64) -> i64 {
    let mut count = 0;
    for one in first {
        for other in second {
            if segments_strictly_cross(one.a, one.b, other.a, other.b, epsilon) {
                count += 1;
            }
        }
    }
    count
}

fn strictly_within(value: f64, a: f64, b: f64, e: f64) -> bool {
    value > jmin(a, b) + e && value < jmax(a, b) - e
}

fn flagged_segments_cross(one: &Seg, other: &Seg, e: f64) -> bool {
    if !((one.horizontal && other.vertical) || (one.vertical && other.horizontal)) {
        return false;
    }
    let (h, v) = if one.horizontal {
        (one, other)
    } else {
        (other, one)
    };
    strictly_within(v.a.x, h.a.x, h.b.x, e) && strictly_within(h.a.y, v.a.y, v.b.y, e)
}

/// `countFlaggedSegmentCrossings`.
pub(crate) fn count_flagged_segment_crossings(first: &[Seg], second: &[Seg], epsilon: f64) -> i64 {
    let mut count = 0;
    for one in first {
        for other in second {
            if flagged_segments_cross(one, other, epsilon) {
                count += 1;
            }
        }
    }
    count
}

/// `countCrossingsWithOthersUpTo`.
pub(crate) fn count_crossings_with_others_up_to(
    index: &CrossingIndex,
    segments: &[Seg],
    own: &[Seg],
    epsilon: f64,
    limit: i64,
) -> i64 {
    let mut count = 0;
    for s in segments {
        let one = std::slice::from_ref(s);
        count += index.count(one) - count_flagged_segment_crossings(one, own, epsilon);
        if count > limit {
            return count;
        }
    }
    count
}

/// `Sorted`: items ordered by a numeric key (NaN keys dropped).
pub(crate) struct Sorted<T> {
    keys: Vec<f64>,
    items: Vec<T>,
}

impl<T> Sorted<T> {
    pub fn new(items: impl IntoIterator<Item = T>, key: impl Fn(&T) -> f64) -> Sorted<T> {
        let mut pairs: Vec<(f64, T)> = items
            .into_iter()
            .map(|t| (key(&t), t))
            .filter(|(k, _)| !k.is_nan())
            .collect();
        pairs.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        let (keys, items) = pairs.into_iter().unzip();
        Sorted { keys, items }
    }

    /// The items whose key is in `low ..= high`.
    #[allow(clippy::neg_cmp_op_on_partial_ord)] // NaN keys stay in, as in TS.
    pub fn within(&self, low: f64, high: f64) -> impl Iterator<Item = &T> + '_ {
        let start = count_below(&self.keys, low, false);
        self.keys[start..]
            .iter()
            .zip(&self.items[start..])
            .take_while(move |(k, _)| !(**k > high))
            .map(|(_, t)| t)
    }

    pub fn count_within(&self, low: f64, high: f64) -> usize {
        count_below(&self.keys, high, true).saturating_sub(count_below(&self.keys, low, false))
    }
}

/// A route's bends and the segments others must not touch (`RouteShape`).
pub(crate) struct RouteShape {
    pub bends: Vec<Pt>,
    pub touch_segments: Vec<Seg>,
}

/// `shapesTouchAtBend`.
pub(crate) fn shapes_touch_at_bend(
    first: &RouteShape,
    second: &RouteShape,
    tolerance: f64,
) -> bool {
    let touches = |bends: &[Pt], segs: &[Seg]| {
        bends.iter().any(|&b| {
            segs.iter()
                .any(|s| distance_to_segment(b, s.a, s.b) < tolerance)
        })
    };
    touches(&first.bends, &second.touch_segments) || touches(&second.bends, &first.touch_segments)
}

fn line_of(s: &Seg) -> f64 {
    if s.horizontal {
        s.a.y
    } else {
        s.a.x
    }
}

/// A path probed against the track conflict index (`TrackPath`).
pub(crate) struct TrackPath<'a> {
    pub segments: &'a [Seg],
    pub bends: &'a [Pt],
    pub touch_segments: &'a [Seg],
}

/// `buildTrackConflictIndex`.
pub(crate) struct TrackConflictIndex {
    horizontals: Sorted<(usize, Seg)>,
    verticals: Sorted<(usize, Seg)>,
    bends_by_x: Sorted<(usize, Pt)>,
    bends_by_y: Sorted<(usize, Pt)>,
    line_tolerance: f64,
    min_shared: f64,
    touch_tolerance: f64,
}

impl TrackConflictIndex {
    pub fn new<'a>(
        routes: impl IntoIterator<Item = (usize, &'a RouteShape)>,
        line_tolerance: f64,
        min_shared: f64,
        touch_tolerance: f64,
    ) -> TrackConflictIndex {
        let mut segments = Vec::new();
        let mut bends = Vec::new();
        for (owner, shape) in routes {
            for s in &shape.touch_segments {
                segments.push((owner, *s));
            }
            for b in &shape.bends {
                bends.push((owner, *b));
            }
        }
        TrackConflictIndex {
            horizontals: Sorted::new(segments.iter().filter(|s| s.1.horizontal).copied(), |s| {
                s.1.a.y
            }),
            verticals: Sorted::new(segments.iter().filter(|s| !s.1.horizontal).copied(), |s| {
                s.1.a.x
            }),
            bends_by_x: Sorted::new(bends.iter().copied(), |b| b.1.x),
            bends_by_y: Sorted::new(bends.iter().copied(), |b| b.1.y),
            line_tolerance,
            min_shared,
            touch_tolerance,
        }
    }

    /// `conflicts`: the owners (in discovery order) that conflict with `path`, up to `limit`.
    pub fn conflicts(&self, path: &TrackPath, except: Option<usize>, limit: usize) -> Vec<usize> {
        let mut found: Vec<usize> = Vec::new();
        let mut add = |owner: usize| -> bool {
            if Some(owner) != except && !found.contains(&owner) {
                found.push(owner);
            }
            Some(owner) != except && found.len() >= limit
        };
        let line_reach = self.line_tolerance + 1.0;
        let touch_reach = self.touch_tolerance + 1.0;
        for s in path.segments {
            let line = line_of(s);
            let same = if s.horizontal {
                &self.horizontals
            } else {
                &self.verticals
            };
            for (owner, other) in same.within(line - line_reach, line + line_reach) {
                if same_axis_overlap(s, other, self.line_tolerance) >= self.min_shared
                    && add(*owner)
                {
                    return found;
                }
            }
        }
        for &b in path.bends {
            for (owner, other) in self
                .horizontals
                .within(b.y - touch_reach, b.y + touch_reach)
            {
                if distance_to_segment(b, other.a, other.b) < self.touch_tolerance && add(*owner) {
                    return found;
                }
            }
            for (owner, other) in self.verticals.within(b.x - touch_reach, b.x + touch_reach) {
                if distance_to_segment(b, other.a, other.b) < self.touch_tolerance && add(*owner) {
                    return found;
                }
            }
        }
        for s in path.touch_segments {
            let line = line_of(s);
            let near = if s.horizontal {
                &self.bends_by_y
            } else {
                &self.bends_by_x
            };
            for (owner, other) in near.within(line - touch_reach, line + touch_reach) {
                if distance_to_segment(*other, s.a, s.b) < self.touch_tolerance && add(*owner) {
                    return found;
                }
            }
        }
        found
    }
}

/// `buildRectHitIndex`.
pub(crate) struct RectHitIndex<'a> {
    by_left: Sorted<&'a RectEntry>,
    by_top: Sorted<&'a RectEntry>,
    widest: f64,
    tallest: f64,
    buffer: f64,
}

impl<'a> RectHitIndex<'a> {
    pub fn new(rects: &'a [RectEntry], buffer: f64) -> RectHitIndex<'a> {
        let widest = rects
            .iter()
            .fold(0.0, |m, e| jmax(m, e.rect.right - e.rect.left));
        let tallest = rects
            .iter()
            .fold(0.0, |m, e| jmax(m, e.rect.bottom - e.rect.top));
        RectHitIndex {
            by_left: Sorted::new(rects.iter(), |e| e.rect.left),
            by_top: Sorted::new(rects.iter(), |e| e.rect.top),
            widest,
            tallest,
            buffer,
        }
    }

    pub fn hits(&self, a: Pt, b: Pt, exclude: &[&str]) -> bool {
        let reach = self.buffer + 1.0;
        let x = (jmin(a.x, b.x) - self.widest - reach, jmax(a.x, b.x) + reach);
        let y = (
            jmin(a.y, b.y) - self.tallest - reach,
            jmax(a.y, b.y) + reach,
        );
        let test = |e: &&RectEntry| {
            !exclude.contains(&e.id.as_str()) && segment_overlaps_rect(a, b, &e.rect, self.buffer)
        };
        if self.by_left.count_within(x.0, x.1) <= self.by_top.count_within(y.0, y.1) {
            self.by_left.within(x.0, x.1).any(test)
        } else {
            self.by_top.within(y.0, y.1).any(test)
        }
    }
}

/// `buildSegmentLineIndex` over `(owner, segment)` entries.
pub(crate) struct SegmentLineIndex<T> {
    horizontals: Sorted<(T, Seg)>,
    verticals: Sorted<(T, Seg)>,
}

impl<T: Copy> SegmentLineIndex<T> {
    pub fn new(entries: impl IntoIterator<Item = (T, Seg)>) -> SegmentLineIndex<T> {
        let all: Vec<(T, Seg)> = entries.into_iter().collect();
        SegmentLineIndex {
            horizontals: Sorted::new(all.iter().filter(|e| e.1.horizontal).copied(), |e| e.1.a.y),
            verticals: Sorted::new(all.iter().filter(|e| !e.1.horizontal).copied(), |e| e.1.a.x),
        }
    }

    pub fn same_axis_near(&self, s: &Seg, reach: f64) -> impl Iterator<Item = &(T, Seg)> + '_ {
        let line = line_of(s);
        if s.horizontal {
            &self.horizontals
        } else {
            &self.verticals
        }
        .within(line - reach, line + reach)
    }
}

/// `countCrossingsPerRoute`: (crossings per route in order, total).
pub(crate) fn count_crossings_per_route<'a>(
    segments_of: impl IntoIterator<Item = (usize, &'a [Seg])>,
    index: &CrossingIndex,
    epsilon: f64,
) -> (Vec<(usize, i64)>, f64) {
    let mut by_route = Vec::new();
    let mut twice = 0i64;
    for (route, segs) in segments_of {
        let count = index.count(segs) - count_segment_crossings(segs, segs, epsilon);
        by_route.push((route, count));
        twice += count;
    }
    (by_route, twice as f64 / 2.0)
}
