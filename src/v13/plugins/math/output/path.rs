//! Outlines and transforms: `packages/plugin-math/src/transform.ts`, and the geometry of its
//! `engine.ts`.

use crate::fdlibm::{cos, hypot, sin};
use crate::v13::core::svg::arc::{ellipse_of, point_at, ArcSegment};
use crate::v13::core::svg::path::PathBuilder;

pub(super) type Point = (f64, f64);

/// `(x, y)` to `(a·x + c·y + e, b·x + d·y + f)`.
pub(super) type Matrix = [f64; 6];

pub(super) const IDENTITY: Matrix = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

pub(super) fn multiply(m: &Matrix, n: &Matrix) -> Matrix {
    [
        m[0] * n[0] + m[2] * n[1],
        m[1] * n[0] + m[3] * n[1],
        m[0] * n[2] + m[2] * n[3],
        m[1] * n[2] + m[3] * n[3],
        m[0] * n[4] + m[2] * n[5] + m[4],
        m[1] * n[4] + m[3] * n[5] + m[5],
    ]
}

pub(super) fn apply(m: &Matrix, (x, y): Point) -> Point {
    (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5])
}

/// The scale of a matrix that scales both axes alike, flips allowed.
pub(super) fn uniform(m: &Matrix) -> Option<f64> {
    let even = m[1] == 0.0 && m[2] == 0.0 && (m[0].abs() - m[3].abs()).abs() <= 1e-9;
    even.then(|| m[0].abs())
}

pub(super) fn translate(x: f64, y: f64) -> Matrix {
    [1.0, 0.0, 0.0, 1.0, x, y]
}

pub(super) fn scale(x: f64, y: f64) -> Matrix {
    [x, 0.0, 0.0, y, 0.0, 0.0]
}

pub(super) fn rotate(degrees: f64, cx: f64, cy: f64) -> Matrix {
    let rad = degrees * std::f64::consts::PI / 180.0;
    let (cos, sin) = (cos(rad), sin(rad));
    [
        cos,
        sin,
        -sin,
        cos,
        cx * (1.0 - cos) + cy * sin,
        cy * (1.0 - cos) - cx * sin,
    ]
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Segment {
    Move(Point),
    Line(Point),
    Curve(Point, Point, Point),
    Arc(ArcSegment),
    Close,
}

/// Writes `segments`, none of which is an arc, through `m`.
pub(super) fn draw(b: &mut PathBuilder, segments: &[Segment], m: &Matrix) {
    for segment in segments {
        match *segment {
            Segment::Move(p) => {
                let (x, y) = apply(m, p);
                b.move_to(x, y);
            }
            Segment::Line(p) => {
                let (x, y) = apply(m, p);
                b.line_to(x, y);
            }
            Segment::Curve(p, q, r) => {
                let (x1, y1) = apply(m, p);
                let (x2, y2) = apply(m, q);
                let (x, y) = apply(m, r);
                b.curve_to(x1, y1, x2, y2, x, y);
            }
            // MathJax only strokes its arcs.
            Segment::Arc(_) => {}
            Segment::Close => {
                b.close();
            }
        }
    }
}

fn ring(b: &mut PathBuilder, points: impl Iterator<Item = Point>) {
    for (i, (x, y)) in points.enumerate() {
        if i == 0 {
            b.move_to(x, y);
        } else {
            b.line_to(x, y);
        }
    }
    b.close();
}

/// A closed polygon, wound clockwise on screen.
pub(super) fn polygon(b: &mut PathBuilder, points: &[Point]) {
    let mut area = 0.0;
    for (i, &(x0, y0)) in points.iter().enumerate() {
        let (x1, y1) = points[(i + 1) % points.len()];
        area += x0 * y1 - x1 * y0;
    }
    if area < 0.0 {
        ring(b, points.iter().rev().copied());
    } else {
        ring(b, points.iter().copied());
    }
}

/// A full ellipse as two arcs, anticlockwise for a hole.
pub(super) fn ellipse(b: &mut PathBuilder, (cx, cy): Point, rx: f64, ry: f64, hole: bool) {
    b.move_to(cx - rx, cy);
    b.arc_to(rx, ry, 0.0, false, !hole, cx + rx, cy);
    b.arc_to(rx, ry, 0.0, false, !hole, cx - rx, cy);
    b.close();
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Cap {
    Butt,
    Round,
    Square,
}

/// The filled outline of a stroked line.
pub(super) fn stroke(b: &mut PathBuilder, line: &[Point], width: f64, cap: Cap) {
    let h = width / 2.0;
    for (i, pair) in line.windows(2).enumerate() {
        let ((x0, y0), (x1, y1)) = (pair[0], pair[1]);
        let len = hypot(x1 - x0, y1 - y0);
        if len == 0.0 {
            continue;
        }
        let (ux, uy) = ((x1 - x0) / len, (y1 - y0) / len);
        let (nx, ny) = (-uy * h, ux * h);
        let extend = |end: bool| if cap == Cap::Square && end { h } else { 0.0 };
        let (before, after) = (extend(i == 0), extend(i + 2 == line.len()));
        let (ax, ay) = (x0 - ux * before, y0 - uy * before);
        let (bx, by) = (x1 + ux * after, y1 + uy * after);
        polygon(
            b,
            &[
                (ax + nx, ay + ny),
                (bx + nx, by + ny),
                (bx - nx, by - ny),
                (ax - nx, ay - ny),
            ],
        );
    }
    for (i, &(x, y)) in line.iter().enumerate() {
        if cap == Cap::Round {
            ellipse(b, (x, y), h, h, false);
        } else if i != 0 && i != line.len() - 1 {
            polygon(
                b,
                &[
                    (x - h, y - h),
                    (x + h, y - h),
                    (x + h, y + h),
                    (x - h, y + h),
                ],
            );
        }
    }
}

/// Left, top, right and bottom.
pub(super) type Clip = [f64; 4];

/// The lines a curve becomes.
const STEPS: usize = 16;

/// The subpaths of `segments` through `m`, their curves made of lines.
pub(super) fn flatten(segments: &[Segment], m: &Matrix, close: bool) -> Vec<Vec<Point>> {
    let mut out: Vec<Vec<Point>> = Vec::new();
    let (mut at, mut start) = ((0.0, 0.0), (0.0, 0.0));
    for segment in segments {
        if let Segment::Move(p) = *segment {
            (at, start) = (p, p);
            out.push(vec![apply(m, p)]);
            continue;
        }
        let Some(line) = out.last_mut() else { continue };
        match *segment {
            Segment::Move(_) => {}
            Segment::Line(p) => {
                at = p;
                line.push(apply(m, p));
            }
            Segment::Curve(p1, p2, p3) => {
                let (x, y) = at;
                for i in 1..=STEPS {
                    let t = i as f64 / STEPS as f64;
                    let u = 1.0 - t;
                    let mix = |a: f64, b: f64, c: f64, d: f64| {
                        u * u * u * a + 3.0 * u * u * t * b + 3.0 * u * t * t * c + t * t * t * d
                    };
                    line.push(apply(
                        m,
                        (mix(x, p1.0, p2.0, p3.0), mix(y, p1.1, p2.1, p3.1)),
                    ));
                }
                at = p3;
            }
            Segment::Arc(arc) => {
                let end = (arc.x, arc.y);
                if at != end {
                    if let Some(e) = ellipse_of(at.0, at.1, &arc) {
                        for k in 1..STEPS {
                            let t = e.t1 + (e.dt * k as f64) / STEPS as f64;
                            line.push(apply(m, point_at(&e, t)));
                        }
                    }
                    line.push(apply(m, end));
                }
                at = end;
            }
            Segment::Close => {
                at = start;
                if close {
                    line.push(line[0]);
                }
            }
        }
    }
    out
}

/// Sutherland and Hodgman's: what of `polygon` is in `clip`.
pub(super) fn clip_polygon(polygon: Vec<Point>, clip: &Clip) -> Vec<Point> {
    let mut out = polygon;
    for (edge, &bound) in clip.iter().enumerate() {
        let along = |p: Point| if edge % 2 == 0 { p.0 } else { p.1 };
        let inside = |p: Point| {
            if edge < 2 {
                along(p) >= bound
            } else {
                along(p) <= bound
            }
        };
        let input = std::mem::take(&mut out);
        for (i, &cur) in input.iter().enumerate() {
            let prev = input[(i + input.len() - 1) % input.len()];
            let cut = || {
                let t = (bound - along(prev)) / (along(cur) - along(prev));
                if edge % 2 == 0 {
                    (bound, prev.1 + t * (cur.1 - prev.1))
                } else {
                    (prev.0 + t * (cur.0 - prev.0), bound)
                }
            };
            if inside(cur) {
                if !inside(prev) {
                    out.push(cut());
                }
                out.push(cur);
            } else if inside(prev) {
                out.push(cut());
            }
        }
    }
    out
}

/// Whether all the points `segments` name are in `clip`.
pub(super) fn within(segments: &[Segment], m: &Matrix, clip: &Clip) -> bool {
    let is_in = |p: Point| {
        let (x, y) = apply(m, p);
        !(x < clip[0] || y < clip[1] || x > clip[2] || y > clip[3])
    };
    segments.iter().all(|segment| match *segment {
        Segment::Move(p) | Segment::Line(p) => is_in(p),
        Segment::Curve(p, q, r) => is_in(p) && is_in(q) && is_in(r),
        Segment::Arc(arc) => is_in((arc.x, arc.y)),
        Segment::Close => true,
    })
}

pub(super) fn ring_of(b: &mut PathBuilder, points: &[Point]) {
    ring(b, points.iter().copied());
}
