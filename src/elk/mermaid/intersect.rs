//! A node's `intersect` function: the helpers of
//! `rendering-elements/intersect/` (`intersect-rect.js`, `-polygon.js`,
//! `-ellipse.js`, `-circle.js`, `-line.js`) and the outline each Mermaid shape
//! builds its `node.intersect` from (`rendering-elements/shapes/*.ts`).
//!
//! A shape's `intersect` closes over the layout node, so it is evaluated on the
//! node's current center and size ([`Bounds`]).

use std::fmt;
use std::rc::Rc;

use super::geometry::P;

/// The node a shape's `intersect` reads: its center and size at call time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Bounds {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// The outline a node's `intersect` function follows.
#[derive(Clone, Default)]
pub(crate) enum Outline {
    /// No `intersect` function (groups; nodes the caller has none for).
    #[default]
    None,
    /// `intersect.rect(node, point)`: `rect`, `squareRect`, `roundedRect`,
    /// `classBox`, `erBox`, `requirementBox`, `note`, `forkJoin`, ...
    Rect,
    /// `intersect.ellipse(node, rx, ry, point)`; `intersect.circle(node, r,
    /// point)` is the ellipse with `rx = ry = r` (`circle`, `stateStart`,
    /// `stateEnd`, `doublecircle`, `usecaseEllipse`, ...).
    Ellipse { rx: f64, ry: f64 },
    /// `intersect.polygon(node, points, point)`, with the shape's points in its
    /// own frame (`diamond`/`question`, `hexagon`, `stadium`, `subroutine`, ...).
    Polygon(Vec<P>),
    /// The vertical cylinders (`cylinder.ts`, `linedCylinder.ts`): the box
    /// intersection moved onto the elliptic cap.
    Cylinder { rx: f64, ry: f64 },
    /// `tiltedCylinder.ts` (`h-cyl`): the same along the horizontal axis.
    TiltedCylinder { rx: f64, ry: f64 },
    /// Any other `intersect(node, point)`.
    Custom(Rc<dyn Fn(Bounds, P) -> P>),
}

impl fmt::Debug for Outline {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Outline::None => f.write_str("None"),
            Outline::Rect => f.write_str("Rect"),
            Outline::Ellipse { rx, ry } => write!(f, "Ellipse({rx}, {ry})"),
            Outline::Polygon(p) => write!(f, "Polygon({p:?})"),
            Outline::Cylinder { rx, ry } => write!(f, "Cylinder({rx}, {ry})"),
            Outline::TiltedCylinder { rx, ry } => write!(f, "TiltedCylinder({rx}, {ry})"),
            Outline::Custom(_) => f.write_str("Custom"),
        }
    }
}

impl Outline {
    /// Whether the node has an `intersect` function.
    pub fn is_some(&self) -> bool {
        !matches!(self, Outline::None)
    }

    /// `node.intersect(point)`, or `None` when the node has none.
    pub fn intersect(&self, node: Bounds, point: P) -> Option<P> {
        self.intersect_query(node, point, None)
    }

    /// `node.intersect(withLineIntersectionOrigin(point, origin))`: where the
    /// line from `origin` to `point` meets the outline, for the shapes whose
    /// `intersect` honours a line origin (`intersect.rect`, `.ellipse` and
    /// `.polygon`, and the cylinders built on `intersect.rect`).
    pub fn intersect_from(&self, node: Bounds, point: P, origin: P) -> Option<P> {
        self.intersect_query(node, point, Some(origin))
    }

    fn intersect_query(&self, node: Bounds, point: P, origin: Option<P>) -> Option<P> {
        let rect = |point: P| match origin {
            Some(o) => intersect_polygon_from(
                node,
                &[
                    P::new(0.0, 0.0),
                    P::new(node.width, 0.0),
                    P::new(node.width, node.height),
                    P::new(0.0, node.height),
                ],
                point,
                o,
            ),
            None => intersect_rect(node, point),
        };
        Some(match self {
            Outline::None => return None,
            Outline::Rect => rect(point),
            Outline::Ellipse { rx, ry } => match origin {
                Some(o) => intersect_ellipse_from(node, *rx, *ry, point, o),
                None => intersect_ellipse(node, *rx, *ry, point),
            },
            Outline::Polygon(points) => match origin {
                Some(o) => intersect_polygon_from(node, points, point, o),
                None => intersect_polygon(node, points, point),
            },
            Outline::Cylinder { rx, ry } => {
                let (rx, ry) = (*rx, *ry);
                let mut pos = rect(point);
                let x = pos.x - node.x;
                if rx != 0.0
                    && (x.abs() < node.width / 2.0
                        || (x.abs() == node.width / 2.0
                            && (pos.y - node.y).abs() > node.height / 2.0 - ry))
                {
                    let mut y = ry * ry * (1.0 - (x * x) / (rx * rx));
                    if y > 0.0 {
                        y = y.sqrt();
                    }
                    y = ry - y;
                    if point.y - node.y > 0.0 {
                        y = -y;
                    }
                    pos.y += y;
                }
                pos
            }
            Outline::TiltedCylinder { rx, ry } => {
                let (rx, ry) = (*rx, *ry);
                let mut pos = rect(point);
                let y = pos.y - node.y;
                if ry != 0.0
                    && (y.abs() < node.height / 2.0
                        || (y.abs() == node.height / 2.0
                            && (pos.x - node.x).abs() > node.width / 2.0 - rx))
                {
                    let mut x = rx * rx * (1.0 - (y * y) / (ry * ry));
                    if x != 0.0 {
                        x = x.abs().sqrt();
                    }
                    x = rx - x;
                    if point.x - node.x > 0.0 {
                        x = -x;
                    }
                    pos.x += x;
                }
                pos
            }
            Outline::Custom(f) => f(node, point),
        })
    }
}

/// `intersectRect`.
pub(crate) fn intersect_rect(node: Bounds, point: P) -> P {
    let x = node.x;
    let y = node.y;
    let dx = point.x - x;
    let dy = point.y - y;
    let mut w = node.width / 2.0;
    let mut h = node.height / 2.0;
    let (sx, sy);
    if dy.abs() * w > dx.abs() * h {
        // Intersection is top or bottom of rect.
        if dy < 0.0 {
            h = -h;
        }
        sx = if dy == 0.0 { 0.0 } else { (h * dx) / dy };
        sy = h;
    } else {
        // Intersection is left or right of rect.
        if dx < 0.0 {
            w = -w;
        }
        sx = w;
        sy = if dx == 0.0 { 0.0 } else { (w * dy) / dx };
    }
    P {
        x: x + sx,
        y: y + sy,
    }
}

/// `intersectEllipse`.
pub(crate) fn intersect_ellipse(node: Bounds, rx: f64, ry: f64, point: P) -> P {
    let cx = node.x;
    let cy = node.y;
    let px = cx - point.x;
    let py = cy - point.y;
    let det = (rx * rx * py * py + ry * ry * px * px).sqrt();
    let mut dx = ((rx * ry * px) / det).abs();
    if point.x < cx {
        dx = -dx;
    }
    let mut dy = ((rx * ry * py) / det).abs();
    if point.y < cy {
        dy = -dy;
    }
    P {
        x: cx + dx,
        y: cy + dy,
    }
}

/// `intersectEllipse` for a line from `origin` to `point`; where the line
/// misses the ellipse, the plain intersection towards `point`.
pub(crate) fn intersect_ellipse_from(node: Bounds, rx: f64, ry: f64, point: P, origin: P) -> P {
    let (cx, cy) = (node.x, node.y);
    let origin_x = origin.x - cx;
    let origin_y = origin.y - cy;
    let delta_x = point.x - origin.x;
    let delta_y = point.y - origin.y;
    let rx_squared = rx * rx;
    let ry_squared = ry * ry;
    let a = (delta_x * delta_x) / rx_squared + (delta_y * delta_y) / ry_squared;
    let b = (2.0 * origin_x * delta_x) / rx_squared + (2.0 * origin_y * delta_y) / ry_squared;
    let c = (origin_x * origin_x) / rx_squared + (origin_y * origin_y) / ry_squared - 1.0;
    let discriminant = b * b - 4.0 * a * c;
    if a > 0.0 && discriminant >= 0.0 {
        let root = discriminant.sqrt();
        // The intersection nearest `point`: the largest parameter in [0, 1].
        let best = [(-b - root) / (2.0 * a), (-b + root) / (2.0 * a)]
            .into_iter()
            .filter(|v| (0.0..=1.0).contains(v))
            .fold(None, |m: Option<f64>, v| Some(m.map_or(v, |m| m.max(v))));
        if let Some(t) = best {
            return P {
                x: origin.x + t * delta_x,
                y: origin.y + t * delta_y,
            };
        }
    }
    intersect_ellipse(node, rx, ry, point)
}

/// `intersectCircle`.
pub(crate) fn intersect_circle(node: Bounds, rx: f64, point: P) -> P {
    intersect_ellipse(node, rx, rx, point)
}

/// `intersectLine`: where segment `q1 q2` meets the line through `p1 p2`.
pub(crate) fn intersect_line(p1: P, p2: P, q1: P, q2: P) -> Option<P> {
    let a1 = p2.y - p1.y;
    let b1 = p1.x - p2.x;
    let c1 = p2.x * p1.y - p1.x * p2.y;
    let r3 = a1 * q1.x + b1 * q1.y + c1;
    let r4 = a1 * q2.x + b1 * q2.y + c1;
    let epsilon = 1e-6;
    if r3 != 0.0 && r4 != 0.0 && same_sign(r3, r4) {
        return None;
    }
    let a2 = q2.y - q1.y;
    let b2 = q1.x - q2.x;
    let c2 = q2.x * q1.y - q1.x * q2.y;
    let r1 = a2 * p1.x + b2 * p1.y + c2;
    let r2 = a2 * p2.x + b2 * p2.y + c2;
    if r1.abs() < epsilon && r2.abs() < epsilon && same_sign(r1, r2) {
        return None;
    }
    let denom = a1 * b2 - a2 * b1;
    if denom == 0.0 {
        return None;
    }
    let x = (b1 * c2 - b2 * c1) / denom;
    let y = (a2 * c1 - a1 * c2) / denom;
    Some(P { x, y })
}

fn same_sign(r1: f64, r2: f64) -> bool {
    r1 * r2 > 0.0
}

/// `intersectPolygon`.
pub(crate) fn intersect_polygon(node: Bounds, poly_points: &[P], point: P) -> P {
    intersect_polygon_from(node, poly_points, point, P::new(node.x, node.y))
}

/// `intersectPolygon` for a line from `origin` (the node's centre when no
/// line origin is given) to `point`.
pub(crate) fn intersect_polygon_from(node: Bounds, poly_points: &[P], point: P, origin: P) -> P {
    let x1 = node.x;
    let y1 = node.y;
    let mut intersections: Vec<P> = Vec::new();
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    for entry in poly_points {
        min_x = min_x.min(entry.x);
        min_y = min_y.min(entry.y);
    }
    let left = x1 - node.width / 2.0 - min_x;
    let top = y1 - node.height / 2.0 - min_y;
    for i in 0..poly_points.len() {
        let p1 = poly_points[i];
        let p2 = poly_points[if i < poly_points.len() - 1 { i + 1 } else { 0 }];
        if let Some(intersect) = intersect_line(
            origin,
            point,
            P {
                x: left + p1.x,
                y: top + p1.y,
            },
            P {
                x: left + p2.x,
                y: top + p2.y,
            },
        ) {
            intersections.push(intersect);
        }
    }
    if intersections.is_empty() {
        return P { x: x1, y: y1 };
    }
    if intersections.len() > 1 {
        // More intersections, find the one nearest to edge end point
        let dist = |p: &P| {
            let dx = p.x - point.x;
            let dy = p.y - point.y;
            (dx * dx + dy * dy).sqrt()
        };
        intersections.sort_by(|p, q| {
            let (dp, dq) = (dist(p), dist(q));
            if dp < dq {
                std::cmp::Ordering::Less
            } else if dp == dq {
                std::cmp::Ordering::Equal
            } else {
                std::cmp::Ordering::Greater
            }
        });
    }
    intersections[0]
}

/// `question.ts`'s outline (`diamond`): a square diamond of side `width`.
pub(crate) fn question_points(width: f64) -> Vec<P> {
    let s = width;
    vec![
        P::new(s / 2.0, 0.0),
        P::new(s, -s / 2.0),
        P::new(s / 2.0, -s),
        P::new(0.0, -s / 2.0),
    ]
}

/// `cylinder.ts`/`linedCylinder.ts` radii for a cylinder of drawn width `w`.
pub(crate) fn cylinder_radii(w: f64) -> (f64, f64) {
    let rx = w / 2.0;
    (rx, rx / (2.5 + w / 50.0))
}

/// `tiltedCylinder.ts` radii for a cylinder of drawn height `h`.
pub(crate) fn tilted_cylinder_radii(h: f64) -> (f64, f64) {
    let ry = h / 2.0;
    (ry / (2.5 + h / 50.0), ry)
}
