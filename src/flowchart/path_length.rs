//! `SVGPathElement.getTotalLength()` as Chromium computes it, in single
//! precision: Blink normalizes a path to absolute `M`, `L`, `C` and `Z`
//! (quadratic curves become cubic ones), then measures each curve by
//! splitting it in halves until its control polygon is as long as its chord,
//! within a tolerance relative to the curve's size.

use crate::browser_math::{BrowserMath, BrowserMath32};

type P = (f32, f32);

fn distance(a: P, b: P) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    (dx * dx + dy * dy).sqrt()
}

/// `gfx::Vector2dF::Length()`: the single-precision offsets squared and
/// summed in double precision.
fn distance_f64(a: P, b: P) -> f32 {
    let (dx, dy) = (f64::from(b.0 - a.0), f64::from(b.1 - a.1));
    (dx * dx + dy * dy).sqrt() as f32
}

type Distance = fn(P, P) -> f32;

fn mid(a: P, b: P) -> P {
    ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0)
}

fn dot(a: P) -> f64 {
    f64::from(a.0 * a.0 + a.1 * a.1)
}

/// Blink's `CurveLength` for a cubic Bézier curve.
fn cubic_length(curve: [P; 4], distance: Distance) -> f32 {
    const DEPTH_LIMIT: u16 = 20;
    const TOLERANCE_SQUARED: f64 = 1e-16;
    let scale = (dot(curve[0]) + dot(curve[1]) + dot(curve[2]) + dot(curve[3])) / 16.0;
    if scale < TOLERANCE_SQUARED {
        return 0.0;
    }
    let mut stack = vec![(curve, 0u16)];
    let (mut c, mut depth) = (curve, 0u16);
    let mut total = 0f32;
    loop {
        let length = distance(c[0], c[1]) + distance(c[1], c[2]) + distance(c[2], c[3]);
        let discrepancy = f64::from(length - distance(c[0], c[3]));
        if discrepancy * discrepancy / scale > TOLERANCE_SQUARED && depth < DEPTH_LIMIT {
            let between = mid(c[1], c[2]);
            let l1 = mid(c[0], c[1]);
            let l2 = mid(l1, between);
            let r2 = mid(c[2], c[3]);
            let r1 = mid(r2, between);
            let m = mid(l2, r1);
            stack.push(([m, r1, r2, c[3]], depth + 1));
            c = [c[0], l1, l2, m];
            depth += 1;
        } else {
            total += length;
            let Some((next, d)) = stack.pop() else { break };
            if stack.is_empty() {
                break;
            }
            c = next;
            depth = d;
        }
    }
    total
}

/// An affine transform in double precision (Blink's `AffineTransform`):
/// `[a, b, c, d, e, f]`.
type Affine = [f64; 6];

fn affine_mul(m: Affine, n: Affine) -> Affine {
    // `m * n`: apply `n` first, then `m`.
    [
        m[0] * n[0] + m[2] * n[1],
        m[1] * n[0] + m[3] * n[1],
        m[0] * n[2] + m[2] * n[3],
        m[1] * n[2] + m[3] * n[3],
        m[0] * n[4] + m[2] * n[5] + m[4],
        m[1] * n[4] + m[3] * n[5] + m[5],
    ]
}

fn rotate(m: Affine, degrees: f64) -> Affine {
    let r = degrees.to_radians();
    let (s, c) = r.sin_cos();
    affine_mul(m, [c, s, -s, c, 0.0, 0.0])
}

fn scale(m: Affine, sx: f64, sy: f64) -> Affine {
    affine_mul(m, [sx, 0.0, 0.0, sy, 0.0, 0.0])
}

fn map(m: Affine, p: P) -> P {
    let (x, y) = (f64::from(p.0), f64::from(p.1));
    (
        (m[0] * x + m[2] * y + m[4]) as f32,
        (m[1] * x + m[3] * y + m[5]) as f32,
    )
}

const IDENTITY: Affine = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

/// Blink's `SVGPathNormalizer::DecomposeArcToCubic`: the cubic curves of an
/// arc, or `None` when it is drawn as a line.
fn arc_to_cubics(cur: P, a: &[f32]) -> Option<Vec<[P; 4]>> {
    let (mut rx, mut ry) = (a[0].abs(), a[1].abs());
    if rx == 0.0 || ry == 0.0 {
        return None;
    }
    let target = (a[5], a[6]);
    if target == cur {
        return Some(Vec::new());
    }
    let angle = f64::from(a[2]);
    let (large, sweep) = (a[3] != 0.0, a[4] != 0.0);
    let mid_distance = ((cur.0 - target.0) * 0.5, (cur.1 - target.1) * 0.5);
    let m = map(rotate(IDENTITY, -angle), mid_distance);
    let (square_rx, square_ry) = (rx * rx, ry * ry);
    let (square_x, square_y) = (m.0 * m.0, m.1 * m.1);
    let radii_scale = square_x / square_rx + square_y / square_ry;
    if radii_scale > 1.0 {
        rx *= radii_scale.sqrt();
        ry *= radii_scale.sqrt();
    }
    let t = rotate(
        scale(IDENTITY, f64::from(1.0 / rx), f64::from(1.0 / ry)),
        -angle,
    );
    let p1 = map(t, cur);
    let p2 = map(t, target);
    let mut delta = (p2.0 - p1.0, p2.1 - p1.1);
    let d = delta.0 * delta.0 + delta.1 * delta.1;
    let mut factor = (1.0 / d - 0.25).max(0.0).sqrt();
    if sweep == large {
        factor = -factor;
    }
    delta = (delta.0 * factor, delta.1 * factor);
    let mut center = (0.5 * (p1.0 + p2.0), 0.5 * (p1.1 + p2.1));
    center = (center.0 - delta.1, center.1 + delta.0);
    let theta1 = (p1.1 - center.1).browser_atan2(p1.0 - center.0);
    let theta2 = (p2.1 - center.1).browser_atan2(p2.0 - center.0);
    let mut theta_arc = theta2 - theta1;
    let two_pi = std::f32::consts::PI * 2.0;
    if theta_arc < 0.0 && sweep {
        theta_arc += two_pi;
    } else if theta_arc > 0.0 && !sweep {
        theta_arc -= two_pi;
    }
    let back = scale(rotate(IDENTITY, angle), f64::from(rx), f64::from(ry));
    let segments = (theta_arc / (std::f32::consts::FRAC_PI_2 + 0.001))
        .abs()
        .ceil() as i32;
    let mut out = Vec::new();
    let mut from = cur;
    for i in 0..segments {
        let start = theta1 + i as f32 * theta_arc / segments as f32;
        let end = theta1 + (i + 1) as f32 * theta_arc / segments as f32;
        let t = (8.0 / 6.0f32) * (0.25 * (end - start)).browser_tan();
        if !t.is_finite() {
            return None;
        }
        let (ss, cs) = (start.browser_sin(), start.browser_cos());
        let (se, ce) = (end.browser_sin(), end.browser_cos());
        let q1 = (cs - t * ss + center.0, ss + t * cs + center.1);
        let e = (ce + center.0, se + center.1);
        let q2 = (e.0 + t * se, e.1 - t * ce);
        let e = map(back, e);
        out.push([from, map(back, q1), map(back, q2), e]);
        from = e;
    }
    Some(out)
}

/// Total length of an SVG path made of absolute `M`, `L`, `H`, `V`, `Q`,
/// `C`, `A` and `Z` commands.
pub(crate) fn total_length(d: &str) -> f32 {
    measure(d, false, false)
}

/// [`total_length`] as current Chromium computes it: numbers parsed the way
/// Blink's `GenericParseNumber<float>` does, segment lengths summed from
/// single-precision offsets in double precision, and elliptical arcs (`A`)
/// decomposed into cubic curves (`SVGPathNormalizer::DecomposeArcToCubic`).
pub(crate) fn chromium_length(d: &str) -> f32 {
    measure(d, true, true)
}

/// Blink's `GenericParseNumber<float>`: the digits accumulated in single
/// precision.
pub(crate) fn blink_number(t: &str) -> f32 {
    let b = t.as_bytes();
    let mut i = 0;
    let mut sign = 1.0f32;
    match b.first() {
        Some(b'-') => {
            sign = -1.0;
            i += 1;
        }
        Some(b'+') => i += 1,
        _ => {}
    }
    let start = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    let (mut integer, mut multiplier) = (0f32, 1f32);
    for &digit in b[start..i].iter().rev() {
        integer += multiplier * f32::from(digit - b'0');
        multiplier *= 10.0;
    }
    let mut decimal = 0f32;
    if b.get(i) == Some(&b'.') {
        i += 1;
        let mut frac = 1f32;
        while i < b.len() && b[i].is_ascii_digit() {
            frac *= 0.1;
            decimal += f32::from(b[i] - b'0') * frac;
            i += 1;
        }
    }
    let mut number = (integer + decimal) * sign;
    if matches!(b.get(i), Some(b'e' | b'E')) {
        let exponent: i32 = t[i + 1..].parse().unwrap_or(0);
        number *= 10f32.powi(exponent);
    }
    number
}

/// `SVGPathNormalizer::DecomposeArcToCubic` for an arc with no rotation.
fn arc_to_cubics_unrotated(
    from: P,
    rx: f32,
    ry: f32,
    large: bool,
    sweep: bool,
    to: P,
) -> Vec<[P; 4]> {
    let (mut rx, mut ry) = (rx.abs(), ry.abs());
    if rx == 0.0 || ry == 0.0 || from == to {
        return Vec::new();
    }
    let mid = ((from.0 - to.0) * 0.5, (from.1 - to.1) * 0.5);
    let radii_scale = mid.0 * mid.0 / (rx * rx) + mid.1 * mid.1 / (ry * ry);
    if radii_scale > 1.0 {
        rx *= radii_scale.sqrt();
        ry *= radii_scale.sqrt();
    }
    // AffineTransform works in double precision, its points in single.
    let to_unit = |p: P| {
        (
            (f64::from(p.0) / f64::from(rx)) as f32,
            (f64::from(p.1) / f64::from(ry)) as f32,
        )
    };
    let from_unit = |p: P| {
        (
            (f64::from(p.0) * f64::from(rx)) as f32,
            (f64::from(p.1) * f64::from(ry)) as f32,
        )
    };
    let (p1, p2) = (to_unit(from), to_unit(to));
    let mut delta = (p2.0 - p1.0, p2.1 - p1.1);
    let d = delta.0 * delta.0 + delta.1 * delta.1;
    let mut scale_factor = (1.0 / d - 0.25).max(0.0).sqrt();
    if sweep == large {
        scale_factor = -scale_factor;
    }
    delta = (delta.0 * scale_factor, delta.1 * scale_factor);
    let mut center = ((p1.0 + p2.0) * 0.5, (p1.1 + p2.1) * 0.5);
    center = (center.0 - delta.1, center.1 + delta.0);
    let theta1 = (p1.1 - center.1).browser_atan2(p1.0 - center.0);
    let theta2 = (p2.1 - center.1).browser_atan2(p2.0 - center.0);
    let two_pi = std::f32::consts::PI * 2.0;
    let mut theta_arc = theta2 - theta1;
    if theta_arc < 0.0 && sweep {
        theta_arc += two_pi;
    } else if theta_arc > 0.0 && !sweep {
        theta_arc -= two_pi;
    }
    let segments = (theta_arc / (std::f32::consts::FRAC_PI_2 + 0.001))
        .abs()
        .ceil() as i32;
    let mut out = Vec::new();
    let mut cur = from;
    for i in 0..segments {
        let start = theta1 + i as f32 * theta_arc / segments as f32;
        let end = theta1 + (i + 1) as f32 * theta_arc / segments as f32;
        let t = (8.0 / 6.0f32) * (0.25 * (end - start)).browser_tan();
        if !t.is_finite() {
            return out;
        }
        let (ss, cs, se, ce) = (
            start.browser_sin(),
            start.browser_cos(),
            end.browser_sin(),
            end.browser_cos(),
        );
        let c1 = (cs - t * ss + center.0, ss + t * cs + center.1);
        let target = (ce + center.0, se + center.1);
        let c2 = (target.0 + t * se, target.1 - t * ce);
        let end_point = from_unit(target);
        out.push([cur, from_unit(c1), from_unit(c2), end_point]);
        cur = end_point;
    }
    out
}

/// [`total_length`] with the numbers read as Blink's SVG path parser reads
/// them (see [`blink_number`]), segment lengths still summed in single
/// precision.
pub(crate) fn total_length_blink(d: &str) -> f32 {
    measure(d, true, false)
}

/// `blink`: numbers parsed like Blink; `chromium`: also double-precision
/// segment sums and Blink's arc decomposition.
fn measure(d: &str, blink: bool, chromium: bool) -> f32 {
    let distance: Distance = if chromium { distance_f64 } else { distance };
    let mut nums: Vec<f32> = Vec::new();
    let mut total = 0f32;
    let mut cur: P = (0.0, 0.0);
    let mut start: P = (0.0, 0.0);
    let mut cmd = 'M';
    let mut it = d.char_indices().peekable();
    let mut segments: Vec<(char, Vec<f32>)> = Vec::new();
    while let Some(&(i, c)) = it.peek() {
        if c.is_ascii_alphabetic() && c != 'e' && c != 'E' {
            if !nums.is_empty() || matches!(cmd, 'Z' | 'z') {
                segments.push((cmd, std::mem::take(&mut nums)));
            }
            cmd = c;
            it.next();
        } else if c.is_ascii_digit() || c == '-' || c == '.' || c == '+' {
            let mut end = i;
            let mut seen_e = false;
            let mut first = true;
            let mut seen_dot = false;
            while let Some(&(j, ch)) = it.peek() {
                let ok = ch.is_ascii_digit()
                    || (ch == '.' && !seen_dot && !seen_e)
                    || ((ch == '-' || ch == '+') && (first || d[..j].ends_with(['e', 'E'])))
                    || ((ch == 'e' || ch == 'E') && !seen_e);
                if !ok {
                    break;
                }
                seen_dot |= ch == '.';
                seen_e |= ch == 'e' || ch == 'E';
                first = false;
                end = j + ch.len_utf8();
                it.next();
            }
            nums.push(if blink {
                blink_number(&d[i..end])
            } else {
                d[i..end].parse::<f64>().unwrap_or(0.0) as f32
            });
        } else {
            it.next();
        }
    }
    segments.push((cmd, nums));
    for (cmd, args) in segments {
        let arity = match cmd {
            'M' | 'L' => 2,
            'H' | 'V' => 1,
            'Q' => 4,
            'C' => 6,
            'A' => 7,
            _ => 0,
        };
        if arity == 0 {
            if matches!(cmd, 'Z' | 'z') {
                total += distance(cur, start);
                cur = start;
            }
            continue;
        }
        for (k, a) in args.chunks_exact(arity).enumerate() {
            match cmd {
                'M' if k == 0 => {
                    cur = (a[0], a[1]);
                    start = cur;
                }
                'M' | 'L' => {
                    let p = (a[0], a[1]);
                    total += distance(cur, p);
                    cur = p;
                }
                'H' => {
                    let p = (a[0], cur.1);
                    total += distance(cur, p);
                    cur = p;
                }
                'V' => {
                    let p = (cur.0, a[0]);
                    total += distance(cur, p);
                    cur = p;
                }
                'Q' => {
                    let (c, e) = ((a[0], a[1]), (a[2], a[3]));
                    let third = 1.0f32 / 3.0;
                    let blend = |p: P| ((p.0 + 2.0 * c.0) * third, (p.1 + 2.0 * c.1) * third);
                    total += cubic_length([cur, blend(cur), blend(e), e], distance);
                    cur = e;
                }
                'A' if chromium => {
                    let e = (a[5], a[6]);
                    let cubics =
                        arc_to_cubics_unrotated(cur, a[0], a[1], a[3] != 0.0, a[4] != 0.0, e);
                    if cubics.is_empty() {
                        total += distance(cur, e);
                    }
                    for c in cubics {
                        total += cubic_length(c, distance);
                    }
                    cur = e;
                }
                'A' => {
                    let e = (a[5], a[6]);
                    match arc_to_cubics(cur, a) {
                        Some(curves) => {
                            // Blink walks on from the last curve's end, mapped
                            // back from the unit circle, not from the arc's
                            // own end point.
                            cur = curves.last().map_or(e, |c| c[3]);
                            for c in curves {
                                total += cubic_length(c, distance);
                            }
                        }
                        None => {
                            total += distance(cur, e);
                            cur = e;
                        }
                    }
                }
                _ => {
                    let e = (a[4], a[5]);
                    total += cubic_length([cur, (a[0], a[1]), (a[2], a[3]), e], distance);
                    cur = e;
                }
            }
        }
    }
    total
}

#[cfg(test)]
mod tests {
    use super::{total_length, total_length_blink};

    #[test]
    fn blink_variant_matches_chromium() {
        let d = "M375.5,117L375.5,139.92893218813452Q375.5,147 368.4289321881345,147L280.72106781186545,147Q273.65,147 273.65,154.07106781186548L273.65,173";
        assert_eq!(f64::from(total_length_blink(d)), 152.52171325683594);
    }

    #[test]
    fn matches_chromium() {
        let cases = [
            ("M247,57L247,69.92893218813452Q247,77 239.92893218813452,77L95.07106781186548,77Q88,77 88,84.07106781186548L88,93", 189.67166137695312),
            ("M0,0Q10,0 10,10", 16.232254028320312),
            ("M0,0Q100,0 100,100", 162.3225555419922),
            ("M0,0C10,0 10,10 20,10", 23.110309600830078),
            ("M0,0Q7.0710678,0 7.0710678,7.0710678", 11.477943420410156),
            ("M700.906,161.5 L766.734,161.5 L779.663,161.5 Q786.734,161.5 786.734,154.429 L786.734,116.821 Q786.734,109.75 793.805,109.75 L800.734,109.75 A6,6 0 0 1 812.734,109.75 L826.734,109.75 L856.734,109.75", 209.10208129882812),
            ("M400,260.75 L454.906,260.75 L467.835,260.75 Q474.906,260.75 474.906,253.679 L474.906,168.571 Q474.906,161.5 481.977,161.5 L488.906,161.5 A6,6 0 0 1 500.906,161.5 L514.906,161.5 L544.906,161.5", 245.6801300048828),
        ];
        for (d, want) in cases {
            assert_eq!(f64::from(total_length(d)), want, "{d}");
        }
    }
}
