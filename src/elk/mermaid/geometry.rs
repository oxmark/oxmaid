//! `geometry.ts`: border tests and border intersections of node boxes and
//! outlines.

/// `P`: a point.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub(crate) struct P {
    pub x: f64,
    pub y: f64,
}

impl P {
    pub const fn new(x: f64, y: f64) -> P {
        P { x, y }
    }
}

/// `RectLike`: a box by its center.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub(crate) struct RectLike {
    /// Center x.
    pub x: f64,
    /// Center y.
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub padding: Option<f64>,
}

/// `NodeLike`: a node's `intersect` function, if it has one.
pub(crate) type NodeLike<'a> = Option<&'a dyn Fn(P) -> P>;

pub(crate) const EPS: f64 = 1.0;
pub(crate) const PUSH_OUT: f64 = 10.0;

/// JavaScript's `Math.hypot` of two numbers.
pub(crate) fn hypot(a: f64, b: f64) -> f64 {
    a.hypot(b)
}

/// JavaScript's `Math.sign`.
pub(crate) fn js_sign(v: f64) -> f64 {
    if v > 0.0 {
        1.0
    } else if v < 0.0 {
        -1.0
    } else {
        v
    }
}

/// JavaScript's `Math.min` of two numbers (NaN wins).
pub(crate) fn js_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a < b || (a == b && a.is_sign_negative()) {
        a
    } else {
        b
    }
}

/// JavaScript's `Math.max` of two numbers (NaN wins).
pub(crate) fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a > b || (a == b && a.is_sign_positive()) {
        a
    } else {
        b
    }
}

/// `onBorder` (default tolerance 0.5).
pub(crate) fn on_border(bounds: &RectLike, p: P, tol: f64) -> bool {
    let half_w = bounds.width / 2.0;
    let half_h = bounds.height / 2.0;
    let left = bounds.x - half_w;
    let right = bounds.x + half_w;
    let top = bounds.y - half_h;
    let bottom = bounds.y + half_h;

    let on_left = (p.x - left).abs() <= tol && p.y >= top - tol && p.y <= bottom + tol;
    let on_right = (p.x - right).abs() <= tol && p.y >= top - tol && p.y <= bottom + tol;
    let on_top = (p.y - top).abs() <= tol && p.x >= left - tol && p.x <= right + tol;
    let on_bottom = (p.y - bottom).abs() <= tol && p.x >= left - tol && p.x <= right + tol;
    on_left || on_right || on_top || on_bottom
}

/// `intersection`: where the segment from `inside_point` to `outside_point`
/// meets the border of the box.
pub(crate) fn intersection(node: &RectLike, outside_point: P, inside_point: P) -> P {
    let x = node.x;
    let y = node.y;

    // `r` starts as the distance from the inside point to the border in x,
    // which both branches below overwrite.
    let w = node.width / 2.0;
    let r;
    let h = node.height / 2.0;

    let q_ = (outside_point.y - inside_point.y).abs();
    let r_ = (outside_point.x - inside_point.x).abs();

    if (y - outside_point.y).abs() * w > (x - outside_point.x).abs() * h {
        // Intersection is top or bottom of rect.
        let q = if inside_point.y < outside_point.y {
            outside_point.y - h - y
        } else {
            y - h - outside_point.y
        };
        r = (r_ * q) / q_;
        let mut res = P {
            x: if inside_point.x < outside_point.x {
                inside_point.x + r
            } else {
                inside_point.x - r_ + r
            },
            y: if inside_point.y < outside_point.y {
                inside_point.y + q_ - q
            } else {
                inside_point.y - q_ + q
            },
        };
        // Keep axis-constant special-cases only
        if r_ == 0.0 {
            res.x = outside_point.x;
        }
        if q_ == 0.0 {
            res.y = outside_point.y;
        }
        res
    } else {
        // Intersection on sides of rect
        r = if inside_point.x < outside_point.x {
            outside_point.x - w - x
        } else {
            x - w - outside_point.x
        };
        let q = (q_ * r) / r_;
        let mut x_ = if inside_point.x < outside_point.x {
            inside_point.x + r_ - r
        } else {
            inside_point.x - r_ + r
        };
        let mut y_ = if inside_point.y < outside_point.y {
            inside_point.y + q
        } else {
            inside_point.y - q
        };
        // Only handle axis-constant cases
        if r_ == 0.0 {
            x_ = outside_point.x;
        }
        if q_ == 0.0 {
            y_ = outside_point.y;
        }
        P { x: x_, y: y_ }
    }
}

/// `outsideNode`: whether the point is on or outside the box border.
pub(crate) fn outside_node(node: &RectLike, point: P) -> bool {
    let dx = (point.x - node.x).abs();
    let dy = (point.y - node.y).abs();
    let w = node.width / 2.0;
    let h = node.height / 2.0;
    dx >= w || dy >= h
}

/// `ensureTrulyOutside` (default push [`PUSH_OUT`]).
pub(crate) fn ensure_truly_outside(bounds: &RectLike, p: P, push: f64) -> P {
    let dx = (p.x - bounds.x).abs();
    let dy = (p.y - bounds.y).abs();
    let w = bounds.width / 2.0;
    let h = bounds.height / 2.0;
    if (dx - w).abs() < EPS || (dy - h).abs() < EPS {
        let dir_x = p.x - bounds.x;
        let dir_y = p.y - bounds.y;
        let len = (dir_x * dir_x + dir_y * dir_y).sqrt();
        if len > 0.0 {
            return P {
                x: bounds.x + (dir_x / len) * (len + push),
                y: bounds.y + (dir_y / len) * (len + push),
            };
        }
    }
    p
}

/// `makeInsidePoint`.
pub(crate) fn make_inside_point(bounds: &RectLike, outside: P, center: P) -> P {
    let is_vertical = (outside.x - bounds.x).abs() < EPS;
    let is_horizontal = (outside.y - bounds.y).abs() < EPS;
    P {
        x: if is_vertical {
            outside.x
        } else if outside.x < bounds.x {
            bounds.x - bounds.width / 4.0
        } else {
            bounds.x + bounds.width / 4.0
        },
        y: if is_horizontal { outside.y } else { center.y },
    }
}

/// `tryNodeIntersect`.
pub(crate) fn try_node_intersect(node: NodeLike, bounds: &RectLike, outside: P) -> Option<P> {
    let intersect = node?;
    let res = intersect(outside);
    let wrong_side =
        (outside.x < bounds.x && res.x > bounds.x) || (outside.x > bounds.x && res.x < bounds.x);
    if wrong_side {
        return None;
    }
    let dist = hypot(outside.x - res.x, outside.y - res.y);
    if dist <= EPS {
        return None;
    }
    Some(res)
}

/// `fallbackIntersection`.
pub(crate) fn fallback_intersection(bounds: &RectLike, outside: P, center: P) -> P {
    let inside = make_inside_point(bounds, outside, center);
    intersection(bounds, outside, inside)
}

/// Bisection steps used to walk a ray onto the node outline.
const OUTLINE_RAY_STEPS: usize = 20;

/// How far off an axis a departure may sit and still count as axis-aligned.
const DEPARTURE_AXIS_EPS: f64 = 1e-6;

/// `insideOutline`: whether a point lies inside the node's outline.
fn inside_outline(node: NodeLike, centre: P, probe: P) -> bool {
    let Some(intersect) = node else {
        return false;
    };
    let crossing = intersect(probe);
    let probe_dist = hypot(probe.x - centre.x, probe.y - centre.y);
    let outline_dist = hypot(crossing.x - centre.x, crossing.y - centre.y);
    probe_dist <= outline_dist + 1e-9
}

/// `outlineAttachPoint`: where the node's outline meets the ray that runs
/// into the node from `port`, against the direction the edge departs in.
pub(crate) fn outline_attach_point(
    node: NodeLike,
    bounds: &RectLike,
    port: P,
    next: P,
) -> Option<P> {
    node?;
    let dx = next.x - port.x;
    let dy = next.y - port.y;
    if dx == 0.0 && dy == 0.0 {
        return None;
    }
    if dx.abs() > DEPARTURE_AXIS_EPS && dy.abs() > DEPARTURE_AXIS_EPS {
        return None;
    }

    let centre = P {
        x: bounds.x,
        y: bounds.y,
    };
    let horizontal = dx.abs() > dy.abs();
    let along = |t: f64| {
        if horizontal {
            P { x: t, y: port.y }
        } else {
            P { x: port.x, y: t }
        }
    };

    let mut inner = if horizontal { centre.x } else { centre.y };
    let mut outer = if horizontal { port.x } else { port.y };
    if !inside_outline(node, centre, along(inner)) {
        return None;
    }
    if inside_outline(node, centre, along(outer)) {
        // The port itself is on or inside the outline — it IS the attachment.
        return Some(port);
    }

    for _ in 0..OUTLINE_RAY_STEPS {
        let mid = (inner + outer) / 2.0;
        if inside_outline(node, centre, along(mid)) {
            inner = mid;
        } else {
            outer = mid;
        }
    }
    Some(along(inner))
}

/// `computeNodeIntersection`.
pub(crate) fn compute_node_intersection(
    node: NodeLike,
    bounds: &RectLike,
    outside: P,
    center: P,
) -> P {
    let outside2 = ensure_truly_outside(bounds, outside, PUSH_OUT);
    try_node_intersect(node, bounds, outside2)
        .unwrap_or_else(|| fallback_intersection(bounds, outside2, center))
}

/// Which end of a polyline.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Which {
    Start,
    End,
}

/// `replaceEndpoint` (default tolerance 0.1).
pub(crate) fn replace_endpoint(points: &mut Vec<P>, which: Which, value: Option<P>, tol: f64) {
    let Some(value) = value else {
        return;
    };
    if points.is_empty() {
        return;
    }
    match which {
        Which::Start => {
            if (points[0].x - value.x).abs() < tol && (points[0].y - value.y).abs() < tol {
                // duplicate start remove it
                points.remove(0);
            } else {
                points[0] = value;
            }
        }
        Which::End => {
            let last = points.len() - 1;
            if (points[last].x - value.x).abs() < tol && (points[last].y - value.y).abs() < tol {
                // duplicate end remove it
                points.pop();
            } else {
                points[last] = value;
            }
        }
    }
}
