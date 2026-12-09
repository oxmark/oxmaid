//! The parts of `layout-utils/geometry.ts` and `layout-utils/helpers.ts`
//! the edge label placement uses.

use crate::elk::mermaid::{Edge, Node, P};

/// `Segment` orientation: horizontal, vertical, zero-length.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ori {
    H,
    V,
    Z,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Segment {
    pub a: P,
    pub b: P,
    pub o: Ori,
}

/// `Rect`: a box by its center and edges.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub(crate) struct Rect {
    pub cx: f64,
    pub cy: f64,
    pub left: f64,
    pub right: f64,
    pub top: f64,
    pub bottom: f64,
}

fn orientation(a: P, b: P, tolerance: f64) -> Ori {
    let dx = (b.x - a.x).abs();
    let dy = (b.y - a.y).abs();
    if dx <= tolerance && dy <= tolerance {
        Ori::Z
    } else if dy <= tolerance {
        Ori::H
    } else {
        Ori::V
    }
}

/// `normalizePolyline(points, tolerance)`: the points and the merged
/// segments, without zero-length ones.
pub(crate) fn normalize_polyline(points: &[P], tolerance: f64) -> (Vec<P>, Vec<Segment>) {
    let segments = normalized_segments(points, tolerance);
    let pts = points_of(points, &segments);
    (pts, segments)
}

/// The segments of [`normalize_polyline`] alone.
pub(crate) fn normalized_segments(points: &[P], tolerance: f64) -> Vec<Segment> {
    let mut segments = Vec::with_capacity(points.len().saturating_sub(1));
    normalize_into(points, tolerance, &mut segments);
    segments
}

/// The points rebuilt from normalized segments (`points` when none).
pub(crate) fn points_of(points: &[P], segments: &[Segment]) -> Vec<P> {
    if segments.is_empty() {
        return points.to_vec();
    }
    let mut out = Vec::with_capacity(segments.len() + 1);
    out.push(segments[0].a);
    out.extend(segments.iter().map(|s| s.b));
    out
}

/// The segments of `normalizePolyline`.
pub(crate) fn normalize_into(points: &[P], tolerance: f64, out: &mut Vec<Segment>) {
    out.clear();
    if points.len() < 2 {
        return;
    }
    let mut current: Option<Segment> = None;
    for w in points.windows(2) {
        let o = orientation(w[0], w[1], tolerance);
        if o == Ori::Z {
            continue;
        }
        let next = Segment {
            a: w[0],
            b: w[1],
            o,
        };
        let Some(cur) = current.as_mut() else {
            current = Some(next);
            continue;
        };
        if cur.o == next.o {
            if cur.o == Ori::H
                && (cur.b.y - next.a.y).abs() <= tolerance
                && (cur.a.y - next.a.y).abs() <= tolerance
            {
                cur.b = next.b;
                continue;
            }
            if cur.o == Ori::V
                && (cur.b.x - next.a.x).abs() <= tolerance
                && (cur.a.x - next.a.x).abs() <= tolerance
            {
                cur.b = next.b;
                continue;
            }
        }
        out.push(*cur);
        current = Some(next);
    }
    if let Some(cur) = current {
        out.push(cur);
    }
}

/// `segmentsCross`.
pub(crate) fn segments_cross(s1: &Segment, s2: &Segment) -> bool {
    if s1.o == Ori::Z || s2.o == Ori::Z || s1.o == s2.o {
        return false;
    }
    let (h, v) = if s1.o == Ori::H { (s1, s2) } else { (s2, s1) };
    let hy = h.a.y;
    let hx1 = h.a.x.min(h.b.x);
    let hx2 = h.a.x.max(h.b.x);
    let vx = v.a.x;
    let vy1 = v.a.y.min(v.b.y);
    let vy2 = v.a.y.max(v.b.y);
    if vx >= hx1 && vx <= hx2 && hy >= vy1 && hy <= vy2 {
        const TOL: f64 = 1e-6;
        let at = |p: P| (vx - p.x).abs() < TOL && (hy - p.y).abs() < TOL;
        return !((at(h.a) || at(h.b)) && (at(v.a) || at(v.b)));
    }
    false
}

/// `rectForNode`.
pub(crate) fn rect_for_node(node: &Node) -> Rect {
    let cx = node.x.unwrap_or(0.0);
    let cy = node.y.unwrap_or(0.0);
    let w = node.width.unwrap_or(40.0);
    let h = node.height.unwrap_or(40.0);
    Rect {
        cx,
        cy,
        left: cx - w / 2.0,
        right: cx + w / 2.0,
        top: cy - h / 2.0,
        bottom: cy + h / 2.0,
    }
}

/// `terminalMarkerClearanceRect`.
pub(crate) fn terminal_marker_clearance_rect(
    points: &[P],
    end: bool,
    length: f64,
    half_width: f64,
    tolerance: f64,
) -> Option<Rect> {
    if points.len() < 2 {
        return None;
    }
    let (tip, inner) = if end {
        (points[points.len() - 1], points[points.len() - 2])
    } else {
        (points[0], points[1])
    };
    let dx = inner.x - tip.x;
    let dy = inner.y - tip.y;
    if dx.abs() <= tolerance && dy.abs() <= tolerance {
        return None;
    }
    if dy.abs() <= tolerance {
        let inner_x = tip.x + js_sign(dx) * length;
        let left = tip.x.min(inner_x);
        let right = tip.x.max(inner_x);
        return Some(Rect {
            cx: (left + right) / 2.0,
            cy: tip.y,
            left,
            right,
            top: tip.y - half_width,
            bottom: tip.y + half_width,
        });
    }
    if dx.abs() <= tolerance {
        let inner_y = tip.y + js_sign(dy) * length;
        let top = tip.y.min(inner_y);
        let bottom = tip.y.max(inner_y);
        return Some(Rect {
            cx: tip.x,
            cy: (top + bottom) / 2.0,
            left: tip.x - half_width,
            right: tip.x + half_width,
            top,
            bottom,
        });
    }
    None
}

/// `Math.sign`.
pub(crate) fn js_sign(v: f64) -> f64 {
    if v > 0.0 {
        1.0
    } else if v < 0.0 {
        -1.0
    } else {
        v
    }
}

/// `hasTerminalMarker`.
pub(crate) fn has_terminal_marker(edge: &Edge, end: bool) -> bool {
    let marker = if end {
        edge.arrow_type_end.as_deref()
    } else {
        edge.arrow_type_start.as_deref()
    };
    if let Some(m) = marker {
        let t = m.trim();
        if !t.is_empty() {
            return t != "none" && t != "arrow_open";
        }
    }
    let Some(ty) = edge.render.type_.as_deref() else {
        return false;
    };
    if !end && ty.starts_with("double_") {
        return true;
    }
    end && (ty.contains("double_arrow")
        || ["arrow_point", "arrow_cross", "arrow_circle", "arrow_barb"]
            .iter()
            .any(|k| ty.contains(k)))
}

fn approx(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

/// `orthogonalPolylineContainsPoint`.
pub(crate) fn orthogonal_polyline_contains_point(points: &[P], p: P, tol: f64) -> bool {
    for w in points.windows(2) {
        let (a, b) = (w[0], w[1]);
        if approx(a.y, b.y, tol) && !approx(a.x, b.x, tol) {
            if approx(p.y, a.y, tol) && p.x >= a.x.min(b.x) - tol && p.x <= a.x.max(b.x) + tol {
                return true;
            }
        } else if approx(a.x, b.x, tol)
            && !approx(a.y, b.y, tol)
            && approx(p.x, a.x, tol)
            && p.y >= a.y.min(b.y) - tol
            && p.y <= a.y.max(b.y) + tol
        {
            return true;
        }
    }
    false
}

/// `segmentIntersectsRectInterior`.
pub(crate) fn segment_intersects_rect_interior(a: P, b: P, rect: &Rect) -> bool {
    if a.x == b.x && a.y == b.y {
        return false;
    }
    if a.y == b.y {
        let y = a.y;
        let x1 = a.x.min(b.x);
        let x2 = a.x.max(b.x);
        return y >= rect.top && y <= rect.bottom && x1.max(rect.left) < x2.min(rect.right);
    }
    if a.x == b.x {
        let x = a.x;
        let y1 = a.y.min(b.y);
        let y2 = a.y.max(b.y);
        return x >= rect.left && x <= rect.right && y1.max(rect.top) < y2.min(rect.bottom);
    }
    false
}

/// `polylineIntersectsRect`.
pub(crate) fn polyline_intersects_rect(points: &[P], rect: &Rect) -> bool {
    points
        .windows(2)
        .any(|w| segment_intersects_rect_interior(w[0], w[1], rect))
}

/// `clamp`.
pub(crate) fn clamp(v: f64, lo: f64, hi: f64) -> f64 {
    lo.max(hi.min(v))
}
