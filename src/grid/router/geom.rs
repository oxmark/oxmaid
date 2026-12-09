//! `layout-utils/geometry.ts` and `layout-utils/helpers.ts`: the parts the
//! grid router uses, with JavaScript number semantics.

use super::types::{Point, RouterRect};
use std::cmp::Ordering;

pub(crate) const PIXEL_EPSILON: f64 = 1.0;

/// JavaScript `Math.max(a, b)`.
#[inline]
pub(crate) fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a > b {
        a
    } else if b > a {
        b
    } else if a == 0.0 && b == 0.0 {
        if a.is_sign_negative() {
            b
        } else {
            a
        }
    } else {
        a
    }
}

/// JavaScript `Math.min(a, b)`.
#[inline]
pub(crate) fn js_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a < b {
        a
    } else if b < a {
        b
    } else if a == 0.0 && b == 0.0 {
        if a.is_sign_negative() {
            a
        } else {
            b
        }
    } else {
        a
    }
}

/// `clamp(v, lo, hi)` from helpers.ts: `Math.max(lo, Math.min(hi, v))`.
#[inline]
pub(crate) fn clamp(v: f64, lo: f64, hi: f64) -> f64 {
    js_max(lo, js_min(hi, v))
}

/// A comparator result as V8's sort reads it: negative is less, NaN and
/// zero are equal.
#[inline]
pub(crate) fn ord(v: f64) -> Ordering {
    if v < 0.0 {
        Ordering::Less
    } else if v > 0.0 {
        Ordering::Greater
    } else {
        Ordering::Equal
    }
}

/// `a || b` on comparator numbers: the first truthy (nonzero, non-NaN).
#[inline]
pub(crate) fn or(a: f64, b: impl FnOnce() -> f64) -> f64 {
    if a != 0.0 && !a.is_nan() {
        a
    } else {
        b()
    }
}

/// `d || tie()` in a comparator: the number's sign, else the tie-breaker.
#[inline]
pub(crate) fn then_num(d: f64, tie: impl FnOnce() -> Ordering) -> Ordering {
    if d != 0.0 && !d.is_nan() {
        ord(d)
    } else {
        tie()
    }
}

/// `compareCodeUnits`: compares strings by UTF-16 code units.
pub(crate) fn compare_code_units(a: &str, b: &str) -> Ordering {
    if a.is_ascii() && b.is_ascii() {
        return a.as_bytes().cmp(b.as_bytes());
    }
    a.encode_utf16().cmp(b.encode_utf16())
}

/// The identity of a number as a JavaScript `Map` key or as its string
/// form: `-0` is `0`.
#[inline]
pub(crate) fn num_key(v: f64) -> u64 {
    if v == 0.0 {
        0
    } else if v.is_nan() {
        f64::NAN.to_bits()
    } else {
        v.to_bits()
    }
}

/// `routingPointKey` as a hashable value.
#[inline]
pub(crate) fn point_key(p: Point) -> (u64, u64) {
    (num_key(p.x), num_key(p.y))
}

/// `rectForNode` (helpers.ts).
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Rect {
    pub cx: f64,
    pub cy: f64,
    pub left: f64,
    pub right: f64,
    pub top: f64,
    pub bottom: f64,
}

impl Rect {
    pub(crate) fn router(&self) -> RouterRect {
        RouterRect {
            left: self.left,
            right: self.right,
            top: self.top,
            bottom: self.bottom,
        }
    }
}

pub(crate) fn rect_for(x: Option<f64>, y: Option<f64>, w: Option<f64>, h: Option<f64>) -> Rect {
    let cx = x.unwrap_or(0.0);
    let cy = y.unwrap_or(0.0);
    let w = w.unwrap_or(40.0);
    let h = h.unwrap_or(40.0);
    Rect {
        cx,
        cy,
        left: cx - w / 2.0,
        right: cx + w / 2.0,
        top: cy - h / 2.0,
        bottom: cy + h / 2.0,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ori {
    H,
    V,
    Z,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Segment {
    pub a: Point,
    pub b: Point,
    pub o: Ori,
}

#[inline]
fn segment_orientation(a: Point, b: Point) -> Ori {
    let dx = (b.x - a.x).abs();
    let dy = (b.y - a.y).abs();
    if dx <= PIXEL_EPSILON && dy <= PIXEL_EPSILON {
        Ori::Z
    } else if dy <= PIXEL_EPSILON {
        Ori::H
    } else {
        Ori::V
    }
}

/// The merged segments of `normalizePolyline` (tolerance 1px), written
/// into `out`.
pub(crate) fn normalized_segments_into(points: &[Point], out: &mut Vec<Segment>) {
    out.clear();
    if points.len() < 2 {
        return;
    }
    let mut current: Option<Segment> = None;
    for w in points.windows(2) {
        let o = segment_orientation(w[0], w[1]);
        if o == Ori::Z {
            continue;
        }
        let next = Segment {
            a: w[0],
            b: w[1],
            o,
        };
        match current.as_mut() {
            None => current = Some(next),
            Some(cur) => {
                if cur.o == next.o {
                    if cur.o == Ori::H
                        && (cur.b.y - next.a.y).abs() <= PIXEL_EPSILON
                        && (cur.a.y - next.a.y).abs() <= PIXEL_EPSILON
                    {
                        cur.b = next.b;
                        continue;
                    }
                    if cur.o == Ori::V
                        && (cur.b.x - next.a.x).abs() <= PIXEL_EPSILON
                        && (cur.a.x - next.a.x).abs() <= PIXEL_EPSILON
                    {
                        cur.b = next.b;
                        continue;
                    }
                }
                out.push(*cur);
                *cur = next;
            }
        }
    }
    if let Some(cur) = current {
        out.push(cur);
    }
}

pub(crate) fn normalized_segments(points: &[Point]) -> Vec<Segment> {
    let mut out = Vec::new();
    normalized_segments_into(points, &mut out);
    out
}

/// `normalizePolyline(points).points`.
pub(crate) fn normalize_polyline(points: &[Point]) -> Vec<Point> {
    if points.len() < 2 {
        return points.to_vec();
    }
    let segments = normalized_segments(points);
    if segments.is_empty() {
        return points.to_vec();
    }
    let mut out = Vec::with_capacity(segments.len() + 1);
    out.push(segments[0].a);
    for s in &segments {
        out.push(s.b);
    }
    out
}

/// `manhattanLength`.
pub(crate) fn manhattan_length(points: &[Point]) -> f64 {
    let mut total = 0.0;
    for w in points.windows(2) {
        total += (w[1].x - w[0].x).abs() + (w[1].y - w[0].y).abs();
    }
    total
}

/// `segmentIntersectsRectInterior`.
fn segment_intersects_rect_interior(a: Point, b: Point, rect: &Rect) -> bool {
    if a.x == b.x && a.y == b.y {
        return false;
    }
    if a.y == b.y {
        let y = a.y;
        let x1 = js_min(a.x, b.x);
        let x2 = js_max(a.x, b.x);
        let crosses = y >= rect.top && y <= rect.bottom;
        let overlaps = js_max(x1, rect.left) < js_min(x2, rect.right);
        return crosses && overlaps;
    }
    if a.x == b.x {
        let x = a.x;
        let y1 = js_min(a.y, b.y);
        let y2 = js_max(a.y, b.y);
        let crosses = x >= rect.left && x <= rect.right;
        let overlaps = js_max(y1, rect.top) < js_min(y2, rect.bottom);
        return crosses && overlaps;
    }
    false
}

/// `polylineIntersectsRect`.
pub(crate) fn polyline_intersects_rect(points: &[Point], rect: &Rect) -> bool {
    points
        .windows(2)
        .any(|w| segment_intersects_rect_interior(w[0], w[1], rect))
}

/// `equalPoint` of routerCompatibility.ts.
#[inline]
pub(crate) fn equal_point(a: Point, b: Point) -> bool {
    (a.x - b.x).abs() <= 1e-6 && (a.y - b.y).abs() <= 1e-6
}

/// Sorts numbers ascending like `sort((a, b) => a - b)`.
pub(crate) fn sort_numbers(values: &mut [f64]) {
    values.sort_by(|a, b| ord(a - b));
}
