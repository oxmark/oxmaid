//! Bounding boxes of the arc paths Mermaid draws bang and cloud nodes (and
//! flowchart cylinders) with (`M`, relative `a` and `l`, `H`, `V` and `Z`
//! commands), as Chromium's `getBBox`
//! reports them. Blink parses path numbers in single precision, Skia turns
//! each arc into conics (`SkPath::arcTo`) and `computeTightBounds` finds the
//! conics' extremes, all in `f32`.

use super::render::BBox;
use crate::libm32::{atan2f, cosf, sinf, tanf};

/// Blink's `GenericParseNumber` for `float`: digits accumulated one by one,
/// not correctly rounded.
pub(super) fn parse_number(s: &str) -> f32 {
    let b = s.as_bytes();
    let mut i = 0;
    let mut sign = 1.0f32;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        if b[i] == b'-' {
            sign = -1.0;
        }
        i += 1;
    }
    let start = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    let mut integer = 0.0f32;
    let mut multiplier = 1.0f32;
    for &c in b[start..i].iter().rev() {
        integer += multiplier * f32::from(c - b'0');
        multiplier *= 10.0;
    }
    let mut decimal = 0.0f32;
    if i < b.len() && b[i] == b'.' {
        i += 1;
        let mut frac = 1.0f32;
        while i < b.len() && b[i].is_ascii_digit() {
            frac *= 0.1;
            decimal += f32::from(b[i] - b'0') * frac;
            i += 1;
        }
    }
    let mut number = integer + decimal;
    number *= sign;
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        let exp: i32 = s[i + 1..].parse().unwrap_or(0);
        if exp != 0 {
            number *= 10f64.powi(exp) as f32;
        }
    }
    number
}

fn numbers(s: &str) -> Vec<f32> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for c in s.chars() {
        if c == ',' || c.is_whitespace() || (c == '-' && !cur.is_empty() && !cur.ends_with('e')) {
            if !cur.is_empty() {
                out.push(parse_number(&cur));
                cur.clear();
            }
            if c == '-' {
                cur.push(c);
            }
        } else {
            cur.push(c);
        }
    }
    if !cur.is_empty() {
        out.push(parse_number(&cur));
    }
    out
}

/// A 2x3 `SkMatrix` without perspective: `[sx, kx, tx, ky, sy, ty]`.
#[derive(Clone, Copy)]
struct Matrix([f32; 6]);

/// `SkScalarNearlyZero` with the sine and cosine tolerance.
fn nearly_zero(v: f32) -> bool {
    v.abs() <= 1.0 / 65536.0
}

fn sin_snap(v: f32) -> f32 {
    let s = sinf(v);
    if nearly_zero(s) {
        0.0
    } else {
        s
    }
}

fn cos_snap(v: f32) -> f32 {
    let c = cosf(v);
    if nearly_zero(c) {
        0.0
    } else {
        c
    }
}

impl Matrix {
    fn rotate(deg: f32) -> Self {
        let rad = deg * (std::f32::consts::PI / 180.0);
        let (s, c) = (sin_snap(rad), cos_snap(rad));
        Matrix([c, -s, 0.0, s, c, 0.0])
    }

    fn scale(sx: f32, sy: f32) -> Self {
        Matrix([sx, 0.0, 0.0, 0.0, sy, 0.0])
    }

    /// `preRotate`: `self * rotate(deg)`, products summed in double.
    fn pre_rotate(self, deg: f32) -> Self {
        let a = self.0;
        let b = Matrix::rotate(deg).0;
        let mam = |a: f32, b: f32, c: f32, d: f32| {
            (f64::from(a) * f64::from(b) + f64::from(c) * f64::from(d)) as f32
        };
        Matrix([
            mam(a[0], b[0], a[1], b[3]),
            mam(a[0], b[1], a[1], b[4]),
            mam(a[0], b[2], a[1], b[5]) + a[2],
            mam(a[3], b[0], a[4], b[3]),
            mam(a[3], b[1], a[4], b[4]),
            mam(a[3], b[2], a[4], b[5]) + a[5],
        ])
    }

    fn pre_scale(mut self, sx: f32, sy: f32) -> Self {
        self.0[0] *= sx;
        self.0[3] *= sx;
        self.0[1] *= sy;
        self.0[4] *= sy;
        self
    }

    fn map(&self, (x, y): (f32, f32)) -> (f32, f32) {
        let m = self.0;
        (x * m[0] + y * m[1] + m[2], y * m[4] + x * m[3] + m[5])
    }
}

/// A conic segment `[control, end]` with its weight.
type Conic = ((f32, f32), (f32, f32), f32);

/// `SkPath::arcTo` with SVG arc parameters: the conics for the arc from
/// `cur` to `target`, or `None` to draw a line instead. The last conic ends
/// exactly on `target` (`setLastPt`).
#[allow(clippy::too_many_arguments)]
fn arc_to_conics(
    cur: (f32, f32),
    target: (f32, f32),
    rx: f32,
    ry: f32,
    angle: f32,
    large: bool,
    sweep: bool,
) -> Option<Vec<Conic>> {
    if rx == 0.0 || ry == 0.0 || cur == target {
        return None;
    }
    let mut rx = rx.abs();
    let mut ry = ry.abs();
    let mid = ((cur.0 - target.0) * 0.5, (cur.1 - target.1) * 0.5);
    let tm = Matrix::rotate(-angle).map(mid);
    let square_rx = rx * rx;
    let square_ry = ry * ry;
    let square_x = tm.0 * tm.0;
    let square_y = tm.1 * tm.1;
    let mut radii_scale = square_x / square_rx + square_y / square_ry;
    if radii_scale > 1.0 {
        radii_scale = radii_scale.sqrt();
        rx *= radii_scale;
        ry *= radii_scale;
    }
    let to_unit = Matrix::scale(1.0 / rx, 1.0 / ry).pre_rotate(-angle);
    let mut u0 = to_unit.map(cur);
    let mut u1 = to_unit.map(target);
    let mut delta = (u1.0 - u0.0, u1.1 - u0.1);
    let d = delta.0 * delta.0 + delta.1 * delta.1;
    let sf2 = (1.0 / d - 0.25f32).max(0.0);
    let mut sf = sf2.sqrt();
    if !sweep != large {
        sf = -sf;
    }
    delta = (delta.0 * sf, delta.1 * sf);
    let mut center = ((u0.0 + u1.0) * 0.5, (u0.1 + u1.1) * 0.5);
    center = (center.0 - delta.1, center.1 + delta.0);
    u0 = (u0.0 - center.0, u0.1 - center.1);
    u1 = (u1.0 - center.0, u1.1 - center.1);
    let theta1 = atan2f(u0.1, u0.0);
    let theta2 = atan2f(u1.1, u1.0);
    let pi = std::f32::consts::PI;
    let mut theta_arc = theta2 - theta1;
    if theta_arc < 0.0 && sweep {
        theta_arc += pi * 2.0;
    } else if theta_arc > 0.0 && !sweep {
        theta_arc -= pi * 2.0;
    }
    if theta_arc.abs() < pi / (1000.0 * 1000.0) {
        return None;
    }
    let from_unit = Matrix::rotate(angle).pre_scale(rx, ry);
    let segments = (theta_arc / (2.0 * pi / 3.0)).abs().ceil() as i32;
    let theta_width = theta_arc / segments as f32;
    let t = tanf(0.5 * theta_width);
    if !t.is_finite() {
        return Some(Vec::new());
    }
    let mut start = theta1;
    let w = (0.5 + cosf(theta_width) * 0.5).sqrt();
    let integer = |v: f32| v == v.floor();
    let expect_integers = (pi / 2.0 - theta_width.abs()).abs() <= 1.0 / 4096.0
        && integer(rx)
        && integer(ry)
        && integer(target.0)
        && integer(target.1);
    let mut out = Vec::new();
    for _ in 0..segments {
        let end = start + theta_width;
        let (se, ce) = (sin_snap(end), cos_snap(end));
        let p1 = (ce + center.0, se + center.1);
        let p0 = (p1.0 + t * se, p1.1 + -t * ce);
        let mut m0 = from_unit.map(p0);
        let mut m1 = from_unit.map(p1);
        if expect_integers {
            m0 = (m0.0.round(), m0.1.round());
            m1 = (m1.0.round(), m1.1.round());
        }
        out.push((m0, m1, w));
        start = end;
    }
    if let Some(last) = out.last_mut() {
        last.1 = target;
    }
    Some(out)
}

/// `conic_find_extrema` on one axis.
fn conic_extremum(p0: f32, p1: f32, p2: f32, w: f32) -> Option<f32> {
    let p20 = p2 - p0;
    let p10 = p1 - p0;
    let wp10 = w * p10;
    let roots = quad_roots(w * p20 - p20, p20 - 2.0 * wp10, wp10);
    (roots.len() == 1).then(|| roots[0])
}

/// `SkConicCoeff::eval` on one axis.
fn conic_at(p0: f32, p1: f32, p2: f32, w: f32, t: f32) -> f32 {
    let p1w = p1 * w;
    let na = p2 - p1w * 2.0 + p0;
    let nb = (p1w - p0) * 2.0;
    let db = (w - 1.0) * 2.0;
    let da = 0.0 - db;
    let numer = (na * t + nb) * t + p0;
    let denom = (da * t + db) * t + 1.0;
    numer / denom
}

/// `SkFindUnitQuadRoots`'s `valid_unit_divide`.
fn unit_divide(mut numer: f32, mut denom: f32) -> Option<f32> {
    if numer < 0.0 {
        numer = -numer;
        denom = -denom;
    }
    if denom == 0.0 || numer == 0.0 || numer >= denom {
        return None;
    }
    let r = numer / denom;
    (!r.is_nan() && r != 0.0).then_some(r)
}

/// `SkFindUnitQuadRoots`.
fn quad_roots(qa: f32, qb: f32, qc: f32) -> Vec<f32> {
    if qa == 0.0 {
        return unit_divide(-qc, qb).into_iter().collect();
    }
    let dr = f64::from(qb) * f64::from(qb) - 4.0 * f64::from(qa) * f64::from(qc);
    if dr < 0.0 {
        return Vec::new();
    }
    let r = dr.sqrt() as f32;
    if !r.is_finite() {
        return Vec::new();
    }
    let q = if qb < 0.0 {
        -(qb - r) / 2.0
    } else {
        -(qb + r) / 2.0
    };
    let mut roots: Vec<f32> = unit_divide(q, qa).into_iter().collect();
    roots.extend(unit_divide(qc, q));
    if roots.len() == 2 {
        if roots[0] > roots[1] {
            roots.swap(0, 1);
        } else if roots[0] == roots[1] {
            roots.pop();
        }
    }
    roots
}

/// The bounding box of a bang or cloud path.
pub(crate) fn path_bbox(d: &str) -> BBox {
    let mut b = (
        f32::INFINITY,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NEG_INFINITY,
    );
    let mut add = |(x, y): (f32, f32)| {
        b.0 = b.0.min(x);
        b.1 = b.1.min(y);
        b.2 = b.2.max(x);
        b.3 = b.3.max(y);
    };
    // The parser's current point, and the path's last point, where an
    // arc's final cubic may end slightly off.
    let mut cur = (0.0f32, 0.0f32);
    let mut last = cur;
    let mut start = cur;
    let chars: Vec<(usize, char)> = d.char_indices().collect();
    let mut i = 0;
    while i < chars.len() {
        let (pos, c) = chars[i];
        if !c.is_ascii_alphabetic() {
            i += 1;
            continue;
        }
        let end = chars[i + 1..]
            .iter()
            .find(|(_, ch)| ch.is_ascii_alphabetic())
            .map_or(d.len(), |&(p, _)| p);
        let args = numbers(&d[pos + 1..end]);
        match c {
            'M' => {
                for p in args.chunks(2).filter(|p| p.len() == 2) {
                    cur = (p[0], p[1]);
                    last = cur;
                    start = cur;
                    add(cur);
                }
            }
            'a' => {
                for a in args.chunks(7).filter(|a| a.len() == 7) {
                    let target = (cur.0 + a[5], cur.1 + a[6]);
                    let large = a[3] != 0.0;
                    let sweep = a[4] != 0.0;
                    match arc_to_conics(cur, target, a[0], a[1], a[2], large, sweep) {
                        Some(conics) => {
                            for (p1, p2, w) in conics {
                                let p0 = last;
                                let tx = conic_extremum(p0.0, p1.0, p2.0, w);
                                let ty = conic_extremum(p0.1, p1.1, p2.1, w);
                                for t in tx.into_iter().chain(ty) {
                                    add((
                                        conic_at(p0.0, p1.0, p2.0, w, t),
                                        conic_at(p0.1, p1.1, p2.1, w, t),
                                    ));
                                }
                                add(p2);
                                last = p2;
                            }
                        }
                        None => {
                            add(target);
                            last = target;
                        }
                    }
                    cur = target;
                }
            }
            'l' => {
                for p in args.chunks(2).filter(|p| p.len() == 2) {
                    cur = (cur.0 + p[0], cur.1 + p[1]);
                    last = cur;
                    add(cur);
                }
            }
            'H' => {
                if let Some(&v) = args.last() {
                    cur.0 = v;
                    last = cur;
                    add(cur);
                }
            }
            'V' => {
                if let Some(&v) = args.last() {
                    cur.1 = v;
                    last = cur;
                    add(cur);
                }
            }
            'Z' | 'z' => {
                cur = start;
                last = start;
            }
            _ => {}
        }
        i += 1;
        while i < chars.len() && chars[i].0 < end {
            i += 1;
        }
    }
    BBox {
        x: b.0,
        y: b.1,
        w: span(b.0, b.2),
        h: span(b.1, b.3),
    }
}

/// The size `gfx::BoundingRect` gives a span: `right - left`, one step
/// larger when adding it back to `left` misses `right`.
pub(super) fn span(left: f32, right: f32) -> f32 {
    let size = right - left;
    if left + size == right {
        size
    } else {
        next_up(size)
    }
}

/// `f32::next_up`, which needs Rust 1.86.
fn next_up(v: f32) -> f32 {
    if v.is_nan() || v == f32::INFINITY {
        v
    } else if v == 0.0 {
        f32::from_bits(1)
    } else if v > 0.0 {
        f32::from_bits(v.to_bits() + 1)
    } else {
        f32::from_bits(v.to_bits() - 1)
    }
}
