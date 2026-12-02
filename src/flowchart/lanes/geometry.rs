//! `direction/geometry.ts`: orthogonal polyline helpers.

use super::{pt, Bounds, Pt};

pub(super) const EPS: f64 = 1e-3;

pub(super) fn same_point(a: Pt, b: Pt, e: f64) -> bool {
    (a.x - b.x).abs() < e && (a.y - b.y).abs() < e
}

pub(super) fn same_x(a: Pt, b: Pt, e: f64) -> bool {
    (a.x - b.x).abs() < e
}

pub(super) fn same_y(a: Pt, b: Pt, e: f64) -> bool {
    (a.y - b.y).abs() < e
}

pub(super) fn is_horizontal(a: Pt, b: Pt, e: f64) -> bool {
    same_y(a, b, e) && (a.x - b.x).abs() > e
}

pub(super) fn is_vertical(a: Pt, b: Pt, e: f64) -> bool {
    same_x(a, b, e) && (a.y - b.y).abs() > e
}

pub(super) fn overlap_length(a1: f64, a2: f64, b1: f64, b2: f64) -> f64 {
    (a1.max(a2).min(b1.max(b2)) - a1.min(a2).max(b1.min(b2))).max(0.0)
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Seg {
    pub a: Pt,
    pub b: Pt,
    pub horizontal: bool,
    pub vertical: bool,
}

pub(super) fn orthogonal_segments(points: &[Pt], e: f64) -> Vec<Seg> {
    let mut out = Vec::new();
    for i in 0..points.len().saturating_sub(1) {
        let (a, b) = (points[i], points[i + 1]);
        let h = is_horizontal(a, b, e);
        let v = is_vertical(a, b, e);
        if h || v {
            out.push(Seg {
                a,
                b,
                horizontal: h,
                vertical: v,
            });
        }
    }
    out
}

pub(super) fn count_bends(points: &[Pt], e: f64) -> usize {
    let segs = orthogonal_segments(points, e);
    (1..segs.len())
        .filter(|&i| segs[i - 1].horizontal != segs[i].horizontal)
        .count()
}

pub(super) fn dedupe(points: &[Pt], e: f64) -> Vec<Pt> {
    let mut out: Vec<Pt> = Vec::new();
    for &p in points {
        if out.last().map_or(true, |&l| !same_point(l, p, e)) {
            out.push(p);
        }
    }
    out
}

pub(super) fn rect_from_center(cx: f64, cy: f64, w: f64, h: f64) -> Bounds {
    Bounds {
        left: cx - w / 2.0,
        right: cx + w / 2.0,
        top: cy - h / 2.0,
        bottom: cy + h / 2.0,
    }
}

pub(super) fn segment_bounds_overlap_rect(a: Pt, b: Pt, r: &Bounds, buffer: f64) -> bool {
    let (x0, x1) = (a.x.min(b.x), a.x.max(b.x));
    let (y0, y1) = (a.y.min(b.y), a.y.max(b.y));
    x1 > r.left - buffer && x0 < r.right + buffer && y1 > r.top - buffer && y0 < r.bottom + buffer
}

pub(super) fn rects_overlap(a: &Bounds, b: &Bounds) -> bool {
    a.left < b.right && a.right > b.left && a.top < b.bottom && a.bottom > b.top
}

pub(super) fn inflate(r: &Bounds, m: f64) -> Bounds {
    Bounds {
        left: r.left - m,
        right: r.right + m,
        top: r.top - m,
        bottom: r.bottom + m,
    }
}

pub(super) fn orthogonal_segments_cross(a1: Pt, b1: Pt, a2: Pt, b2: Pt, e: f64, tol: f64) -> bool {
    let s1h = same_y(a1, b1, e);
    let s1v = same_x(a1, b1, e);
    let s2h = same_y(a2, b2, e);
    let s2v = same_x(a2, b2, e);
    if (s1h && s2h) || (s1v && s2v) {
        return false;
    }
    if !(s1h || s1v) || !(s2h || s2v) {
        return false;
    }
    let (ha, hb) = if s1h { (a1, b1) } else { (a2, b2) };
    let (va, vb) = if s1v { (a1, b1) } else { (a2, b2) };
    let hy = ha.y;
    let (hx1, hx2) = (ha.x.min(hb.x), ha.x.max(hb.x));
    let vx = va.x;
    let (vy1, vy2) = (va.y.min(vb.y), va.y.max(vb.y));
    if vx < hx1 || vx > hx2 || hy < vy1 || hy > vy2 {
        return false;
    }
    let near = |p: Pt| (vx - p.x).abs() < tol && (hy - p.y).abs() < tol;
    let mh = near(ha) || near(hb);
    let mv = near(va) || near(vb);
    !(mh && mv)
}

pub(super) fn same_axis_segments_overlap(a1: Pt, b1: Pt, a2: Pt, b2: Pt, e: f64) -> bool {
    let s1h = same_y(a1, b1, e);
    let s1v = same_x(a1, b1, e);
    let s2h = same_y(a2, b2, e);
    let s2v = same_x(a2, b2, e);
    if s1v && s2v && same_x(a1, a2, e) {
        return overlap_length(a1.y, b1.y, a2.y, b2.y) > e;
    }
    if s1h && s2h && same_y(a1, a2, e) {
        return overlap_length(a1.x, b1.x, a2.x, b2.x) > e;
    }
    false
}

fn strictly_between(v: f64, a: f64, b: f64) -> bool {
    v > a.min(b) + EPS && v < a.max(b) - EPS
}

fn collinear_intermediate(prev: Pt, cur: Pt, next: Pt) -> bool {
    if same_x(prev, cur, EPS) && same_x(cur, next, EPS) {
        return strictly_between(cur.y, prev.y, next.y);
    }
    if same_y(prev, cur, EPS) && same_y(cur, next, EPS) {
        return strictly_between(cur.x, prev.x, next.x);
    }
    false
}

fn simplify_once(points: &[Pt]) -> (Vec<Pt>, bool) {
    let mut changed = false;
    let mut out: Vec<Pt> = Vec::new();
    let mut i = 0;
    while i < points.len() {
        let cur = points[i];
        let next = points.get(i + 1).copied();
        if let (Some(&prev), Some(next)) = (out.last(), next) {
            if same_point(prev, next, EPS) {
                i += 2;
                changed = true;
                continue;
            }
            if collinear_intermediate(prev, cur, next) {
                changed = true;
                i += 1;
                continue;
            }
        }
        out.push(cur);
        i += 1;
    }
    (out, changed)
}

pub(super) fn orthogonalize(pts: &[Pt]) -> Vec<Pt> {
    let mut cleaned: Vec<Pt> = vec![pts[0]];
    for &curr in &pts[1..] {
        let prev = *cleaned.last().unwrap();
        if !same_x(prev, curr, EPS) && !same_y(prev, curr, EPS) {
            let incoming_vertical =
                cleaned.len() >= 2 && same_x(cleaned[cleaned.len() - 2], prev, EPS);
            let corner = if incoming_vertical {
                pt(prev.x, curr.y)
            } else {
                pt(curr.x, prev.y)
            };
            cleaned.push(corner);
        }
        cleaned.push(curr);
    }
    dedupe(&cleaned, EPS)
}

pub(super) fn simplify(pts: &[Pt]) -> Vec<Pt> {
    if pts.len() < 3 {
        return pts.to_vec();
    }
    let mut work = pts.to_vec();
    for _ in 0..32 {
        let (p, changed) = simplify_once(&work);
        work = p;
        if !changed {
            break;
        }
    }
    work
}
