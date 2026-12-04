//! The `path-data-parser`, `points-on-curve` and `points-on-path` packages
//! rough.js reads SVG path data with.

use super::Point;
use crate::jsmath;

/// A normalized path segment: only `M`, `L`, `C` and `Z` remain.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Segment {
    M(f64, f64),
    L(f64, f64),
    C([f64; 6]),
    Z,
}

/// A parsed segment: its command letter and parameters.
#[derive(Clone, Debug)]
pub(crate) struct Raw {
    key: char,
    data: Vec<f64>,
}

fn params(key: char) -> Option<usize> {
    Some(match key {
        'A' | 'a' => 7,
        'C' | 'c' => 6,
        'H' | 'h' | 'V' | 'v' => 1,
        'L' | 'l' | 'M' | 'm' | 'T' | 't' => 2,
        'Q' | 'q' | 'S' | 's' => 4,
        'Z' | 'z' => 0,
        _ => return None,
    })
}

enum Token {
    Command(char),
    Number(f64),
}

/// The length of the number at the start of `s`, per
/// `/^(([-+]?[0-9]+(\.[0-9]*)?|[-+]?\.[0-9]+)([eE][-+]?[0-9]+)?)/`.
fn number_len(s: &[u8]) -> Option<usize> {
    let mut i = 0;
    if i < s.len() && (s[i] == b'-' || s[i] == b'+') {
        i += 1;
    }
    let int_start = i;
    while i < s.len() && s[i].is_ascii_digit() {
        i += 1;
    }
    if i > int_start {
        if i < s.len() && s[i] == b'.' {
            i += 1;
            while i < s.len() && s[i].is_ascii_digit() {
                i += 1;
            }
        }
    } else {
        if i >= s.len() || s[i] != b'.' {
            return None;
        }
        i += 1;
        let frac = i;
        while i < s.len() && s[i].is_ascii_digit() {
            i += 1;
        }
        if i == frac {
            return None;
        }
    }
    if i < s.len() && (s[i] == b'e' || s[i] == b'E') {
        let mut j = i + 1;
        if j < s.len() && (s[j] == b'-' || s[j] == b'+') {
            j += 1;
        }
        let exp = j;
        while j < s.len() && s[j].is_ascii_digit() {
            j += 1;
        }
        if j > exp {
            i = j;
        }
    }
    Some(i)
}

fn tokenize(d: &str) -> Vec<Token> {
    let b = d.as_bytes();
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if matches!(c, b' ' | b'\t' | b'\r' | b'\n' | b',') {
            i += 1;
        } else if params(c as char).is_some() {
            tokens.push(Token::Command(c as char));
            i += 1;
        } else if let Some(n) = number_len(&b[i..]) {
            let text = &d[i..i + n];
            tokens.push(Token::Number(js_parse_float(text)));
            i += n;
        } else {
            return Vec::new();
        }
    }
    tokens
}

/// `parseFloat` of a string the number pattern accepted.
fn js_parse_float(text: &str) -> f64 {
    let t = text.strip_prefix('+').unwrap_or(text);
    let t = t.strip_suffix('.').unwrap_or(t);
    t.parse::<f64>().unwrap_or(f64::NAN)
}

/// `parsePath`. Malformed data gives the segments parsed so far.
pub(crate) fn parse_path(d: &str) -> Vec<Raw> {
    let tokens = tokenize(d);
    let mut segments = Vec::new();
    let mut mode: Option<char> = None;
    let mut index = 0;
    while index < tokens.len() {
        let count;
        match (&tokens[index], mode) {
            (Token::Command(c @ ('M' | 'm')), None) => {
                index += 1;
                count = params(*c).unwrap_or(0);
                mode = Some(*c);
            }
            (_, None) => {
                return parse_path(&format!("M0,0{d}"));
            }
            (Token::Number(_), Some(m)) => count = params(m).unwrap_or(0),
            (Token::Command(c), Some(_)) => {
                index += 1;
                count = params(*c).unwrap_or(0);
                mode = Some(*c);
            }
        }
        let m = mode.unwrap_or('M');
        // `(index + paramsCount) < tokens.length` counts the end token.
        if index + count > tokens.len() {
            return segments;
        }
        let mut data = Vec::with_capacity(count);
        for t in &tokens[index..index + count] {
            match t {
                Token::Number(n) => data.push(*n),
                Token::Command(_) => return segments,
            }
        }
        segments.push(Raw { key: m, data });
        index += count;
        if m == 'M' {
            mode = Some('L');
        }
        if m == 'm' {
            mode = Some('l');
        }
        if count == 0 && index < tokens.len() && matches!(tokens[index], Token::Number(_)) {
            // A number after `Z` would loop forever in rough.js; stop here.
            return segments;
        }
    }
    segments
}

/// `absolutize`.
pub(crate) fn absolutize(segments: Vec<Raw>) -> Vec<Raw> {
    let (mut cx, mut cy) = (0.0, 0.0);
    let (mut subx, mut suby) = (0.0, 0.0);
    let mut out = Vec::with_capacity(segments.len());
    for Raw { key, data } in segments {
        let rel = |data: &[f64], cx: f64, cy: f64| -> Vec<f64> {
            data.iter()
                .enumerate()
                .map(|(i, d)| if i % 2 == 1 { d + cy } else { d + cx })
                .collect()
        };
        match key {
            'M' => {
                cx = data[0];
                cy = data[1];
                subx = cx;
                suby = cy;
                out.push(Raw { key: 'M', data });
            }
            'm' => {
                cx += data[0];
                cy += data[1];
                out.push(Raw {
                    key: 'M',
                    data: vec![cx, cy],
                });
                subx = cx;
                suby = cy;
            }
            'L' => {
                cx = data[0];
                cy = data[1];
                out.push(Raw { key: 'L', data });
            }
            'l' => {
                cx += data[0];
                cy += data[1];
                out.push(Raw {
                    key: 'L',
                    data: vec![cx, cy],
                });
            }
            'C' => {
                cx = data[4];
                cy = data[5];
                out.push(Raw { key: 'C', data });
            }
            'c' => {
                let nd = rel(&data, cx, cy);
                cx = nd[4];
                cy = nd[5];
                out.push(Raw { key: 'C', data: nd });
            }
            'Q' => {
                cx = data[2];
                cy = data[3];
                out.push(Raw { key: 'Q', data });
            }
            'q' => {
                let nd = rel(&data, cx, cy);
                cx = nd[2];
                cy = nd[3];
                out.push(Raw { key: 'Q', data: nd });
            }
            'A' => {
                cx = data[5];
                cy = data[6];
                out.push(Raw { key: 'A', data });
            }
            'a' => {
                cx += data[5];
                cy += data[6];
                out.push(Raw {
                    key: 'A',
                    data: vec![data[0], data[1], data[2], data[3], data[4], cx, cy],
                });
            }
            'H' => {
                cx = data[0];
                out.push(Raw { key: 'H', data });
            }
            'h' => {
                cx += data[0];
                out.push(Raw {
                    key: 'H',
                    data: vec![cx],
                });
            }
            'V' => {
                cy = data[0];
                out.push(Raw { key: 'V', data });
            }
            'v' => {
                cy += data[0];
                out.push(Raw {
                    key: 'V',
                    data: vec![cy],
                });
            }
            'S' => {
                cx = data[2];
                cy = data[3];
                out.push(Raw { key: 'S', data });
            }
            's' => {
                let nd = rel(&data, cx, cy);
                cx = nd[2];
                cy = nd[3];
                out.push(Raw { key: 'S', data: nd });
            }
            'T' => {
                cx = data[0];
                cy = data[1];
                out.push(Raw { key: 'T', data });
            }
            't' => {
                cx += data[0];
                cy += data[1];
                out.push(Raw {
                    key: 'T',
                    data: vec![cx, cy],
                });
            }
            'Z' | 'z' => {
                out.push(Raw {
                    key: 'Z',
                    data: Vec::new(),
                });
                cx = subx;
                cy = suby;
            }
            _ => {}
        }
    }
    out
}

/// `normalize`: only `M`, `L`, `C` and `Z`.
pub(crate) fn normalize(segments: Vec<Raw>) -> Vec<Segment> {
    let mut out = Vec::with_capacity(segments.len());
    let mut last_type = ' ';
    let (mut cx, mut cy) = (0.0, 0.0);
    let (mut subx, mut suby) = (0.0, 0.0);
    let (mut lcx, mut lcy) = (0.0, 0.0);
    for Raw { key, data } in segments {
        match key {
            'M' => {
                out.push(Segment::M(data[0], data[1]));
                cx = data[0];
                cy = data[1];
                subx = cx;
                suby = cy;
            }
            'C' => {
                out.push(Segment::C([
                    data[0], data[1], data[2], data[3], data[4], data[5],
                ]));
                cx = data[4];
                cy = data[5];
                lcx = data[2];
                lcy = data[3];
            }
            'L' => {
                out.push(Segment::L(data[0], data[1]));
                cx = data[0];
                cy = data[1];
            }
            'H' => {
                cx = data[0];
                out.push(Segment::L(cx, cy));
            }
            'V' => {
                cy = data[0];
                out.push(Segment::L(cx, cy));
            }
            'S' => {
                let (cx1, cy1) = if last_type == 'C' || last_type == 'S' {
                    (cx + (cx - lcx), cy + (cy - lcy))
                } else {
                    (cx, cy)
                };
                out.push(Segment::C([cx1, cy1, data[0], data[1], data[2], data[3]]));
                lcx = data[0];
                lcy = data[1];
                cx = data[2];
                cy = data[3];
            }
            'T' => {
                let (x, y) = (data[0], data[1]);
                let (x1, y1) = if last_type == 'Q' || last_type == 'T' {
                    (cx + (cx - lcx), cy + (cy - lcy))
                } else {
                    (cx, cy)
                };
                let cx1 = cx + 2.0 * (x1 - cx) / 3.0;
                let cy1 = cy + 2.0 * (y1 - cy) / 3.0;
                let cx2 = x + 2.0 * (x1 - x) / 3.0;
                let cy2 = y + 2.0 * (y1 - y) / 3.0;
                out.push(Segment::C([cx1, cy1, cx2, cy2, x, y]));
                lcx = x1;
                lcy = y1;
                cx = x;
                cy = y;
            }
            'Q' => {
                let (x1, y1, x, y) = (data[0], data[1], data[2], data[3]);
                let cx1 = cx + 2.0 * (x1 - cx) / 3.0;
                let cy1 = cy + 2.0 * (y1 - cy) / 3.0;
                let cx2 = x + 2.0 * (x1 - x) / 3.0;
                let cy2 = y + 2.0 * (y1 - y) / 3.0;
                out.push(Segment::C([cx1, cy1, cx2, cy2, x, y]));
                lcx = x1;
                lcy = y1;
                cx = x;
                cy = y;
            }
            'A' => {
                let r1 = data[0].abs();
                let r2 = data[1].abs();
                let (angle, large, sweep, x, y) = (data[2], data[3], data[4], data[5], data[6]);
                if r1 == 0.0 || r2 == 0.0 {
                    out.push(Segment::C([cx, cy, x, y, x, y]));
                    cx = x;
                    cy = y;
                } else if cx != x || cy != y {
                    for c in arc_to_cubic_curves(cx, cy, x, y, r1, r2, angle, large, sweep) {
                        out.push(Segment::C(c));
                    }
                    cx = x;
                    cy = y;
                }
            }
            'Z' => {
                out.push(Segment::Z);
                cx = subx;
                cy = suby;
            }
            _ => {}
        }
        last_type = key;
    }
    out
}

fn rotate(x: f64, y: f64, a: f64) -> (f64, f64) {
    let (c, s) = (jcos(a), jsin(a));
    (x * c - y * s, x * s + y * c)
}

fn jcos(x: f64) -> f64 {
    crate::jsmath::cos(x)
}

fn jsin(x: f64) -> f64 {
    crate::jsmath::sin(x)
}

/// `parseFloat(v.toFixed(9))`.
fn to_fixed_9(v: f64) -> f64 {
    format!("{v:.9}").parse().unwrap_or(v)
}

#[allow(clippy::too_many_arguments)]
fn arc_to_cubic_curves(
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
    r1: f64,
    r2: f64,
    angle: f64,
    large: f64,
    sweep: f64,
) -> Vec<[f64; 6]> {
    let angle_rad = (std::f64::consts::PI * angle) / 180.0;
    let (x1, y1) = rotate(x1, y1, -angle_rad);
    let (x2, y2) = rotate(x2, y2, -angle_rad);
    let x = (x1 - x2) / 2.0;
    let y = (y1 - y2) / 2.0;
    let (mut r1, mut r2) = (r1, r2);
    let mut h = (x * x) / (r1 * r1) + (y * y) / (r2 * r2);
    if h > 1.0 {
        h = h.sqrt();
        r1 *= h;
        r2 *= h;
    }
    let sign = if large == sweep { -1.0 } else { 1.0 };
    let r1p = r1 * r1;
    let r2p = r2 * r2;
    let left = r1p * r2p - r1p * y * y - r2p * x * x;
    let right = r1p * y * y + r2p * x * x;
    let k = sign * (left / right).abs().sqrt();
    let cx = k * r1 * y / r2 + (x1 + x2) / 2.0;
    let cy = k * -r2 * x / r1 + (y1 + y2) / 2.0;
    let pi = std::f64::consts::PI;
    let mut f1 = jsmath::asin(to_fixed_9((y1 - cy) / r2));
    let mut f2 = jsmath::asin(to_fixed_9((y2 - cy) / r2));
    if x1 < cx {
        f1 = pi - f1;
    }
    if x2 < cx {
        f2 = pi - f2;
    }
    if f1 < 0.0 {
        f1 += pi * 2.0;
    }
    if f2 < 0.0 {
        f2 += pi * 2.0;
    }
    if sweep != 0.0 && f1 > f2 {
        f1 -= pi * 2.0;
    }
    if sweep == 0.0 && f2 > f1 {
        f2 -= pi * 2.0;
    }
    let params = arc_segment(x1, y1, x2, y2, r1, r2, sweep, f1, f2, cx, cy);
    params
        .chunks(3)
        .map(|c| {
            let a = rotate(c[0][0], c[0][1], angle_rad);
            let b = rotate(c[1][0], c[1][1], angle_rad);
            let e = rotate(c[2][0], c[2][1], angle_rad);
            [a.0, a.1, b.0, b.1, e.0, e.1]
        })
        .collect()
}

/// The recursive part of `arcToCubicCurves`: the control points of the
/// arc from `f1` to `f2`, split in pieces of at most 120 degrees.
#[allow(clippy::too_many_arguments)]
fn arc_segment(
    x1: f64,
    y1: f64,
    mut x2: f64,
    mut y2: f64,
    r1: f64,
    r2: f64,
    sweep: f64,
    f1: f64,
    mut f2: f64,
    cx: f64,
    cy: f64,
) -> Vec<Point> {
    let pi = std::f64::consts::PI;
    let mut params = Vec::new();
    let df = f2 - f1;
    if df.abs() > (pi * 120.0 / 180.0) {
        let (f2old, x2old, y2old) = (f2, x2, y2);
        if sweep != 0.0 && f2 > f1 {
            f2 = f1 + (pi * 120.0 / 180.0) * 1.0;
        } else {
            f2 = f1 - (pi * 120.0 / 180.0);
        }
        x2 = cx + r1 * jcos(f2);
        y2 = cy + r2 * jsin(f2);
        params = arc_segment(x2, y2, x2old, y2old, r1, r2, sweep, f2, f2old, cx, cy);
    }
    let df = f2 - f1;
    let c1 = jcos(f1);
    let s1 = jsin(f1);
    let c2 = jcos(f2);
    let s2 = jsin(f2);
    let t = jsmath::tan(df / 4.0);
    let hx = 4.0 / 3.0 * r1 * t;
    let hy = 4.0 / 3.0 * r2 * t;
    let m1 = [x1, y1];
    let mut m2 = [x1 + hx * s1, y1 - hy * c1];
    let m3 = [x2 + hx * s2, y2 - hy * c2];
    let m4 = [x2, y2];
    m2[0] = 2.0 * m1[0] - m2[0];
    m2[1] = 2.0 * m1[1] - m2[1];
    let mut out = vec![m2, m3, m4];
    out.extend(params);
    out
}

// ---------------------------------------------------------------------------
// points-on-curve

fn distance_sq(a: Point, b: Point) -> f64 {
    (a[0] - b[0]) * (a[0] - b[0]) + (a[1] - b[1]) * (a[1] - b[1])
}

fn lerp(a: Point, b: Point, t: f64) -> Point {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

fn distance_to_segment_sq(p: Point, v: Point, w: Point) -> f64 {
    let l2 = distance_sq(v, w);
    if l2 == 0.0 {
        return distance_sq(p, v);
    }
    let mut t = ((p[0] - v[0]) * (w[0] - v[0]) + (p[1] - v[1]) * (w[1] - v[1])) / l2;
    t = t.clamp(0.0, 1.0);
    distance_sq(p, lerp(v, w, t))
}

fn flatness(p: &[Point]) -> f64 {
    let (p1, p2, p3, p4) = (p[0], p[1], p[2], p[3]);
    let mut ux = 3.0 * p2[0] - 2.0 * p1[0] - p4[0];
    ux *= ux;
    let mut uy = 3.0 * p2[1] - 2.0 * p1[1] - p4[1];
    uy *= uy;
    let mut vx = 3.0 * p3[0] - 2.0 * p4[0] - p1[0];
    vx *= vx;
    let mut vy = 3.0 * p3[1] - 2.0 * p4[1] - p1[1];
    vy *= vy;
    if ux < vx {
        ux = vx;
    }
    if uy < vy {
        uy = vy;
    }
    ux + uy
}

fn bezier_points_with_splitting(p: &[Point], tolerance: f64, out: &mut Vec<Point>) {
    if flatness(p) < tolerance {
        let p0 = p[0];
        match out.last() {
            Some(&last) => {
                if distance_sq(last, p0).sqrt() > 1.0 {
                    out.push(p0);
                }
            }
            None => out.push(p0),
        }
        out.push(p[3]);
    } else {
        let t = 0.5;
        let (p1, p2, p3, p4) = (p[0], p[1], p[2], p[3]);
        let q1 = lerp(p1, p2, t);
        let q2 = lerp(p2, p3, t);
        let q3 = lerp(p3, p4, t);
        let r1 = lerp(q1, q2, t);
        let r2 = lerp(q2, q3, t);
        let red = lerp(r1, r2, t);
        bezier_points_with_splitting(&[p1, q1, r1, red], tolerance, out);
        bezier_points_with_splitting(&[red, r2, q3, p4], tolerance, out);
    }
}

/// `simplify` (Ramer-Douglas-Peucker).
pub(crate) fn simplify(points: &[Point], distance: f64) -> Vec<Point> {
    let mut out = Vec::new();
    simplify_points(points, 0, points.len(), distance, &mut out);
    out
}

fn simplify_points(points: &[Point], start: usize, end: usize, epsilon: f64, out: &mut Vec<Point>) {
    let s = points[start];
    let e = points[end - 1];
    let mut max_dist_sq = 0.0;
    let mut max_ndx = 1;
    for (i, &p) in points
        .iter()
        .enumerate()
        .take(end.saturating_sub(1))
        .skip(start + 1)
    {
        let d = distance_to_segment_sq(p, s, e);
        if d > max_dist_sq {
            max_dist_sq = d;
            max_ndx = i;
        }
    }
    if f64::sqrt(max_dist_sq) > epsilon {
        simplify_points(points, start, max_ndx + 1, epsilon, out);
        simplify_points(points, max_ndx, end, epsilon, out);
    } else {
        if out.is_empty() {
            out.push(s);
        }
        out.push(e);
    }
}

/// `pointsOnBezierCurves`.
pub(crate) fn points_on_bezier_curves(
    points: &[Point],
    tolerance: f64,
    distance: f64,
) -> Vec<Point> {
    let mut new_points = Vec::new();
    let segments = (points.len().saturating_sub(1)) / 3;
    for i in 0..segments {
        bezier_points_with_splitting(&points[i * 3..i * 3 + 4], tolerance, &mut new_points);
    }
    if distance > 0.0 && !new_points.is_empty() {
        return simplify(&new_points, distance);
    }
    new_points
}

/// `curveToBezier`.
pub(crate) fn curve_to_bezier(points_in: &[Point], tightness: f64) -> Vec<Point> {
    let len = points_in.len();
    let mut out = Vec::new();
    if len < 3 {
        return out;
    }
    if len == 3 {
        out.extend([points_in[0], points_in[1], points_in[2], points_in[2]]);
        return out;
    }
    let mut points = vec![points_in[0], points_in[0]];
    points.extend_from_slice(&points_in[1..]);
    points.push(points_in[len - 1]);
    let s = 1.0 - tightness;
    out.push(points[0]);
    let mut i = 1;
    while i + 2 < points.len() {
        let v = points[i];
        let b1 = [
            v[0] + (s * points[i + 1][0] - s * points[i - 1][0]) / 6.0,
            v[1] + (s * points[i + 1][1] - s * points[i - 1][1]) / 6.0,
        ];
        let b2 = [
            points[i + 1][0] + (s * points[i][0] - s * points[i + 2][0]) / 6.0,
            points[i + 1][1] + (s * points[i][1] - s * points[i + 2][1]) / 6.0,
        ];
        out.extend([b1, b2, points[i + 1]]);
        i += 1;
    }
    out
}

// ---------------------------------------------------------------------------
// points-on-path

/// `pointsOnPath`: the polylines of SVG path data.
pub(crate) fn points_on_path(d: &str, tolerance: f64, distance: f64) -> Vec<Vec<Point>> {
    let normalized = normalize(absolutize(parse_path(d)));
    let mut sets = Vec::new();
    let mut current: Vec<Point> = Vec::new();
    let mut start = [0.0, 0.0];
    let mut pending: Vec<Point> = Vec::new();
    fn flush_curve(pending: &mut Vec<Point>, current: &mut Vec<Point>, tolerance: f64) {
        if pending.len() >= 4 {
            current.extend(points_on_bezier_curves(pending, tolerance, 0.0));
        }
        pending.clear();
    }
    for seg in normalized {
        match seg {
            Segment::M(x, y) => {
                flush_curve(&mut pending, &mut current, tolerance);
                if !current.is_empty() {
                    sets.push(std::mem::take(&mut current));
                }
                start = [x, y];
                current.push(start);
            }
            Segment::L(x, y) => {
                flush_curve(&mut pending, &mut current, tolerance);
                current.push([x, y]);
            }
            Segment::C(c) => {
                if pending.is_empty() {
                    let last = current.last().copied().unwrap_or(start);
                    pending.push(last);
                }
                pending.push([c[0], c[1]]);
                pending.push([c[2], c[3]]);
                pending.push([c[4], c[5]]);
            }
            Segment::Z => {
                flush_curve(&mut pending, &mut current, tolerance);
                current.push(start);
            }
        }
    }
    flush_curve(&mut pending, &mut current, tolerance);
    if !current.is_empty() {
        sets.push(current);
    }
    if distance == 0.0 {
        return sets;
    }
    sets.into_iter()
        .map(|set| simplify(&set, distance))
        .filter(|s| !s.is_empty())
        .collect()
}
