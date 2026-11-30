use super::Region;
use std::collections::BTreeMap;
use std::f64::consts::{PI, TAU};

const EPSILON: f64 = 1e-8;

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Point {
    pub x: f64,
    pub y: f64,
}

impl Point {
    fn distance(self, other: Self) -> f64 {
        (self.x - other.x).hypot(self.y - other.y)
    }
    fn offset(self, x: f64, y: f64) -> Self {
        Self {
            x: self.x + x,
            y: self.y + y,
        }
    }
    fn angle(self, other: Self) -> f64 {
        (other.y - self.y).atan2(other.x - self.x)
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Circle {
    pub center: Point,
    pub radius: f64,
}

impl Circle {
    fn contains(self, p: Point) -> bool {
        self.center.distance(p) <= self.radius + EPSILON
    }

    fn at(self, angle: f64) -> Point {
        self.center
            .offset(self.radius * angle.cos(), self.radius * angle.sin())
    }
}

pub(super) enum Boundary {
    Empty,
    Circle(Circle),
    Arcs(Vec<Arc>),
}

pub(super) struct Arc {
    pub from: Point,
    pub to: Point,
    pub radius: f64,
    pub sweep: f64,
}

impl Boundary {
    fn area(&self) -> f64 {
        match self {
            Self::Empty => 0.0,
            Self::Circle(circle) => PI * circle.radius * circle.radius,
            Self::Arcs(arcs) => arcs
                .iter()
                .map(|arc| {
                    let triangle = arc.from.x * arc.to.y - arc.to.x * arc.from.y;
                    let segment = arc.radius.powi(2) * (arc.sweep - arc.sweep.sin());
                    (triangle + segment) / 2.0
                })
                .sum::<f64>()
                .max(0.0),
        }
    }
}

pub(super) fn boundary(circles: &[Circle]) -> Boundary {
    let Some(smallest) = circles
        .iter()
        .min_by(|a, b| a.radius.total_cmp(&b.radius))
        .copied()
    else {
        return Boundary::Empty;
    };
    if circles.iter().all(|circle| {
        circle.center.distance(smallest.center) + smallest.radius <= circle.radius + EPSILON
    }) {
        return Boundary::Circle(smallest);
    }
    let mut points = Vec::new();
    for (i, &a) in circles.iter().enumerate() {
        for &b in &circles[i + 1..] {
            if let Some(intersections) = crossings(a, b) {
                for p in intersections {
                    if circles.iter().all(|circle| circle.contains(p))
                        && !points.iter().any(|q| p.distance(*q) < EPSILON)
                    {
                        points.push(p);
                    }
                }
            }
        }
    }
    if points.len() < 2 {
        return Boundary::Empty;
    }
    let center = mean(points.iter().copied(), points.len());
    points.sort_by(|a, b| center.angle(*a).total_cmp(&center.angle(*b)));
    let mut arcs = Vec::with_capacity(points.len());
    for (&from, &to) in points.iter().zip(points.iter().cycle().skip(1)) {
        let arc = circles
            .iter()
            .filter_map(|circle| {
                let distance = |point| (circle.center.distance(point) - circle.radius).abs();
                if distance(from) > EPSILON || distance(to) > EPSILON {
                    return None;
                }
                let start = circle.center.angle(from);
                let sweep = (circle.center.angle(to) - start).rem_euclid(TAU);
                let midpoint = circle.at(start + sweep / 2.0);
                circles
                    .iter()
                    .all(|circle| circle.contains(midpoint))
                    .then_some(Arc {
                        from,
                        to,
                        radius: circle.radius,
                        sweep,
                    })
            })
            .min_by(|a, b| a.sweep.total_cmp(&b.sweep));
        if let Some(arc) = arc {
            arcs.push(arc);
        }
    }
    if arcs.len() == points.len() {
        Boundary::Arcs(arcs)
    } else {
        Boundary::Empty
    }
}

fn crossings(a: Circle, b: Circle) -> Option<[Point; 2]> {
    let distance = a.center.distance(b.center);
    if distance <= (a.radius - b.radius).abs() || distance >= a.radius + b.radius {
        return None;
    }
    let axial = (a.radius.powi(2) - b.radius.powi(2) + distance.powi(2)) / (2.0 * distance);
    let transverse = (a.radius.powi(2) - axial.powi(2)).max(0.0).sqrt();
    let dx = (b.center.x - a.center.x) / distance;
    let dy = (b.center.y - a.center.y) / distance;
    let center = a.center.offset(axial * dx, axial * dy);
    Some([
        center.offset(-transverse * dy, transverse * dx),
        center.offset(transverse * dy, -transverse * dx),
    ])
}

fn lens_area(a: f64, b: f64, distance: f64) -> f64 {
    if distance >= a + b {
        return 0.0;
    }
    if distance <= (a - b).abs() {
        return PI * a.min(b).powi(2);
    }
    let angle = |r: f64, s: f64| {
        2.0 * ((distance.powi(2) + r.powi(2) - s.powi(2)) / (2.0 * distance * r))
            .clamp(-1.0, 1.0)
            .acos()
    };
    let segment = |r: f64, sweep: f64| r.powi(2) * (sweep - sweep.sin()) / 2.0;
    segment(a, angle(a, b)) + segment(b, angle(b, a))
}

fn desired_distance(a: f64, b: f64, overlap: f64) -> f64 {
    let mut near = (a - b).abs();
    let mut far = a + b;
    for _ in 0..42 {
        let mid = (near + far) / 2.0;
        if lens_area(a, b, mid) > overlap {
            near = mid;
        } else {
            far = mid;
        }
    }
    (near + far) / 2.0
}

struct Target {
    members: Vec<usize>,
    size: f64,
}

pub(super) fn layout(regions: &[Region]) -> (BTreeMap<&str, usize>, Vec<Circle>, Vec<Region>) {
    let max_size = regions
        .iter()
        .filter(|r| r.sets.len() == 1)
        .map(|r| r.size)
        .fold(1.0_f64, f64::max);
    let mut indices = BTreeMap::new();
    let mut circles = Vec::<Circle>::new();
    let mut names = Vec::new();
    for region in regions.iter().filter(|r| r.sets.len() == 1) {
        let radius = (region.size.max(0.0) / max_size / PI).sqrt();
        let next = circles.len();
        let index = *indices.entry(region.sets[0].as_str()).or_insert(next);
        if index == next {
            circles.push(Circle::default());
            names.push(region.sets[0].as_str());
        }
        circles[index].radius = radius;
    }
    let size = |index: usize| PI * circles[index].radius.powi(2);
    let mut pair_sizes = BTreeMap::new();
    let mut shared = Vec::new();
    for region in regions.iter().filter(|r| r.sets.len() > 1) {
        let members: Vec<_> = region
            .sets
            .iter()
            .filter_map(|id| indices.get(id.as_str()).copied())
            .collect();
        let normalized = region.size.max(0.0) / max_size;
        if members.len() == 2 {
            let key = pair(members[0], members[1]);
            let capacity = size(key.0).min(size(key.1));
            pair_sizes.insert(key, normalized.min(capacity));
        } else if members.len() > 2 {
            let capacity = members
                .iter()
                .map(|&i| size(i))
                .fold(f64::INFINITY, f64::min);
            shared.push(Target {
                members,
                size: normalized.min(capacity),
            });
        }
    }
    // Render every inferred region so it can carry authored styles and text.
    let mut implicit = Vec::new();
    for region in &shared {
        for (i, &a) in region.members.iter().enumerate() {
            for &b in &region.members[i + 1..] {
                pair_sizes.entry(pair(a, b)).or_insert_with(|| {
                    let overlap = size(a).min(size(b)) / 4.0;
                    let mut sets = vec![names[a].to_owned(), names[b].to_owned()];
                    sets.sort();
                    implicit.push(Region {
                        sets,
                        size: overlap * max_size,
                        label: None,
                    });
                    overlap
                });
            }
        }
    }
    for i in 1..circles.len() {
        let (before, after) = circles.split_at_mut(i);
        let circle = &mut after[0];
        let best = before
            .iter()
            .enumerate()
            .max_by(|(a, _), (b, _)| {
                pair_sizes
                    .get(&(*a, i))
                    .copied()
                    .unwrap_or(0.0)
                    .total_cmp(&pair_sizes.get(&(*b, i)).copied().unwrap_or(0.0))
            })
            .map(|(index, anchor)| (index, *anchor))
            .unwrap_or_default();
        let overlap = pair_sizes.get(&(best.0, i)).copied().unwrap_or(0.0);
        let travel = desired_distance(circle.radius, best.1.radius, overlap)
            + if overlap == 0.0 { 0.05 } else { 0.0 };
        let candidates = Circle {
            center: best.1.center,
            radius: travel,
        };
        let mut best_score = f64::INFINITY;
        for k in 0..24 {
            let point = candidates.at(TAU * k as f64 / 24.0);
            let score: f64 = before
                .iter()
                .enumerate()
                .map(|(j, other)| {
                    let actual =
                        lens_area(circle.radius, other.radius, point.distance(other.center));
                    let expected = pair_sizes.get(&(j, i)).copied().unwrap_or(0.0);
                    (actual - expected).powi(2)
                })
                .sum();
            if score < best_score {
                best_score = score;
                circle.center = point;
            }
        }
    }
    if circles.len() >= 3 {
        optimize(&mut circles, &pair_sizes, &shared);
    }
    (indices, circles, implicit)
}

fn pair(a: usize, b: usize) -> (usize, usize) {
    (a.min(b), a.max(b))
}

fn optimize(circles: &mut [Circle], pairs: &BTreeMap<(usize, usize), f64>, shared: &[Target]) {
    let mut step = 0.12;
    for _ in 0..18 {
        for i in 1..circles.len() {
            let score = |items: &[Circle]| -> f64 {
                let circle = items[i];
                let by_pair: f64 = items
                    .iter()
                    .enumerate()
                    .filter(|(j, _)| *j != i)
                    .map(|(j, other)| {
                        let actual = lens_area(
                            circle.radius,
                            other.radius,
                            circle.center.distance(other.center),
                        );
                        let expected = pairs.get(&pair(i, j)).copied().unwrap_or(0.0);
                        (actual - expected).powi(2)
                    })
                    .sum();
                let by_union: f64 = shared
                    .iter()
                    .filter(|set| set.members.contains(&i))
                    .map(|set| {
                        let circles: Vec<_> =
                            set.members.iter().map(|&index| items[index]).collect();
                        (boundary(&circles).area() - set.size).powi(2)
                    })
                    .sum();
                by_pair + by_union
            };
            let center = circles[i].center;
            let mut best = (center, score(circles));
            for (dx, dy) in [(step, 0.0), (-step, 0.0), (0.0, step), (0.0, -step)] {
                if i == 1 && dy != 0.0 {
                    continue;
                }
                circles[i].center = center.offset(dx, dy);
                let value = score(circles);
                if value < best.1 {
                    best = (circles[i].center, value);
                }
            }
            circles[i].center = best.0;
        }
        step *= 0.81;
    }
}

pub(super) fn fit(circles: &mut [Circle], width: f64, height: f64, padding: f64) {
    if circles.is_empty() {
        return;
    }
    let left = circles
        .iter()
        .map(|c| c.center.x - c.radius)
        .fold(f64::INFINITY, f64::min);
    let right = circles
        .iter()
        .map(|c| c.center.x + c.radius)
        .fold(f64::NEG_INFINITY, f64::max);
    let top = circles
        .iter()
        .map(|c| c.center.y - c.radius)
        .fold(f64::INFINITY, f64::min);
    let bottom = circles
        .iter()
        .map(|c| c.center.y + c.radius)
        .fold(f64::NEG_INFINITY, f64::max);
    let scale = ((width - 2.0 * padding).max(1.0) / (right - left).max(EPSILON))
        .min((height - 2.0 * padding).max(1.0) / (bottom - top).max(EPSILON));
    for c in circles {
        c.center.x = width / 2.0 + (c.center.x - (left + right) / 2.0) * scale;
        c.center.y = height / 2.0 + (c.center.y - (top + bottom) / 2.0) * scale;
        c.radius *= scale;
    }
}

pub(super) fn label_center(interior: &[Circle], exterior: &[Circle]) -> Option<(Point, f64)> {
    let smallest = interior.iter().map(|c| c.radius).reduce(f64::min)?;
    let margin = |p: Point| {
        let inside = interior
            .iter()
            .map(|c| c.radius - c.center.distance(p))
            .fold(f64::INFINITY, f64::min);
        exterior
            .iter()
            .map(|c| c.center.distance(p) - c.radius)
            .fold(inside, f64::min)
    };
    let center = mean(interior.iter().map(|c| c.center), interior.len());
    let mut best = (center, margin(center));
    if let Boundary::Arcs(arcs) = boundary(interior) {
        let point = mean(arcs.iter().map(|arc| arc.from), arcs.len());
        if margin(point) > best.1 {
            best = (point, margin(point));
        }
    }
    for circle in interior {
        for point in std::iter::once(circle.center).chain((0..8).map(|i| {
            Circle {
                center: circle.center,
                radius: circle.radius / 2.0,
            }
            .at(TAU * i as f64 / 8.0)
        })) {
            let score = margin(point);
            if score > best.1 {
                best = (point, score);
            }
        }
    }
    let mut step = smallest / 4.0;
    for _ in 0..22 {
        let center = best.0;
        for (x, y) in [(step, 0.0), (-step, 0.0), (0.0, step), (0.0, -step)] {
            let point = center.offset(x, y);
            let score = margin(point);
            if score > best.1 {
                best = (point, score);
            }
        }
        step *= 0.73;
    }
    if best.1 < 0.0 && !exterior.is_empty() {
        return label_center(interior, &[]);
    }
    (best.1 >= -EPSILON).then_some((best.0, best.1.max(0.0)))
}

fn mean(points: impl Iterator<Item = Point>, len: usize) -> Point {
    let sum = points.fold(Point::default(), |sum, p| sum.offset(p.x, p.y));
    Point {
        x: sum.x / len as f64,
        y: sum.y / len as f64,
    }
}
