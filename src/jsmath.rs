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

fn high(x: f64) -> i32 {
    (x.to_bits() >> 32) as i32
}

fn low(x: f64) -> u32 {
    x.to_bits() as u32
}

fn with_low(x: f64, lo: u32) -> f64 {
    f64::from_bits((x.to_bits() & 0xffff_ffff_0000_0000) | u64::from(lo))
}

fn with_high(x: f64, hi: i32) -> f64 {
    f64::from_bits((x.to_bits() & 0xffff_ffff) | (u64::from(hi as u32) << 32))
}

fn scalbn(x: f64, n: i32) -> f64 {
    let mut y = x;
    let mut n = n;
    while n > 1023 {
        y *= f64::from_bits(0x7fe0_0000_0000_0000);
        n -= 1023;
    }
    while n < -1022 {
        y *= f64::from_bits(0x0010_0000_0000_0000) * f64::from_bits(0x4340_0000_0000_0000);
        n += 1022 - 53;
        if n > -1022 {
            break;
        }
    }
    y * f64::from_bits(((0x3ff + i64::from(n)) as u64) << 52)
}

/// `Math.pow` (and `**`) as V8 computes it: fdlibm's `__ieee754_pow` (V8's
/// `base::ieee754::pow`), with JavaScript's NaN for `(±1) ** ±Infinity`.
#[allow(clippy::many_single_char_names, clippy::excessive_precision)]
pub(crate) fn pow(x: f64, y: f64) -> f64 {
    const BP: [f64; 2] = [1.0, 1.5];
    const DP_H: [f64; 2] = [0.0, 5.849_624_872_207_641_601_56e-01];
    const DP_L: [f64; 2] = [0.0, 1.350_039_202_129_748_971_28e-08];
    const TWO53: f64 = 9_007_199_254_740_992.0;
    const HUGE: f64 = 1.0e300;
    const TINY: f64 = 1.0e-300;
    const L1: f64 = 5.999_999_999_999_946_487_25e-01;
    const L2: f64 = 4.285_714_285_785_501_842_52e-01;
    const L3: f64 = 3.333_333_298_183_774_329_18e-01;
    const L4: f64 = 2.727_281_238_085_340_064_89e-01;
    const L5: f64 = 2.306_607_457_755_617_540_67e-01;
    const L6: f64 = 2.069_750_178_003_384_177_84e-01;
    const P1: f64 = 1.666_666_666_666_660_190_37e-01;
    const P2: f64 = -2.777_777_777_701_559_338_42e-03;
    const P3: f64 = 6.613_756_321_437_934_361_17e-05;
    const P4: f64 = -1.653_390_220_546_525_153_90e-06;
    const P5: f64 = 4.138_136_797_057_238_460_39e-08;
    #[allow(clippy::approx_constant)]
    const LG2: f64 = 6.931_471_805_599_452_862_27e-01;
    const LG2_H: f64 = 6.931_471_824_645_996_093_75e-01;
    const LG2_L: f64 = -1.904_654_299_957_768_045_25e-09;
    const OVT: f64 = 8.008_566_259_537_294_437_2e-17;
    const CP: f64 = 9.617_966_939_259_755_543_29e-01;
    const CP_H: f64 = 9.617_967_009_544_372_558_59e-01;
    const CP_L: f64 = -7.028_461_650_952_758_265_16e-09;
    #[allow(clippy::approx_constant)]
    const IVLN2: f64 = 1.442_695_040_888_963_387_00e+00;
    const IVLN2_H: f64 = 1.442_695_021_629_333_496_09e+00;
    const IVLN2_L: f64 = 1.925_962_991_126_617_468_87e-08;

    if y.is_nan() || (x.abs() == 1.0 && y.is_infinite()) {
        return f64::NAN;
    }
    let (hx, lx) = (high(x), low(x));
    let (hy, ly) = (high(y), low(y));
    let mut ix = hx & 0x7fff_ffff;
    let iy = hy & 0x7fff_ffff;
    if iy as u32 | ly == 0 {
        return 1.0;
    }
    if ix > 0x7ff0_0000 || (ix == 0x7ff0_0000 && lx != 0) {
        return f64::NAN;
    }
    // yisint: 0 not an integer, 1 odd, 2 even.
    let mut yisint = 0;
    if hx < 0 {
        if iy >= 0x4340_0000 {
            yisint = 2;
        } else if iy >= 0x3ff0_0000 {
            let k = (iy >> 20) - 0x3ff;
            if k > 20 {
                let j = ly >> (52 - k);
                if (j << (52 - k)) == ly {
                    yisint = 2 - (j & 1) as i32;
                }
            } else if ly == 0 {
                let j = iy >> (20 - k);
                if (j << (20 - k)) == iy {
                    yisint = 2 - (j & 1);
                }
            }
        }
    }
    if ly == 0 {
        if iy == 0x7ff0_0000 {
            return if ix >= 0x3ff0_0000 {
                if hy >= 0 {
                    y
                } else {
                    0.0
                }
            } else if hy < 0 {
                -y
            } else {
                0.0
            };
        }
        if iy == 0x3ff0_0000 {
            return if hy < 0 { 1.0 / x } else { x };
        }
        if hy == 0x4000_0000 {
            return x * x;
        }
        if hy == 0x3fe0_0000 && hx >= 0 {
            return x.sqrt();
        }
    }
    let mut ax = x.abs();
    if lx == 0 && (ix == 0x7ff0_0000 || ix == 0 || ix == 0x3ff0_0000) {
        let mut z = ax;
        if hy < 0 {
            z = 1.0 / z;
        }
        if hx < 0 {
            if (ix - 0x3ff0_0000) | yisint == 0 {
                z = f64::NAN;
            } else if yisint == 1 {
                z = -z;
            }
        }
        return z;
    }
    let n0 = ((hx as u32) >> 31) as i32 - 1;
    if n0 | yisint == 0 {
        return f64::NAN;
    }
    let s = if n0 | (yisint - 1) == 0 { -1.0 } else { 1.0 };
    let (t1, t2);
    if iy > 0x41e0_0000 {
        if iy > 0x43f0_0000 {
            if ix <= 0x3fef_ffff {
                return if hy < 0 { HUGE * HUGE } else { TINY * TINY };
            }
            if ix >= 0x3ff0_0000 {
                return if hy > 0 { HUGE * HUGE } else { TINY * TINY };
            }
        }
        if ix < 0x3fef_ffff {
            return if hy < 0 {
                s * HUGE * HUGE
            } else {
                s * TINY * TINY
            };
        }
        if ix > 0x3ff0_0000 {
            return if hy > 0 {
                s * HUGE * HUGE
            } else {
                s * TINY * TINY
            };
        }
        let t = ax - 1.0;
        let w = (t * t) * (0.5 - t * (3.333_333_333_333_333_1e-01 - t * 0.25));
        let u = IVLN2_H * t;
        let v = t * IVLN2_L - w * IVLN2;
        let a = with_low(u + v, 0);
        t1 = a;
        t2 = v - (a - u);
    } else {
        let mut n = 0;
        if ix < 0x0010_0000 {
            ax *= TWO53;
            n -= 53;
            ix = high(ax);
        }
        n += (ix >> 20) - 0x3ff;
        let j = ix & 0x000f_ffff;
        ix = j | 0x3ff0_0000;
        let k: usize;
        if j <= 0x3988e {
            k = 0;
        } else if j < 0xbb67a {
            k = 1;
        } else {
            k = 0;
            n += 1;
            ix -= 0x0010_0000;
        }
        ax = with_high(ax, ix);
        let u = ax - BP[k];
        let v = 1.0 / (ax + BP[k]);
        let ss = u * v;
        let s_h = with_low(ss, 0);
        let t_h = with_high(
            0.0,
            ((ix >> 1) | 0x2000_0000) + 0x0008_0000 + ((k as i32) << 18),
        );
        let t_l = ax - (t_h - BP[k]);
        let s_l = v * ((u - s_h * t_h) - s_h * t_l);
        let mut s2 = ss * ss;
        let mut r = s2 * s2 * (L1 + s2 * (L2 + s2 * (L3 + s2 * (L4 + s2 * (L5 + s2 * L6)))));
        r += s_l * (s_h + ss);
        s2 = s_h * s_h;
        let t_h = with_low(3.0 + s2 + r, 0);
        let t_l = r - ((t_h - 3.0) - s2);
        let u = s_h * t_h;
        let v = s_l * t_h + t_l * ss;
        let p_h = with_low(u + v, 0);
        let p_l = v - (p_h - u);
        let z_h = CP_H * p_h;
        let z_l = CP_L * p_h + p_l * CP + DP_L[k];
        let t = f64::from(n);
        let a = with_low(((z_h + z_l) + DP_H[k]) + t, 0);
        t1 = a;
        t2 = z_l - (((a - t) - DP_H[k]) - z_h);
    }
    let y1 = with_low(y, 0);
    let p_l = (y - y1) * t1 + y * t2;
    let mut p_h = y1 * t1;
    let z = p_l + p_h;
    let (j, i) = (high(z), low(z));
    if j >= 0x4090_0000 {
        if (j - 0x4090_0000) as u32 | i != 0 || p_l + OVT > z - p_h {
            return s * HUGE * HUGE;
        }
    } else if (j & 0x7fff_ffff) >= 0x4090_cc00
        && ((j as u32).wrapping_sub(0xc090_cc00) | i != 0 || p_l <= z - p_h)
    {
        return s * TINY * TINY;
    }
    let i = j & 0x7fff_ffff;
    let mut k = (i >> 20) - 0x3ff;
    let mut n = 0;
    if i > 0x3fe0_0000 {
        n = j + (0x0010_0000 >> (k + 1));
        k = ((n & 0x7fff_ffff) >> 20) - 0x3ff;
        let t = with_high(0.0, n & !(0x000f_ffff >> k));
        n = ((n & 0x000f_ffff) | 0x0010_0000) >> (20 - k);
        if j < 0 {
            n = -n;
        }
        p_h -= t;
    }
    let t = with_low(p_l + p_h, 0);
    let u = t * LG2_H;
    let v = (p_l - (t - p_h)) * LG2 + t * LG2_L;
    let mut z = u + v;
    let w = v - (z - u);
    let t = z * z;
    let t1 = z - t * (P1 + t * (P2 + t * (P3 + t * (P4 + t * P5))));
    let r = (z * t1) / (t1 - 2.0) - (w + z * w);
    z = 1.0 - (r - z);
    let mut j = high(z);
    j += n << 20;
    if (j >> 20) <= 0 {
        z = scalbn(z, n);
    } else {
        z = with_high(z, j);
    }
    s * z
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
        assert_eq!(pow(0.5, 2.4), 0.18946457081379978);
        assert_eq!(pow(2.0, 0.5), std::f64::consts::SQRT_2);
    }
}
