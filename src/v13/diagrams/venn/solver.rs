//! A port of the parts of `@upsetjs/venn.js` 2.0.0 (with its bundled
//! `fmin`) that Mermaid 12.3 uses: the greedy layout refined by Nelder-Mead,
//! the normalization and scaling of the solution, the text centres and the
//! intersection paths. The arithmetic follows the JavaScript operation by
//! operation, with V8's `Math` functions, so the printed numbers match.
//!
//! JavaScript objects keyed by set id iterate their integer-like keys first;
//! [`Solution`] keeps that order.

use crate::fdlibm::atan2;
use crate::jsmath::{acos, cos, sin};
use std::cmp::Ordering;
use std::f64::consts::PI;

const SMALL: f64 = 1e-10;

/// One area of the input: a set (one id) or an intersection.
#[derive(Clone, Debug)]
pub(super) struct Area {
    pub sets: Vec<String>,
    pub size: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Circle {
    pub x: f64,
    pub y: f64,
    pub radius: f64,
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Point {
    pub x: f64,
    pub y: f64,
}

/// An arc of an intersection's outline.
#[derive(Clone, Copy, Debug)]
pub(super) struct Arc {
    pub circle: Circle,
    pub width: f64,
    pub p1: Point,
    pub p2: Point,
    pub large: bool,
}

/// `{[setid]: circle}`, in JavaScript's property order.
#[derive(Clone, Debug, Default)]
pub(super) struct Solution(pub Vec<(String, Circle)>);

impl Solution {
    /// Builds the object from assignments made in this order.
    fn from_assignments(entries: impl IntoIterator<Item = (String, Circle)>) -> Self {
        let mut out: Vec<(String, Circle)> = Vec::new();
        for (k, c) in entries {
            match out.iter_mut().find(|(key, _)| *key == k) {
                Some(slot) => slot.1 = c,
                None => out.push((k, c)),
            }
        }
        Solution(js_key_order(out))
    }

    pub(super) fn get(&self, key: &str) -> Option<Circle> {
        self.0.iter().find(|(k, _)| k == key).map(|(_, c)| *c)
    }

    fn get_mut(&mut self, key: &str) -> Option<&mut Circle> {
        self.0.iter_mut().find(|(k, _)| k == key).map(|(_, c)| c)
    }
}

/// Whether `key` is an array index, which JavaScript objects list first.
fn is_array_index(key: &str) -> Option<u32> {
    if key == "0" {
        return Some(0);
    }
    if key.is_empty() || key.starts_with('0') || !key.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    key.parse::<u32>().ok().filter(|&n| n != u32::MAX)
}

/// Reorders insertion-ordered entries the way `Object.keys` lists them.
fn js_key_order<T>(entries: Vec<(String, T)>) -> Vec<(String, T)> {
    let (mut index, named): (Vec<_>, Vec<_>) = entries
        .into_iter()
        .partition(|(k, _)| is_array_index(k).is_some());
    index.sort_by_key(|(k, _)| is_array_index(k));
    index.extend(named);
    index
}

/// JavaScript's `<` on strings: UTF-16 code unit order.
fn js_str_cmp(a: &str, b: &str) -> Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

/// A comparator returning `a - b` as `Array.prototype.sort` reads it.
fn order(v: f64) -> Ordering {
    if v < 0.0 {
        Ordering::Less
    } else if v > 0.0 {
        Ordering::Greater
    } else {
        Ordering::Equal
    }
}

fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a > b {
        a
    } else {
        b
    }
}

fn js_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a < b {
        a
    } else {
        b
    }
}

fn distance(x1: f64, y1: f64, x2: f64, y2: f64) -> f64 {
    ((x1 - x2) * (x1 - x2) + (y1 - y2) * (y1 - y2)).sqrt()
}

fn dist(a: Circle, b: Circle) -> f64 {
    distance(a.x, a.y, b.x, b.y)
}

// ---------------------------------------------------------------------------
// circleintersection.js

struct InnerPoint {
    x: f64,
    y: f64,
    parent: [usize; 2],
    angle: f64,
}

/// `intersectionArea(circles, stats)`: the area and the outline's arcs.
pub(super) fn intersection_area(circles: &[Circle]) -> (f64, Vec<Arc>) {
    let mut points = Vec::new();
    for i in 0..circles.len() {
        for j in i + 1..circles.len() {
            for p in circle_circle_intersection(circles[i], circles[j]) {
                points.push(InnerPoint {
                    x: p.x,
                    y: p.y,
                    parent: [i, j],
                    angle: 0.0,
                });
            }
        }
    }
    let mut inner: Vec<InnerPoint> = points
        .into_iter()
        .filter(|p| {
            circles
                .iter()
                .all(|c| distance(p.x, p.y, c.x, c.y) < c.radius + SMALL)
        })
        .collect();
    let mut arc_area = 0.0;
    let mut polygon_area = 0.0;
    let mut arcs = Vec::new();
    if inner.len() > 1 {
        let (mut cx, mut cy) = (0.0, 0.0);
        for p in &inner {
            cx += p.x;
            cy += p.y;
        }
        cx /= inner.len() as f64;
        cy /= inner.len() as f64;
        for p in inner.iter_mut() {
            p.angle = atan2(p.x - cx, p.y - cy);
        }
        inner.sort_by(|a, b| order(b.angle - a.angle));
        let mut p2 = inner.len() - 1;
        for i in 0..inner.len() {
            let p1 = &inner[i];
            let q = &inner[p2];
            polygon_area += (q.x + p1.x) * (p1.y - q.y);
            let mid = Point {
                x: (p1.x + q.x) / 2.0,
                y: (p1.y + q.y) / 2.0,
            };
            let mut arc: Option<Arc> = None;
            for j in 0..2 {
                if q.parent.contains(&p1.parent[j]) {
                    let circle = circles[p1.parent[j]];
                    let a1 = atan2(p1.x - circle.x, p1.y - circle.y);
                    let a2 = atan2(q.x - circle.x, q.y - circle.y);
                    let mut angle_diff = a2 - a1;
                    if angle_diff < 0.0 {
                        angle_diff += 2.0 * PI;
                    }
                    let a = a2 - angle_diff / 2.0;
                    let mut width = distance(
                        mid.x,
                        mid.y,
                        circle.x + circle.radius * sin(a),
                        circle.y + circle.radius * cos(a),
                    );
                    if width > circle.radius * 2.0 {
                        width = circle.radius * 2.0;
                    }
                    if arc.is_none_or(|arc| arc.width > width) {
                        arc = Some(Arc {
                            circle,
                            width,
                            p1: Point { x: p1.x, y: p1.y },
                            p2: Point { x: q.x, y: q.y },
                            large: width > circle.radius,
                        });
                    }
                }
            }
            if let Some(arc) = arc {
                arc_area += circle_area(arc.circle.radius, arc.width);
                arcs.push(arc);
                p2 = i;
            }
        }
    } else if let Some(&first) = circles.first() {
        let mut smallest = first;
        for c in &circles[1..] {
            if c.radius < smallest.radius {
                smallest = *c;
            }
        }
        let disjoint = circles
            .iter()
            .any(|c| dist(*c, smallest) > (smallest.radius - c.radius).abs());
        if disjoint {
            arc_area = 0.0;
            polygon_area = 0.0;
        } else {
            arc_area = smallest.radius * smallest.radius * PI;
            arcs.push(Arc {
                circle: smallest,
                p1: Point {
                    x: smallest.x,
                    y: smallest.y + smallest.radius,
                },
                p2: Point {
                    x: smallest.x - SMALL,
                    y: smallest.y + smallest.radius,
                },
                width: smallest.radius * 2.0,
                large: true,
            });
        }
    }
    polygon_area /= 2.0;
    (arc_area + polygon_area, arcs)
}

fn circle_area(r: f64, width: f64) -> f64 {
    r * r * acos(1.0 - width / r) - (r - width) * (width * (2.0 * r - width)).sqrt()
}

fn circle_overlap(r1: f64, r2: f64, d: f64) -> f64 {
    if d >= r1 + r2 {
        return 0.0;
    }
    if d <= (r1 - r2).abs() {
        return PI * js_min(r1, r2) * js_min(r1, r2);
    }
    let w1 = r1 - (d * d - r2 * r2 + r1 * r1) / (2.0 * d);
    let w2 = r2 - (d * d - r1 * r1 + r2 * r2) / (2.0 * d);
    circle_area(r1, w1) + circle_area(r2, w2)
}

fn circle_circle_intersection(p1: Circle, p2: Circle) -> Vec<Point> {
    let d = dist(p1, p2);
    let (r1, r2) = (p1.radius, p2.radius);
    if d >= r1 + r2 || d <= (r1 - r2).abs() {
        return Vec::new();
    }
    let a = (r1 * r1 - r2 * r2 + d * d) / (2.0 * d);
    let h = (r1 * r1 - a * a).sqrt();
    let x0 = p1.x + (a * (p2.x - p1.x)) / d;
    let y0 = p1.y + (a * (p2.y - p1.y)) / d;
    let rx = -(p2.y - p1.y) * (h / d);
    let ry = -(p2.x - p1.x) * (h / d);
    vec![
        Point {
            x: x0 + rx,
            y: y0 - ry,
        },
        Point {
            x: x0 - rx,
            y: y0 + ry,
        },
    ]
}

// ---------------------------------------------------------------------------
// fmin

fn bisect(f: impl Fn(f64) -> f64, mut a: f64, b: f64) -> f64 {
    let f_a = f(a);
    let f_b = f(b);
    let mut delta = b - a;
    if f_a * f_b > 0.0 {
        // fmin throws here, and Mermaid fails to render.
        return f64::NAN;
    }
    if f_a == 0.0 {
        return a;
    }
    if f_b == 0.0 {
        return b;
    }
    for _ in 0..100 {
        delta /= 2.0;
        let mid = a + delta;
        let f_mid = f(mid);
        if f_mid * f_a >= 0.0 {
            a = mid;
        }
        if delta.abs() < 1e-10 || f_mid == 0.0 {
            return mid;
        }
    }
    a + delta
}

fn weighted_sum(ret: &mut [f64], w1: f64, v1: &[f64], w2: f64, v2: &[f64]) {
    for j in 0..ret.len() {
        ret[j] = w1 * v1[j] + w2 * v2[j];
    }
}

/// fmin's `nelderMead` with its default coefficients.
fn nelder_mead(
    f: impl Fn(&[f64]) -> f64,
    x0: Vec<f64>,
    max_iterations: usize,
    min_error_delta: Option<f64>,
) -> Vec<f64> {
    const NON_ZERO_DELTA: f64 = 1.05;
    const ZERO_DELTA: f64 = 0.001;
    const RHO: f64 = 1.0;
    const CHI: f64 = 2.0;
    const PSI: f64 = -0.5;
    const SIGMA: f64 = 0.5;
    let min_error = min_error_delta.unwrap_or(1e-6);
    let min_tolerance = min_error_delta.unwrap_or(1e-5);
    let n = x0.len();
    let mut simplex: Vec<(Vec<f64>, f64)> = Vec::with_capacity(n + 1);
    let fx0 = f(&x0);
    simplex.push((x0.clone(), fx0));
    for i in 0..n {
        let mut point = x0.clone();
        point[i] = if point[i] != 0.0 && !point[i].is_nan() {
            point[i] * NON_ZERO_DELTA
        } else {
            ZERO_DELTA
        };
        let fx = f(&point);
        simplex.push((point, fx));
    }
    let mut centroid = x0.clone();
    let mut reflected = x0.clone();
    let mut contracted = x0.clone();
    let mut expanded = x0;
    for _ in 0..max_iterations {
        simplex.sort_by(|a, b| order(a.1 - b.1));
        let mut max_diff: f64 = 0.0;
        for i in 0..n {
            max_diff = js_max(max_diff, (simplex[0].0[i] - simplex[1].0[i]).abs());
        }
        if (simplex[0].1 - simplex[n].1).abs() < min_error && max_diff < min_tolerance {
            break;
        }
        for (i, c) in centroid.iter_mut().enumerate().take(n) {
            *c = 0.0;
            for point in &simplex[..n] {
                *c += point.0[i];
            }
            *c /= n as f64;
        }
        let worst = simplex[n].clone();
        weighted_sum(&mut reflected, 1.0 + RHO, &centroid, -RHO, &worst.0);
        let reflected_fx = f(&reflected);
        if reflected_fx < simplex[0].1 {
            weighted_sum(&mut expanded, 1.0 + CHI, &centroid, -CHI, &worst.0);
            let expanded_fx = f(&expanded);
            simplex[n] = if expanded_fx < reflected_fx {
                (expanded.clone(), expanded_fx)
            } else {
                (reflected.clone(), reflected_fx)
            };
        } else if reflected_fx >= simplex[n - 1].1 {
            let mut should_reduce = false;
            if reflected_fx > worst.1 {
                weighted_sum(&mut contracted, 1.0 + PSI, &centroid, -PSI, &worst.0);
                let contracted_fx = f(&contracted);
                if contracted_fx < worst.1 {
                    simplex[n] = (contracted.clone(), contracted_fx);
                } else {
                    should_reduce = true;
                }
            } else {
                weighted_sum(
                    &mut contracted,
                    1.0 - PSI * RHO,
                    &centroid,
                    PSI * RHO,
                    &worst.0,
                );
                let contracted_fx = f(&contracted);
                if contracted_fx < reflected_fx {
                    simplex[n] = (contracted.clone(), contracted_fx);
                } else {
                    should_reduce = true;
                }
            }
            if should_reduce {
                let best = simplex[0].0.clone();
                for point in simplex.iter_mut().skip(1) {
                    let current = point.0.clone();
                    weighted_sum(&mut point.0, 1.0 - SIGMA, &best, SIGMA, &current);
                    point.1 = f(&point.0);
                }
            }
        } else {
            simplex[n] = (reflected.clone(), reflected_fx);
        }
    }
    simplex.sort_by(|a, b| order(a.1 - b.1));
    simplex.swap_remove(0).0
}

// ---------------------------------------------------------------------------
// layout.js

fn distance_from_intersect_area(r1: f64, r2: f64, overlap: f64) -> f64 {
    if js_min(r1, r2) * js_min(r1, r2) * PI <= overlap + SMALL {
        return (r1 - r2).abs();
    }
    bisect(|d| circle_overlap(r1, r2, d) - overlap, 0.0, r1 + r2)
}

/// `addMissingAreas`: pairs of sets without an area get one of size 0.
fn add_missing_areas(areas: &[Area]) -> Vec<Area> {
    let mut r = areas.to_vec();
    let key = |a: &str, b: &str| format!("{a};{b}");
    let mut ids: Vec<String> = Vec::new();
    let mut pairs = std::collections::HashSet::new();
    for area in &r {
        match area.sets.len() {
            1 => ids.push(area.sets[0].clone()),
            2 => {
                pairs.insert(area.sets.join(";"));
                pairs.insert(key(&area.sets[1], &area.sets[0]));
            }
            _ => {}
        }
    }
    ids.sort_by(|a, b| js_str_cmp(a, b));
    for i in 0..ids.len() {
        for j in i + 1..ids.len() {
            if !pairs.contains(&key(&ids[i], &ids[j])) {
                r.push(Area {
                    sets: vec![ids[i].clone(), ids[j].clone()],
                    size: 0.0,
                });
            }
        }
    }
    r
}

/// venn.js's default `lossFunction`.
fn loss(circles: &Solution, overlaps: &[Area]) -> f64 {
    let mut output = 0.0;
    for area in overlaps {
        if area.sets.len() == 1 {
            continue;
        }
        let overlap = if area.sets.len() == 2 {
            let (Some(left), Some(right)) =
                (circles.get(&area.sets[0]), circles.get(&area.sets[1]))
            else {
                return f64::NAN;
            };
            circle_overlap(left.radius, right.radius, dist(left, right))
        } else {
            let Some(members) = area
                .sets
                .iter()
                .map(|s| circles.get(s))
                .collect::<Option<Vec<_>>>()
            else {
                return f64::NAN;
            };
            intersection_area(&members).0
        };
        output += 1.0 * (overlap - area.size) * (overlap - area.size);
    }
    output
}

/// `VENN_SEED`.
const VENN_SEED: u32 = 0x2f6b_5a1d;

/// `seededRandom` (mulberry32).
struct Random(u32);

impl Random {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x6d2b_79f5);
        let mut t = self.0;
        t = (t ^ (t >> 15)).wrapping_mul(t | 1);
        t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
        f64::from(t ^ (t >> 14)) / 4_294_967_296.0
    }
}

/// `bestInitialLayout`: the greedy layout, or from 8 areas on the constrained MDS one when
/// its loss is lower.
fn best_initial_layout(areas: &[Area]) -> Solution {
    let (mut initial, _) = greedy_layout(areas);
    if areas.len() >= 8 {
        let constrained = constrained_mds_layout(areas, &mut Random(VENN_SEED));
        let constrained_loss = loss(&constrained, areas);
        let greedy_loss = loss(&initial, areas);
        if constrained_loss + 1e-8 < greedy_loss {
            initial = constrained;
        }
    }
    initial
}

fn dot(a: &[f64], b: &[f64]) -> f64 {
    let mut ret = 0.0;
    for i in 0..a.len() {
        ret += a[i] * b[i];
    }
    ret
}

fn norm2(a: &[f64]) -> f64 {
    dot(a, a).sqrt()
}

fn scale_into(ret: &mut [f64], value: &[f64], c: f64) {
    for i in 0..value.len() {
        ret[i] = value[i] * c;
    }
}

/// `getDistanceMatrices`.
fn distance_matrices(
    areas: &[Area],
    sets: &[&Area],
    setids: &[(String, usize)],
) -> (Vec<Vec<f64>>, Vec<Vec<f64>>) {
    let n = sets.len();
    let mut distances = vec![vec![0.0; n]; n];
    let mut constraints = vec![vec![0.0; n]; n];
    let index = |id: &str| setids.iter().find(|(k, _)| k == id).map(|(_, i)| *i);
    for current in areas.iter().filter(|a| a.sets.len() == 2) {
        let (Some(left), Some(right)) = (index(&current.sets[0]), index(&current.sets[1])) else {
            continue;
        };
        let r1 = (sets[left].size / PI).sqrt();
        let r2 = (sets[right].size / PI).sqrt();
        let d = distance_from_intersect_area(r1, r2, current.size);
        distances[left][right] = d;
        distances[right][left] = d;
        let mut c = 0.0;
        if current.size + 1e-10 >= js_min(sets[left].size, sets[right].size) {
            c = 1.0;
        } else if current.size <= 1e-10 {
            c = -1.0;
        }
        constraints[left][right] = c;
        constraints[right][left] = c;
    }
    (distances, constraints)
}

/// `constrainedMDSGradient`.
fn mds_gradient(
    x: &[f64],
    fxprime: &mut [f64],
    distances: &[Vec<f64>],
    constraints: &[Vec<f64>],
) -> f64 {
    for v in fxprime.iter_mut() {
        *v = 0.0;
    }
    let mut loss = 0.0;
    for i in 0..distances.len() {
        let xi = x[2 * i];
        let yi = x[2 * i + 1];
        for j in i + 1..distances.len() {
            let xj = x[2 * j];
            let yj = x[2 * j + 1];
            let dij = distances[i][j];
            let constraint = constraints[i][j];
            let squared = (xj - xi) * (xj - xi) + (yj - yi) * (yj - yi);
            let d = squared.sqrt();
            let delta = squared - dij * dij;
            if (constraint > 0.0 && d <= dij) || (constraint < 0.0 && d >= dij) {
                continue;
            }
            loss += 2.0 * delta * delta;
            fxprime[2 * i] += 4.0 * delta * (xi - xj);
            fxprime[2 * i + 1] += 4.0 * delta * (yi - yj);
            fxprime[2 * j] += 4.0 * delta * (xj - xi);
            fxprime[2 * j + 1] += 4.0 * delta * (yj - yi);
        }
    }
    loss
}

/// fmin's `GradientPoint`.
#[derive(Clone)]
struct GradientPoint {
    x: Vec<f64>,
    fx: f64,
    fxprime: Vec<f64>,
}

/// fmin's `wolfeLineSearch`.
fn wolfe_line_search(
    f: &dyn Fn(&[f64], &mut [f64]) -> f64,
    pk: &[f64],
    current: &GradientPoint,
    next: &mut GradientPoint,
    a0: f64,
) -> f64 {
    let phi0 = current.fx;
    let phi_prime0 = dot(&current.fxprime, pk);
    let mut phi_old = phi0;
    let mut a_prev = 0.0;
    let mut a = if a0 == 0.0 || a0.is_nan() { 1.0 } else { a0 };
    let c1 = 1e-6;
    let c2 = 0.1;
    let zoom = |lo: f64, high: f64, phi_at_lo: f64, next: &mut GradientPoint| -> f64 {
        let (mut a_lo, mut a_high, mut phi_lo) = (lo, high, phi_at_lo);
        for _ in 0..16 {
            let a = (a_lo + a_high) / 2.0;
            weighted_sum(&mut next.x, 1.0, &current.x, a, pk);
            let phi = f(&next.x, &mut next.fxprime);
            next.fx = phi;
            let phi_prime = dot(&next.fxprime, pk);
            if phi > phi0 + c1 * a * phi_prime0 || phi >= phi_lo {
                a_high = a;
            } else {
                if phi_prime.abs() <= -c2 * phi_prime0 {
                    return a;
                }
                if phi_prime * (a_high - a_lo) >= 0.0 {
                    a_high = a_lo;
                }
                a_lo = a;
                phi_lo = phi;
            }
        }
        0.0
    };
    for iteration in 0..10 {
        weighted_sum(&mut next.x, 1.0, &current.x, a, pk);
        let phi = f(&next.x, &mut next.fxprime);
        next.fx = phi;
        let phi_prime = dot(&next.fxprime, pk);
        if phi > phi0 + c1 * a * phi_prime0 || (iteration > 0 && phi >= phi_old) {
            return zoom(a_prev, a, phi_old, next);
        }
        if phi_prime.abs() <= -c2 * phi_prime0 {
            return a;
        }
        if phi_prime >= 0.0 {
            return zoom(a, a_prev, phi, next);
        }
        phi_old = phi;
        a_prev = a;
        a *= 2.0;
    }
    a
}

/// fmin's `conjugateGradient`.
fn conjugate_gradient(
    f: &dyn Fn(&[f64], &mut [f64]) -> f64,
    initial: &[f64],
    max_iterations: usize,
) -> GradientPoint {
    let mut current = GradientPoint {
        x: initial.to_vec(),
        fx: 0.0,
        fxprime: initial.to_vec(),
    };
    let mut next = current.clone();
    let mut yk = initial.to_vec();
    let mut a = 1.0;
    current.fx = f(&current.x, &mut current.fxprime);
    let mut pk = current.fxprime.clone();
    scale_into(&mut pk, &current.fxprime, -1.0);
    for _ in 0..max_iterations {
        a = wolfe_line_search(f, &pk, &current, &mut next, a);
        if a == 0.0 || a.is_nan() {
            scale_into(&mut pk, &current.fxprime, -1.0);
        } else {
            weighted_sum(&mut yk, 1.0, &next.fxprime, -1.0, &current.fxprime);
            let delta_k = dot(&current.fxprime, &current.fxprime);
            let beta_k = js_max(0.0, dot(&yk, &next.fxprime) / delta_k);
            let old = pk.clone();
            weighted_sum(&mut pk, beta_k, &old, -1.0, &next.fxprime);
            std::mem::swap(&mut current, &mut next);
        }
        if norm2(&current.fxprime) <= 1e-5 {
            break;
        }
    }
    current
}

/// `constrainedMDSLayout`.
fn constrained_mds_layout(areas: &[Area], random: &mut Random) -> Solution {
    let restarts = 10;
    let mut sets: Vec<&Area> = Vec::new();
    let mut setids: Vec<(String, usize)> = Vec::new();
    for area in areas {
        if area.sets.len() == 1 {
            let id = area.sets[0].clone();
            match setids.iter_mut().find(|(k, _)| *k == id) {
                Some(slot) => slot.1 = sets.len(),
                None => setids.push((id, sets.len())),
            }
            sets.push(area);
        }
    }
    let (raw, constraints) = distance_matrices(areas, &sets, &setids);
    let rows: Vec<f64> = raw.iter().map(|r| norm2(r)).collect();
    let norm = norm2(&rows) / raw.len() as f64;
    let distances: Vec<Vec<f64>> = raw
        .iter()
        .map(|row| row.iter().map(|v| v / norm).collect())
        .collect();
    let obj = |x: &[f64], fxprime: &mut [f64]| mds_gradient(x, fxprime, &distances, &constraints);
    let mut best: Option<GradientPoint> = None;
    for _ in 0..restarts {
        let initial: Vec<f64> = (0..distances.len() * 2).map(|_| random.next()).collect();
        let current = conjugate_gradient(&obj, &initial, 500);
        if best.as_ref().is_none_or(|b| current.fx < b.fx) {
            best = Some(current);
        }
    }
    let positions = best.map(|b| b.x).unwrap_or_default();
    Solution::from_assignments(sets.iter().enumerate().map(|(i, set)| {
        (
            set.sets[0].clone(),
            Circle {
                x: positions.get(2 * i).copied().unwrap_or(f64::NAN) * norm,
                y: positions.get(2 * i + 1).copied().unwrap_or(f64::NAN) * norm,
                radius: (set.size / PI).sqrt(),
            },
        )
    }))
}

struct Overlap {
    set: String,
    size: f64,
    weight: f64,
}

/// `greedyLayout`.
fn greedy_layout(areas: &[Area]) -> (Solution, Vec<f64>) {
    let mut assignments = Vec::new();
    let mut sizes: Vec<(String, f64)> = Vec::new();
    let mut overlaps: Vec<(String, Vec<Overlap>)> = Vec::new();
    for area in areas.iter().filter(|a| a.sets.len() == 1) {
        let set = &area.sets[0];
        assignments.push((
            set.clone(),
            Circle {
                x: 1e10,
                y: 1e10,
                radius: (area.size / PI).sqrt(),
            },
        ));
        match sizes.iter_mut().find(|(k, _)| k == set) {
            Some(slot) => slot.1 = area.size,
            None => sizes.push((set.clone(), area.size)),
        }
        match overlaps.iter_mut().find(|(k, _)| k == set) {
            Some(slot) => slot.1.clear(),
            None => overlaps.push((set.clone(), Vec::new())),
        }
    }
    let mut circles = Solution::from_assignments(assignments);
    let overlaps_order = js_key_order(overlaps);
    let mut overlaps = overlaps_order;
    let size_of = |set: &str| sizes.iter().find(|(k, _)| k == set).map(|(_, s)| *s);
    let pairs: Vec<Area> = areas
        .iter()
        .filter(|a| a.sets.len() == 2)
        .cloned()
        .collect();
    for current in &pairs {
        let (left, right) = (&current.sets[0], &current.sets[1]);
        let (Some(ls), Some(rs)) = (size_of(left), size_of(right)) else {
            continue;
        };
        let mut weight = 1.0;
        if current.size + SMALL >= js_min(ls, rs) {
            weight = 0.0;
        }
        for (a, b) in [(left, right), (right, left)] {
            if let Some((_, list)) = overlaps.iter_mut().find(|(k, _)| k == a) {
                list.push(Overlap {
                    set: b.clone(),
                    size: current.size,
                    weight,
                });
            }
        }
    }
    let mut most: Vec<(String, f64)> = overlaps
        .iter()
        .map(|(set, list)| {
            let mut size = 0.0;
            for o in list {
                size += o.size * o.weight;
            }
            (set.clone(), size)
        })
        .collect();
    most.sort_by(|a, b| order(b.1 - a.1));
    let mut positioned: Vec<String> = Vec::new();
    if let Some((first, _)) = most.first() {
        if let Some(c) = circles.get_mut(first) {
            c.x = 0.0;
            c.y = 0.0;
        }
        positioned.push(first.clone());
    }
    for (set_index, _) in most.iter().skip(1) {
        let list = &overlaps.iter().find(|(k, _)| k == set_index).unwrap().1;
        let mut overlap: Vec<&Overlap> = list
            .iter()
            .filter(|o| positioned.contains(&o.set))
            .collect();
        let set = circles.get(set_index).unwrap();
        overlap.sort_by(|a, b| order(b.size - a.size));
        if overlap.is_empty() {
            // venn.js throws 'missing pairwise overlap information'.
            positioned.push(set_index.clone());
            continue;
        }
        let mut points = Vec::new();
        for j in 0..overlap.len() {
            let p1 = circles.get(&overlap[j].set).unwrap();
            let d1 = distance_from_intersect_area(set.radius, p1.radius, overlap[j].size);
            points.push(Point {
                x: p1.x + d1,
                y: p1.y,
            });
            points.push(Point {
                x: p1.x - d1,
                y: p1.y,
            });
            points.push(Point {
                x: p1.x,
                y: p1.y + d1,
            });
            points.push(Point {
                x: p1.x,
                y: p1.y - d1,
            });
            for other in &overlap[j + 1..] {
                let p2 = circles.get(&other.set).unwrap();
                let d2 = distance_from_intersect_area(set.radius, p2.radius, other.size);
                points.extend(circle_circle_intersection(
                    Circle {
                        x: p1.x,
                        y: p1.y,
                        radius: d1,
                    },
                    Circle {
                        x: p2.x,
                        y: p2.y,
                        radius: d2,
                    },
                ));
            }
        }
        let mut best_loss = 1e50;
        let mut best_point = points[0];
        for point in &points {
            let c = circles.get_mut(set_index).unwrap();
            c.x = point.x;
            c.y = point.y;
            let local = loss(&circles, &pairs);
            if local < best_loss {
                best_loss = local;
                best_point = *point;
            }
        }
        let c = circles.get_mut(set_index).unwrap();
        c.x = best_point.x;
        c.y = best_point.y;
        positioned.push(set_index.clone());
    }
    let radii = circles.0.iter().map(|(_, c)| c.radius).collect();
    (circles, radii)
}

/// `fitCircles`: the best initial layout refined with Nelder-Mead.
fn venn(sets: &[Area]) -> Solution {
    let areas = add_missing_areas(sets);
    let mut circles = best_initial_layout(&areas);
    let radii: Vec<f64> = circles.0.iter().map(|(_, c)| c.radius).collect();
    let setids: Vec<String> = circles.0.iter().map(|(k, _)| k.clone()).collect();
    let mut initial = Vec::new();
    for (_, c) in &circles.0 {
        initial.push(c.x);
        initial.push(c.y);
    }
    let positions = nelder_mead(
        |values| {
            let current = Solution(
                setids
                    .iter()
                    .enumerate()
                    .map(|(i, id)| {
                        (
                            id.clone(),
                            Circle {
                                x: values[2 * i],
                                y: values[2 * i + 1],
                                radius: radii[i],
                            },
                        )
                    })
                    .collect(),
            );
            loss(&current, &areas)
        },
        initial,
        500,
        None,
    );
    for (i, (_, c)) in circles.0.iter_mut().enumerate() {
        c.x = positions[2 * i];
        c.y = positions[2 * i + 1];
    }
    circles
}

/// A cluster of circles with its area and bounds.
type SizedCluster = (Vec<(String, Circle)>, f64, Bounds);

struct Bounds {
    x_min: f64,
    x_max: f64,
    y_min: f64,
    y_max: f64,
}

fn bounding_box(circles: &[(String, Circle)]) -> Bounds {
    let mut b = Bounds {
        x_min: f64::INFINITY,
        x_max: f64::NEG_INFINITY,
        y_min: f64::INFINITY,
        y_max: f64::NEG_INFINITY,
    };
    for (_, c) in circles {
        b.x_max = js_max(b.x_max, c.x + c.radius);
    }
    for (_, c) in circles {
        b.x_min = js_min(b.x_min, c.x - c.radius);
    }
    for (_, c) in circles {
        b.y_max = js_max(b.y_max, c.y + c.radius);
    }
    for (_, c) in circles {
        b.y_min = js_min(b.y_min, c.y - c.radius);
    }
    b
}

fn orientate_circles(circles: &mut [(String, Circle)], orientation: f64) {
    circles.sort_by(|a, b| order(b.1.radius - a.1.radius));
    if let Some(&(_, first)) = circles.first() {
        for (_, c) in circles.iter_mut() {
            c.x -= first.x;
            c.y -= first.y;
        }
    }
    if circles.len() == 2 {
        let d = dist(circles[0].1, circles[1].1);
        if d < (circles[1].1.radius - circles[0].1.radius).abs() {
            let c0 = circles[0].1;
            circles[1].1.x = c0.x + c0.radius - circles[1].1.radius - 1e-10;
            circles[1].1.y = c0.y;
        }
    }
    if circles.len() > 1 {
        let rotation = atan2(circles[1].1.x, circles[1].1.y) - orientation;
        let (c, s) = (cos(rotation), sin(rotation));
        for (_, circle) in circles.iter_mut() {
            let (x, y) = (circle.x, circle.y);
            circle.x = c * x - s * y;
            circle.y = s * x + c * y;
        }
    }
    if circles.len() > 2 {
        let mut angle = atan2(circles[2].1.x, circles[2].1.y) - orientation;
        while angle < 0.0 {
            angle += 2.0 * PI;
        }
        while angle > 2.0 * PI {
            angle -= 2.0 * PI;
        }
        if angle > PI {
            let slope = circles[1].1.y / (1e-10 + circles[1].1.x);
            for (_, circle) in circles.iter_mut() {
                let d = (circle.x + slope * circle.y) / (1.0 + slope * slope);
                circle.x = 2.0 * d - circle.x;
                circle.y = 2.0 * d * slope - circle.y;
            }
        }
    }
}

/// `disjointCluster`: groups of transitively overlapping circles.
fn disjoint_cluster(circles: Vec<(String, Circle)>) -> Vec<Vec<(String, Circle)>> {
    let n = circles.len();
    let mut parent: Vec<usize> = (0..n).collect();
    fn find(parent: &mut [usize], i: usize) -> usize {
        if parent[i] != i {
            let root = find(parent, parent[i]);
            parent[i] = root;
        }
        parent[i]
    }
    for i in 0..n {
        for j in i + 1..n {
            let max_distance = circles[i].1.radius + circles[j].1.radius;
            if dist(circles[i].1, circles[j].1) + 1e-10 < max_distance {
                let x_root = find(&mut parent, j);
                let y_root = find(&mut parent, i);
                parent[x_root] = y_root;
            }
        }
    }
    // Keyed by the root circle (venn.js uses its set id, which is unique).
    let mut clusters: Vec<(usize, Vec<(String, Circle)>)> = Vec::new();
    for (i, entry) in circles.into_iter().enumerate() {
        let key = find(&mut parent, i);
        match clusters.iter_mut().find(|(k, _)| *k == key) {
            Some(slot) => slot.1.push(entry),
            None => clusters.push((key, vec![entry])),
        }
    }
    clusters.into_iter().map(|(_, c)| c).collect()
}

/// `normalizeSolution(solution, Math.PI / 2, null)`.
fn normalize_solution(solution: Solution) -> Solution {
    let orientation = PI / 2.0;
    let clusters = disjoint_cluster(solution.0);
    let mut clusters: Vec<SizedCluster> = clusters
        .into_iter()
        .map(|mut cluster| {
            orientate_circles(&mut cluster, orientation);
            let b = bounding_box(&cluster);
            let size = (b.x_max - b.x_min) * (b.y_max - b.y_min);
            (cluster, size, b)
        })
        .collect();
    clusters.sort_by(|a, b| order(b.1 - a.1));
    let mut rest = clusters.into_iter();
    let Some((mut circles, _, mut return_bounds)) = rest.next() else {
        return Solution::default();
    };
    let spacing = (return_bounds.x_max - return_bounds.x_min) / 50.0;
    let rest: Vec<_> = rest.collect();
    let add_cluster = |circles: &mut Vec<(String, Circle)>,
                       return_bounds: &Bounds,
                       cluster: Option<&SizedCluster>,
                       right: bool,
                       bottom: bool| {
        let Some((cluster, _, bounds)) = cluster else {
            return;
        };
        let x_offset = if right {
            return_bounds.x_max - bounds.x_min + spacing
        } else {
            let mut o = return_bounds.x_max - bounds.x_max;
            let centreing = (bounds.x_max - bounds.x_min) / 2.0
                - (return_bounds.x_max - return_bounds.x_min) / 2.0;
            if centreing < 0.0 {
                o += centreing;
            }
            o
        };
        let y_offset = if bottom {
            return_bounds.y_max - bounds.y_min + spacing
        } else {
            let mut o = return_bounds.y_max - bounds.y_max;
            let centreing = (bounds.y_max - bounds.y_min) / 2.0
                - (return_bounds.y_max - return_bounds.y_min) / 2.0;
            if centreing < 0.0 {
                o += centreing;
            }
            o
        };
        for (k, c) in cluster {
            circles.push((
                k.clone(),
                Circle {
                    x: c.x + x_offset,
                    y: c.y + y_offset,
                    radius: c.radius,
                },
            ));
        }
    };
    let mut index = 0;
    while index < rest.len() {
        add_cluster(&mut circles, &return_bounds, rest.get(index), true, false);
        add_cluster(
            &mut circles,
            &return_bounds,
            rest.get(index + 1),
            false,
            true,
        );
        add_cluster(
            &mut circles,
            &return_bounds,
            rest.get(index + 2),
            true,
            true,
        );
        index += 3;
        return_bounds = bounding_box(&circles);
    }
    Solution::from_assignments(circles)
}

/// `scaleSolution(solution, width, height, padding, false)`.
fn scale_solution(solution: Solution, width: f64, height: f64, padding: f64) -> Solution {
    let width = width - 2.0 * padding;
    let height = height - 2.0 * padding;
    let b = bounding_box(&solution.0);
    if b.x_max == b.x_min || b.y_max == b.y_min {
        return solution;
    }
    let x_scaling = width / (b.x_max - b.x_min);
    let y_scaling = height / (b.y_max - b.y_min);
    let scaling = js_min(y_scaling, x_scaling);
    let x_offset = (width - (b.x_max - b.x_min) * scaling) / 2.0;
    let y_offset = (height - (b.y_max - b.y_min) * scaling) / 2.0;
    Solution::from_assignments(solution.0.into_iter().map(|(k, c)| {
        (
            k,
            Circle {
                radius: scaling * c.radius,
                x: padding + x_offset + (c.x - b.x_min) * scaling,
                y: padding + y_offset + (c.y - b.y_min) * scaling,
            },
        )
    }))
}

fn circle_margin(x: f64, y: f64, interior: &[Circle], exterior: &[Circle]) -> f64 {
    let mut margin = interior[0].radius - distance(interior[0].x, interior[0].y, x, y);
    for c in &interior[1..] {
        let m = c.radius - distance(c.x, c.y, x, y);
        if m <= margin {
            margin = m;
        }
    }
    for c in exterior {
        let m = distance(c.x, c.y, x, y) - c.radius;
        if m <= margin {
            margin = m;
        }
    }
    margin
}

fn compute_text_centre(interior: &[Circle], exterior: &[Circle]) -> (Point, bool) {
    let mut points = Vec::new();
    for c in interior {
        points.push((c.x, c.y));
        points.push((c.x + c.radius / 2.0, c.y));
        points.push((c.x - c.radius / 2.0, c.y));
        points.push((c.x, c.y + c.radius / 2.0));
        points.push((c.x, c.y - c.radius / 2.0));
    }
    let mut initial = points[0];
    let mut margin = circle_margin(initial.0, initial.1, interior, exterior);
    for &p in &points[1..] {
        let m = circle_margin(p.0, p.1, interior, exterior);
        if m >= margin {
            initial = p;
            margin = m;
        }
    }
    let solution = nelder_mead(
        |p| -circle_margin(p[0], p[1], interior, exterior),
        vec![initial.0, initial.1],
        500,
        Some(1e-10),
    );
    let ret = Point {
        x: solution[0],
        y: solution[1],
    };
    let mut valid = true;
    for c in interior {
        if distance(ret.x, ret.y, c.x, c.y) > c.radius {
            valid = false;
            break;
        }
    }
    for c in exterior {
        if distance(ret.x, ret.y, c.x, c.y) < c.radius {
            valid = false;
            break;
        }
    }
    if valid {
        return (ret, false);
    }
    if interior.len() == 1 {
        return (
            Point {
                x: interior[0].x,
                y: interior[0].y,
            },
            false,
        );
    }
    let (_, arcs) = intersection_area(interior);
    if arcs.is_empty() {
        return (Point { x: 0.0, y: -1000.0 }, true);
    }
    if arcs.len() == 1 {
        return (
            Point {
                x: arcs[0].circle.x,
                y: arcs[0].circle.y,
            },
            false,
        );
    }
    if !exterior.is_empty() {
        return compute_text_centre(interior, &[]);
    }
    let (mut x, mut y) = (0.0, 0.0);
    for a in &arcs {
        x += a.p1.x;
        y += a.p1.y;
    }
    (
        Point {
            x: x / arcs.len() as f64,
            y: y / arcs.len() as f64,
        },
        false,
    )
}

/// `computeTextCentres`, keyed like `ret[area.sets]`: the sets joined by
/// commas.
fn compute_text_centres(circles: &Solution, areas: &[Area]) -> Vec<(Vec<String>, Point, bool)> {
    let ids: Vec<&String> = circles.0.iter().map(|(k, _)| k).collect();
    let mut overlapped: Vec<Vec<&String>> = vec![Vec::new(); ids.len()];
    for i in 0..ids.len() {
        let a = circles.0[i].1;
        for j in i + 1..ids.len() {
            let b = circles.0[j].1;
            let d = dist(a, b);
            if d + b.radius <= a.radius + 1e-10 {
                overlapped[j].push(ids[i]);
            } else if d + a.radius <= b.radius + 1e-10 {
                overlapped[i].push(ids[j]);
            }
        }
    }
    let mut ret: Vec<(Vec<String>, Point, bool)> = Vec::new();
    for area in areas {
        let mut exclude: Vec<&String> = Vec::new();
        for set in &area.sets {
            if let Some(i) = ids.iter().position(|k| *k == set) {
                exclude.extend(overlapped[i].iter().copied());
            }
        }
        let mut interior = Vec::new();
        let mut exterior = Vec::new();
        for (id, c) in &circles.0 {
            if area.sets.contains(id) {
                interior.push(*c);
            } else if !exclude.contains(&id) {
                exterior.push(*c);
            }
        }
        if interior.is_empty() {
            continue;
        }
        let (centre, disjoint) = compute_text_centre(&interior, &exterior);
        match ret.iter_mut().find(|(k, _, _)| *k == area.sets) {
            Some(slot) => {
                slot.1 = centre;
                slot.2 = disjoint;
            }
            None => ret.push((area.sets.clone(), centre, disjoint)),
        }
    }
    ret
}

/// `Solved`: the circles and the text centres of a laid out diagram.
pub(super) struct Layout {
    pub circles: Solution,
    /// Per area's sets: the centre, and whether it is `disjoint` (not drawn).
    pub text_centres: Vec<(Vec<String>, Point, bool)>,
}

impl Layout {
    /// `visible(centres.get(key))`.
    pub(super) fn visible(&self, sets: &[String]) -> Option<Point> {
        self.text_centres
            .iter()
            .find(|(k, _, _)| k.as_slice() == sets)
            .filter(|(_, _, disjoint)| !disjoint)
            .map(|(_, p, _)| *p)
    }
}

/// `solveVenn`: the solution, normalised, scaled into the box, and the text centres.
pub(super) fn solve(data: &[Area], width: f64, height: f64, padding: f64) -> Layout {
    if data.is_empty() || !data.iter().any(|a| a.sets.len() == 1) {
        return Layout {
            circles: Solution::default(),
            text_centres: Vec::new(),
        };
    }
    let solution = normalize_solution(venn(data));
    let circles = scale_solution(solution, width, height, padding);
    let text_centres = compute_text_centres(&circles, data);
    Layout {
        circles,
        text_centres,
    }
}

/// `RegionArc`.
pub(super) struct RegionArc {
    pub radius: f64,
    pub large: bool,
    pub sweep: bool,
    pub to: Point,
}

/// `RegionPath`.
pub(super) struct RegionPath {
    pub start: Point,
    pub arcs: Vec<RegionArc>,
}

/// `intersectionAreaPath`.
pub(super) fn intersection_area_path(circles: &[Circle]) -> Option<RegionPath> {
    if circles.is_empty() {
        return None;
    }
    let (_, arcs) = intersection_area(circles);
    match arcs.len() {
        0 => None,
        1 => {
            let c = arcs[0].circle;
            let r = c.radius;
            Some(RegionPath {
                start: Point { x: c.x - r, y: c.y },
                arcs: vec![
                    RegionArc {
                        radius: r,
                        large: true,
                        sweep: false,
                        to: Point {
                            x: c.x - r + r * 2.0,
                            y: c.y,
                        },
                    },
                    RegionArc {
                        radius: r,
                        large: true,
                        sweep: false,
                        to: Point { x: c.x - r, y: c.y },
                    },
                ],
            })
        }
        _ => Some(RegionPath {
            start: arcs[0].p2,
            arcs: arcs
                .iter()
                .map(|a| RegionArc {
                    radius: a.circle.radius,
                    large: a.large,
                    sweep: true,
                    to: a.p1,
                })
                .collect(),
        }),
    }
}
