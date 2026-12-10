//! rough.js' pattern fills (`HachureFiller`, `HatchFiller`) and the
//! `hachure-fill` scan-line algorithm they rely on.

use std::cmp::Ordering;

use super::{double_line, offset_opt, FillStyle, Op, OpSet, Options, Point, SetKind};
use crate::jsmath;

/// `Math.round`.
fn js_round(x: f64) -> f64 {
    let f = x.floor();
    if x - f >= 0.5 {
        f + 1.0
    } else {
        f
    }
}

/// `patternFillPolygons`.
///
/// Like rough.js, the fill rotates the polygons in place and back, which
/// can move their points by an ulp: the second pass of a cross-hatch sees
/// the moved points.
pub(super) fn pattern_fill_polygons(mut polygons: Vec<Vec<Point>>, o: &mut Options) -> OpSet {
    match o.fill_style {
        FillStyle::CrossHatch => {
            let mut set = hachure_fill(&mut polygons, o);
            let mut o2 = o.clone();
            o2.hachure_angle = o.hachure_angle + 90.0;
            let set2 = hachure_fill(&mut polygons, &mut o2);
            set.ops.extend(set2.ops);
            set
        }
        _ => hachure_fill(&mut polygons, o),
    }
}

/// `patternFillArc`.
pub(super) fn pattern_fill_arc(
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    start: f64,
    stop: f64,
    o: &mut Options,
) -> OpSet {
    let (cx, cy) = (x, y);
    let mut rx = (width / 2.0).abs();
    let mut ry = (height / 2.0).abs();
    rx += offset_opt(rx * 0.01, o, 1.0);
    ry += offset_opt(ry * 0.01, o, 1.0);
    let (strt, stp) = super::arc_angles(start, stop);
    let increment = (stp - strt) / o.curve_step_count;
    let mut points = Vec::new();
    let mut angle = strt;
    while angle <= stp {
        points.push([cx + rx * jsmath::cos(angle), cy + ry * jsmath::sin(angle)]);
        angle += increment;
    }
    points.push([cx + rx * jsmath::cos(stp), cy + ry * jsmath::sin(stp)]);
    points.push([cx, cy]);
    pattern_fill_polygons(vec![points], o)
}

/// `HachureFiller._fillPolygons`.
fn hachure_fill(polygons: &mut [Vec<Point>], o: &mut Options) -> OpSet {
    let lines = polygon_hachure_lines(polygons, o);
    let mut ops: Vec<Op> = Vec::new();
    for [a, b] in lines {
        ops.extend(double_line(a[0], a[1], b[0], b[1], o, true));
    }
    OpSet {
        kind: SetKind::FillSketch,
        ops,
        path: Default::default(),
    }
}

/// `polygonHachureLines`.
fn polygon_hachure_lines(polygons: &mut [Vec<Point>], o: &mut Options) -> Vec<[Point; 2]> {
    let angle = o.hachure_angle + 90.0;
    let mut gap = o.hachure_gap;
    if gap < 0.0 {
        gap = o.stroke_width * 4.0;
    }
    gap = js_round(gap.max(0.1));
    let mut skip_offset = 1.0;
    if o.roughness >= 1.0 && o.randomizer_next() > 0.7 {
        skip_offset = gap;
    }
    hachure_lines(
        polygons,
        gap,
        angle,
        if skip_offset != 0.0 { skip_offset } else { 1.0 },
    )
}

fn rotate_points(points: &mut [Point], degrees: f64) {
    let angle = (std::f64::consts::PI / 180.0) * degrees;
    let cos = jsmath::cos(angle);
    let sin = jsmath::sin(angle);
    for p in points {
        let [x, y] = *p;
        p[0] = (x * cos) - (y * sin);
        p[1] = (x * sin) + (y * cos);
    }
}

/// `hachureLines` of the `hachure-fill` package (rotation around the origin).
fn hachure_lines(
    polygons: &mut [Vec<Point>],
    gap: f64,
    angle: f64,
    step_offset: f64,
) -> Vec<[Point; 2]> {
    let gap = gap.max(0.1);
    if angle != 0.0 {
        for polygon in polygons.iter_mut() {
            rotate_points(polygon, angle);
        }
    }
    let mut lines = straight_hachure_lines(polygons, gap, step_offset);
    if angle != 0.0 {
        for polygon in polygons.iter_mut() {
            rotate_points(polygon, -angle);
        }
        for line in &mut lines {
            rotate_points(line, -angle);
        }
    }
    lines
}

struct Edge {
    ymin: f64,
    ymax: f64,
    x: f64,
    islope: f64,
}

/// The sign of `a - b` divided by its absolute value, as the comparators
/// of `hachure-fill` compute it.
fn sign_cmp(d: f64) -> Ordering {
    if d > 0.0 {
        Ordering::Greater
    } else if d < 0.0 {
        Ordering::Less
    } else {
        Ordering::Equal
    }
}

fn straight_hachure_lines(polygons: &[Vec<Point>], gap: f64, step_offset: f64) -> Vec<[Point; 2]> {
    let mut vertex_array = Vec::new();
    for polygon in polygons {
        let mut vertices = polygon.clone();
        let (first, last) = (vertices[0], vertices[vertices.len() - 1]);
        if first != last {
            vertices.push(first);
        }
        if vertices.len() > 2 {
            vertex_array.push(vertices);
        }
    }
    let mut lines = Vec::new();
    let gap = gap.max(0.1);
    let mut edges = Vec::new();
    for vertices in &vertex_array {
        for w in vertices.windows(2) {
            let (p1, p2) = (w[0], w[1]);
            if p1[1] != p2[1] {
                let ymin = p1[1].min(p2[1]);
                edges.push(Edge {
                    ymin,
                    ymax: p1[1].max(p2[1]),
                    x: if ymin == p1[1] { p1[0] } else { p2[0] },
                    islope: (p2[0] - p1[0]) / (p2[1] - p1[1]),
                });
            }
        }
    }
    edges.sort_by(|e1, e2| {
        if e1.ymin < e2.ymin {
            return Ordering::Less;
        }
        if e1.ymin > e2.ymin {
            return Ordering::Greater;
        }
        if e1.x < e2.x {
            return Ordering::Less;
        }
        if e1.x > e2.x {
            return Ordering::Greater;
        }
        if e1.ymax == e2.ymax {
            return Ordering::Equal;
        }
        sign_cmp(e1.ymax - e2.ymax)
    });
    if edges.is_empty() {
        return lines;
    }
    let mut edges: std::collections::VecDeque<Edge> = edges.into();
    let mut active: Vec<Edge> = Vec::new();
    let mut y = edges[0].ymin;
    let mut iteration = 0.0;
    while !active.is_empty() || !edges.is_empty() {
        if !edges.is_empty() {
            let mut ix: isize = -1;
            for (i, e) in edges.iter().enumerate() {
                if e.ymin > y {
                    break;
                }
                ix = i as isize;
            }
            for _ in 0..=ix {
                active.push(edges.pop_front().unwrap());
            }
        }
        active.retain(|ae| ae.ymax > y);
        active.sort_by(|a, b| {
            if a.x == b.x {
                Ordering::Equal
            } else {
                sign_cmp(a.x - b.x)
            }
        });
        if (step_offset != 1.0 || iteration % gap == 0.0) && active.len() > 1 {
            let mut i = 0;
            while i + 1 < active.len() {
                let (ce, ne) = (&active[i], &active[i + 1]);
                lines.push([[js_round(ce.x), y], [js_round(ne.x), y]]);
                i += 2;
            }
        }
        y += step_offset;
        for ae in &mut active {
            ae.x += step_offset * ae.islope;
        }
        iteration += 1.0;
    }
    lines
}
