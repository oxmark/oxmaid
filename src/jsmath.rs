//! The `Math` functions of Chromium's V8, so that layouts computed in
//! JavaScript (venn.js, pie arcs, C4 person outlines) land on the same last
//! bits as in the browser Mermaid runs in, on every platform.
//!
//! Chromium's `Math.sin`, `cos`, `tan`, `atan2`, `asin` and `acos` are correctly
//! rounded, while the platform libm (and fdlibm, which Node still uses) can
//! be one ulp off; the layout's optimizers amplify such a difference into a
//! different printed coordinate. Each function here starts from the libm
//! value, refines it in double-double arithmetic (about 106 bits) and rounds
//! once, which gives the correctly rounded result except in cases far rarer
//! than any input a diagram produces. `hypot` is V8's own algorithm.

use std::f64::consts::{FRAC_2_PI, FRAC_PI_2, PI};

/// An unevaluated sum `hi + lo` with `|lo| <= ulp(hi) / 2`.
#[derive(Clone, Copy, Debug)]
struct Dd(f64, f64);

fn two_sum(a: f64, b: f64) -> Dd {
    let s = a + b;
    let bb = s - a;
    Dd(s, (a - (s - bb)) + (b - bb))
}

fn quick_two_sum(a: f64, b: f64) -> Dd {
    let s = a + b;
    Dd(s, b - (s - a))
}

fn two_prod(a: f64, b: f64) -> Dd {
    let p = a * b;
    Dd(p, a.mul_add(b, -p))
}

impl Dd {
    fn add(self, b: Dd) -> Dd {
        let s = two_sum(self.0, b.0);
        let t = two_sum(self.1, b.1);
        let s = quick_two_sum(s.0, s.1 + t.0);
        quick_two_sum(s.0, s.1 + t.1)
    }

    fn neg(self) -> Dd {
        Dd(-self.0, -self.1)
    }

    fn sub(self, b: Dd) -> Dd {
        self.add(b.neg())
    }

    fn mul(self, b: Dd) -> Dd {
        let p = two_prod(self.0, b.0);
        quick_two_sum(p.0, p.1 + (self.0 * b.1 + self.1 * b.0))
    }

    fn mul_f(self, b: f64) -> Dd {
        let p = two_prod(self.0, b);
        quick_two_sum(p.0, p.1 + self.1 * b)
    }

    fn div_f(self, b: f64) -> Dd {
        let q1 = self.0 / b;
        let p = two_prod(q1, b);
        let s = two_sum(self.0, -p.0);
        let e = s.1 - p.1 + self.1;
        quick_two_sum(q1, (s.0 + e) / b)
    }

    /// The correctly rounded double.
    fn round(self) -> f64 {
        self.0 + self.1
    }
}

/// π/2 as a triple-double.
const PIO2: [f64; 3] = [
    FRAC_PI_2,
    6.123_233_995_736_766e-17,
    -1.497_384_904_859_169_8e-33,
];
const PIO2_DD: Dd = Dd(PIO2[0], PIO2[1]);
const PI_DD: Dd = Dd(PI, 1.224_646_799_147_353_2e-16);

/// `x` reduced by the multiple `k` of π/2 nearest to it: `(k mod 4, r, r²)`
/// with `x = k π/2 + r`, for |x| < 2^30.
fn reduce(x: f64) -> Option<(i64, Dd, Dd)> {
    if x.is_nan() || x.abs() >= 1_073_741_824.0 {
        return None;
    }
    let k = (x * FRAC_2_PI).round();
    let r = Dd(x, 0.0)
        .sub(two_prod(k, PIO2[0]))
        .sub(two_prod(k, PIO2[1]))
        .sub(Dd(k * PIO2[2], 0.0));
    Some(((k as i64).rem_euclid(4), r, r.mul(r)))
}

/// `sin r = r - r³/3! + ...` in double-double.
fn sin_series(r: Dd, r2: Dd) -> Dd {
    // A zero `r` makes this limit underflow to 0; the term is then 0 too,
    // hence `<=` below.
    let limit = 1e-36 * r.0.abs();
    let mut s = r;
    let mut term = r;
    let mut n = 1.0;
    loop {
        term = term.mul(r2).div_f(-(n + 1.0) * (n + 2.0));
        n += 2.0;
        s = s.add(term);
        if term.0.abs() <= limit {
            return s;
        }
    }
}

/// `cos r = 1 - r²/2! + ...` in double-double.
fn cos_series(r2: Dd) -> Dd {
    let mut c = Dd(1.0, 0.0);
    let mut term = Dd(1.0, 0.0);
    let mut n = 0.0;
    loop {
        term = term.mul(r2).div_f(-(n + 1.0) * (n + 2.0));
        n += 2.0;
        c = c.add(term);
        if term.0.abs() < 1e-36 {
            return c;
        }
    }
}

/// `(sin x, cos x)` in double-double, for |x| < 2^30.
fn sin_cos_dd(x: f64) -> Option<(Dd, Dd)> {
    let (q, r, r2) = reduce(x)?;
    let (s, c) = (sin_series(r, r2), cos_series(r2));
    Some(match q {
        0 => (s, c),
        1 => (c, s.neg()),
        2 => (s.neg(), c.neg()),
        _ => (c.neg(), s),
    })
}

/// `sin x` in double-double, for |x| < 2^30: only the series it needs.
fn sin_dd(x: f64) -> Option<Dd> {
    let (q, r, r2) = reduce(x)?;
    Some(match q {
        0 => sin_series(r, r2),
        1 => cos_series(r2),
        2 => sin_series(r, r2).neg(),
        _ => cos_series(r2).neg(),
    })
}

/// `cos x` in double-double, for |x| < 2^30: only the series it needs.
fn cos_dd(x: f64) -> Option<Dd> {
    let (q, r, r2) = reduce(x)?;
    Some(match q {
        0 => cos_series(r2),
        1 => sin_series(r, r2).neg(),
        2 => cos_series(r2).neg(),
        _ => sin_series(r, r2),
    })
}

/// `Math.sin`.
pub(crate) fn sin(x: f64) -> f64 {
    if x == 0.0 || !x.is_finite() {
        return x.sin();
    }
    sin_dd(x).map_or_else(|| x.sin(), Dd::round)
}

/// `Math.cos`.
pub(crate) fn cos(x: f64) -> f64 {
    if !x.is_finite() {
        return f64::NAN;
    }
    cos_dd(x).map_or_else(|| x.cos(), Dd::round)
}

/// `(Math.sin(x), Math.cos(x))`, sharing the argument reduction and the
/// two series.
pub(crate) fn sin_cos(x: f64) -> (f64, f64) {
    if x == 0.0 || !x.is_finite() {
        return (sin(x), cos(x));
    }
    sin_cos_dd(x).map_or_else(|| (x.sin(), x.cos()), |(s, c)| (s.round(), c.round()))
}

/// `Math.tan`: `sin / cos` in double-double, rounded once.
pub(crate) fn tan(x: f64) -> f64 {
    if x == 0.0 || !x.is_finite() {
        return x.tan();
    }
    match sin_cos_dd(x) {
        Some((s, c)) => {
            let q = s.0 / c.0;
            two_sum(q, s.sub(c.mul_f(q)).0 / c.0).round()
        }
        None => x.tan(),
    }
}

/// The angle `t0 + atan((y cos t0 - x sin t0) / (x cos t0 + y sin t0))`:
/// one Newton step from `t0` towards the angle of the vector `(x, y)`.
fn refine_angle(t0: f64, x: f64, y: f64) -> Option<Dd> {
    let (s, c) = sin_cos_dd(t0)?;
    let num = c.mul_f(y).sub(s.mul_f(x));
    let den = x * c.0 + y * s.0;
    Some(two_sum(t0, num.0 / den))
}

/// `Math.atan2`.
pub(crate) fn atan2(y: f64, x: f64) -> f64 {
    if x == 0.0 || y == 0.0 || !x.is_finite() || !y.is_finite() {
        return y.atan2(x);
    }
    // Scale by a power of two (exact) so the products cannot overflow.
    let m = x.abs().max(y.abs());
    let e = m.log2().floor() as i32;
    let f = 2f64.powi(-e.clamp(-1000, 1000));
    let (xs, ys) = (x * f, y * f);
    let t0 = y.atan2(x);
    refine_angle(t0, xs, ys).map_or(t0, Dd::round)
}

/// acos of `a` in [0.5, 1), in double-double. Newton on
/// `2 sin²(t/2) = 1 - a`, which keeps its relative precision near 0.
fn acos_upper(a: f64) -> Dd {
    let one_minus_a = 1.0 - a; // exact for a in [0.5, 1]
    let mut t = Dd(a.acos(), 0.0);
    for _ in 0..2 {
        let Some(half_s) = sin_dd(t.0 / 2.0) else {
            return t;
        };
        let Some(s) = sin_dd(t.0) else {
            return t;
        };
        let f = half_s.mul(half_s).mul_f(2.0).sub(Dd(one_minus_a, 0.0));
        t = two_sum(t.0, -(f.0 / s.0));
    }
    t
}

/// `Math.acos`.
pub(crate) fn acos(a: f64) -> f64 {
    if !(-1.0..=1.0).contains(&a) || a == 1.0 || a == -1.0 {
        return a.acos();
    }
    if a >= 0.5 {
        return acos_upper(a).round();
    }
    if a <= -0.5 {
        return PI_DD.sub(acos_upper(-a)).round();
    }
    let t0 = a.acos();
    match sin_cos_dd(t0) {
        Some((s, c)) => two_sum(t0, c.sub(Dd(a, 0.0)).0 / s.0).round(),
        None => t0,
    }
}

/// `Math.asin`: one Newton step on `sin t = a` from the libm value.
pub(crate) fn asin(a: f64) -> f64 {
    if !(-1.0..=1.0).contains(&a) || a == 0.0 || a.abs() >= 0.5 {
        if a.abs() >= 0.5 && a.abs() < 1.0 {
            // asin a = π/2 - acos a, with acos refined in double-double.
            let t = PIO2_DD.sub(acos_upper(a.abs()));
            return if a < 0.0 { -t.round() } else { t.round() };
        }
        return a.asin();
    }
    let t0 = a.asin();
    match sin_cos_dd(t0) {
        Some((s, c)) => two_sum(t0, -(s.sub(Dd(a, 0.0)).0 / c.0)).round(),
        None => t0,
    }
}

/// `Math.hypot` of two numbers, as V8 computes it.
pub(crate) fn hypot(a: f64, b: f64) -> f64 {
    if a.is_infinite() || b.is_infinite() {
        return f64::INFINITY;
    }
    if a.is_nan() || b.is_nan() {
        return f64::NAN;
    }
    let (a, b) = (a.abs(), b.abs());
    let max = a.max(b);
    if max == 0.0 {
        return 0.0;
    }
    let mut sum = 0.0;
    let mut compensation = 0.0;
    for v in [a, b] {
        let n = v / max;
        let summand = n * n - compensation;
        let preliminary = sum + summand;
        compensation = (preliminary - sum) - summand;
        sum = preliminary;
    }
    sum.sqrt() * max
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_chromium_on_samples() {
        // Values printed by Chromium for the same inputs.
        assert_eq!(sin(1.0), 0.8414709848078965);
        assert_eq!(cos(1.0), 0.5403023058681398);
        assert_eq!(atan2(1.0, 2.0), 0.4636476090008061);
        assert_eq!(acos(0.3), 1.2661036727794992);
        assert_eq!(hypot(3.0, 4.0), 5.0);
    }
}
